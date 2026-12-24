//! Prediction, XAI, model registry, and simulation HTTP routes (all 11 `/v1/prediksi*` live).
//!
//! The ML service only computes: this side reads the real price series, sends them, and stores the answer. Reading
//! works without it.

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{NaiveDate, TimeDelta, Utc};
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, DataEnv, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::validation::{validate_bounded_int, validate_komoditas_kode, validate_wilayah_kode};
use kernel::{KernelError, Principal};
use postgres_primary::PgPrediksiOps;
use postgres_primary::prediksi_ops::AksiModel;
use prediksi::pelatihan::{
    JawabanMl, RIWAYAT_LATIH_HARI, SUMBER_MODEL, permintaan_latih, permintaan_segarkan, pilih_sumber,
};
use prediksi::proyeksi::{HORIZON_BAWAAN, KABUPATEN_BAWAAN};
use prediksi::{CATATAN_KOEFISIEN, CURAH_HUJAN_NORMAL, SimulasiInput, simulate_scenario};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::ml_client::{MlCallError, MlServiceClient, WorkerRunError};

pub const PREDIKSI_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/prediksi", "prediksi.lihat", 64 * 1024, 10, "Daftar prediksi & metrik akurasi"),
    (Method::GET, "/v1/prediksi/registri", "prediksi.lihat", 64 * 1024, 10, "Registri model ML"),
    (Method::GET, "/v1/prediksi/registri/{id}/promosi", "prediksi.lihat", 64 * 1024, 10, "Riwayat promosi model"),
    (Method::GET, "/v1/prediksi/ml", "prediksi.lihat", 64 * 1024, 10, "Status layanan ML"),
    (Method::GET, "/v1/prediksi/evaluasi", "prediksi.lihat", 64 * 1024, 10, "Akurasi prediksi: uji mundur & realisasi"),
    (Method::GET, "/v1/prediksi/{kode}", "prediksi.lihat", 64 * 1024, 10, "Detail prediksi + XAI"),
    (Method::GET, "/v1/prediksi/{kode}/export", "prediksi.lihat", 64 * 1024, 15, "Ekspor hasil prediksi"),
    (Method::POST, "/v1/prediksi/simulasi", "prediksi.lihat", 64 * 1024, 10, "Simulasi skenario inflasi"),
    (Method::POST, "/v1/prediksi/latih", "model.kelola", 64 * 1024, 15, "Latih model kandidat dari harga tervalidasi"),
    (Method::POST, "/v1/prediksi/segarkan", "model.kelola", 64 * 1024, 15, "Segarkan proyeksi model produksi"),
    (Method::POST, "/v1/prediksi/evaluasi", "model.kelola", 64 * 1024, 15, "Evaluasi proyeksi jatuh tempo"),
    (Method::POST, "/v1/prediksi/registri/bulk", "model.kelola", 256 * 1024, 15, "Aksi massal registri (promosi/arsip)"),
];

/// Budget of one call to the ML service, below the 15 s route timeout so that the answer can still be stored.
const ANGGARAN_ML: Duration = Duration::from_secs(11);
const MAKS_MODEL_PER_AKSI: usize = 100;
const ML_MATI: &str = "Layanan ML tidak tersedia. Proyeksi yang sudah ada tetap tampil; coba lagi nanti.";
const BELUM_TERSAMBUNG: &str = "adapter prediksi belum di-wire";

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in PREDIKSI_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

type Deps = Option<Extension<G1LiveDeps>>;
type Env = Option<Extension<DataEnv>>;
type Aktor = Option<Extension<Principal>>;

fn galat(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

fn tolak(code: ProblemCode, detail: impl Into<String>) -> Response {
    ApiError::new(code, detail).into_response()
}

/// Problem response for statuses that `ProblemCode` does not cover.
fn masalah(status: StatusCode, code: &str, title: &str, detail: &str) -> Response {
    let body = json!({
        "type": format!("https://garda-inflasi.id/problems/{}", code.to_lowercase()),
        "title": title,
        "status": status.as_u16(),
        "detail": detail,
        "code": code,
    });
    let mut resp = (status, Json(body)).into_response();
    resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/problem+json"));
    resp
}

fn data_belum_cukup(detail: &str) -> Response {
    masalah(StatusCode::UNPROCESSABLE_ENTITY, "INSUFFICIENT_DATA", "Data Belum Cukup", detail)
}

fn galat_ml(e: MlCallError) -> Response {
    tracing::warn!(error = %e, "panggilan layanan ML gagal");
    match e {
        MlCallError::Unavailable(_) => tolak(ProblemCode::ServiceUnavailable, ML_MATI),
        MlCallError::Rejected(_) => ml_gagal(),
    }
}

/// The service answered, but not with something that may be stored.
fn ml_gagal() -> Response {
    masalah(
        StatusCode::BAD_GATEWAY,
        "ML_REJECTED",
        "Layanan ML Gagal",
        "Layanan ML menolak atau gagal memproses permintaan.",
    )
}

fn ok(data: impl serde::Serialize) -> Response {
    Json(json!({ "code": "OK", "data": data })).into_response()
}

fn created(data: impl serde::Serialize) -> Response {
    (StatusCode::CREATED, Json(json!({ "code": "CREATED", "data": data }))).into_response()
}

fn ops(deps: &Deps) -> Option<PgPrediksiOps> {
    deps.as_ref()?.ops_11_16.as_ref().map(|o| o.prediksi())
}

/// In the production data environment seed rows are not shown, so the published ML cycle can take their place.
fn tanpa_demo(env: &Env) -> bool {
    env.as_ref().is_some_and(|Extension(e)| *e == DataEnv::Prod)
}

fn hari_ini_wib() -> NaiveDate {
    (Utc::now() + TimeDelta::hours(7)).date_naive()
}

fn sejak_latih() -> NaiveDate {
    hari_ini_wib() - TimeDelta::days(RIWAYAT_LATIH_HARI)
}

#[derive(Debug, Default, Deserialize)]
struct ProyeksiQuery {
    kabupaten: Option<String>,
    horizon: Option<i32>,
}

impl ProyeksiQuery {
    fn baca(&self) -> Result<(String, i32), KernelError> {
        lingkup(self.kabupaten.as_deref(), self.horizon)
    }
}

/// Regency and horizon with their defaults (Banda Aceh, 14 days). A regency is a 4-digit BPS code.
fn lingkup(kabupaten: Option<&str>, horizon: Option<i32>) -> Result<(String, i32), KernelError> {
    let kab = kabupaten.map(str::trim).filter(|k| !k.is_empty()).unwrap_or(KABUPATEN_BAWAAN);
    let kab = validate_wilayah_kode(kab)?;
    if kab.len() != 4 || !kab.bytes().all(|b| b.is_ascii_digit()) {
        return Err(KernelError::Validation("kode kabupaten harus 4 digit".into()));
    }
    let horizon = validate_bounded_int("horizon", i64::from(horizon.unwrap_or(HORIZON_BAWAAN)), 1, 365)?;
    Ok((kab, i32::try_from(horizon).unwrap_or(HORIZON_BAWAAN)))
}

async fn list_prediksi(deps: Deps, env: Env, Query(q): Query<ProyeksiQuery>) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let (kab, horizon) = match q.baca() {
        Ok(v) => v,
        Err(e) => return galat(e),
    };
    ops.daftar(&kab, horizon, tanpa_demo(&env)).await.map_or_else(galat, ok)
}

async fn list_registri(deps: Deps, env: Env, Query(q): Query<ProyeksiQuery>) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let kab = match q.baca() {
        Ok((kab, _)) => kab,
        Err(e) => return galat(e),
    };
    ops.model(None, &kab, tanpa_demo(&env)).await.map_or_else(galat, ok)
}

async fn list_promosi(deps: Deps, Path(id): Path<String>) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    match ops.riwayat_promosi(&id).await {
        Ok(Some(data)) => ok(data),
        Ok(None) => tolak(ProblemCode::NotFound, "Model prediksi tidak ditemukan"),
        Err(e) => galat(e),
    }
}

async fn get_ml_status(deps: Deps) -> Response {
    let client = deps.as_ref().and_then(|Extension(d)| d.ml_client.as_ref());
    let versi = match client {
        Some(c) => c.health().await,
        None => None,
    };
    ok(json!({
        "dikonfigurasi": client.is_some(),
        "tersedia": versi.is_some(),
        "versi": versi.unwrap_or_default(),
    }))
}

async fn get_prediksi_detail(
    deps: Deps,
    env: Env,
    Path(kode): Path<String>,
    Query(q): Query<ProyeksiQuery>,
) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let (kom, kab, horizon) = match validate_komoditas_kode(&kode).and_then(|k| Ok((k, q.baca()?))) {
        Ok((kom, (kab, horizon))) => (kom, kab, horizon),
        Err(e) => return galat(e),
    };
    let prod = tanpa_demo(&env);
    match ops.detail(&kom, &kab, horizon, prod).await {
        Ok(Some(data)) => ok(data),
        // The production view reads the attached `ml` block, which explains by itself why nothing is available.
        Ok(None) if prod => ok(json!({})),
        Ok(None) => tolak(ProblemCode::NotFound, "Proyeksi tidak ditemukan"),
        Err(e) => galat(e),
    }
}

async fn export_prediksi(
    deps: Deps,
    env: Env,
    principal: Aktor,
    Path(kode): Path<String>,
    Query(q): Query<ProyeksiQuery>,
) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let (kom, kab, horizon) = match validate_komoditas_kode(&kode).and_then(|k| Ok((k, q.baca()?))) {
        Ok((kom, (kab, horizon))) => (kom, kab, horizon),
        Err(e) => return galat(e),
    };
    let aktor = principal.as_ref().map(|Extension(p)| p);
    match ops.ekspor(&kom, &kab, horizon, tanpa_demo(&env), aktor).await {
        Ok(Some(csv)) => {
            // Only a code that matched a stored projection reaches this point, but the header must stay valid.
            let aman: String =
                kom.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
            let mut resp = csv.into_response();
            let headers = resp.headers_mut();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
            if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"proyeksi_{aman}.csv\"")) {
                headers.insert(header::CONTENT_DISPOSITION, v);
            }
            resp
        }
        Ok(None) => tolak(ProblemCode::NotFound, "Proyeksi tidak ditemukan"),
        Err(e) => galat(e),
    }
}

/// Scenario to simulate. The base price always comes from the stored projection, never from the caller.
#[derive(Debug, Deserialize)]
struct SimulasiReq {
    komoditas_kode: String,
    kabupaten_kode: Option<String>,
    horizon_hari: Option<i32>,
    hujan_pct: Option<f64>,
    pasokan_pct: Option<f64>,
    subsidi_pct: Option<f64>,
}

impl SimulasiReq {
    fn input(&self) -> Result<SimulasiInput, &'static str> {
        let input = SimulasiInput {
            hujan_pct: self.hujan_pct.unwrap_or(CURAH_HUJAN_NORMAL),
            pasokan_pct: self.pasokan_pct.unwrap_or(0.0),
            subsidi_pct: self.subsidi_pct.unwrap_or(0.0),
        };
        if !(0.0..=300.0).contains(&input.hujan_pct) {
            return Err("hujan_pct harus 0-300");
        }
        if !(-50.0..=100.0).contains(&input.pasokan_pct) {
            return Err("pasokan_pct harus -50 sampai 100");
        }
        if !(0.0..=100.0).contains(&input.subsidi_pct) {
            return Err("subsidi_pct harus 0-100");
        }
        Ok(input)
    }
}

async fn simulasi_handler(
    deps: Deps,
    env: Env,
    principal: Aktor,
    LimitedJson(body): LimitedJson<SimulasiReq>,
) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let kom = match kode_komoditas(&body.komoditas_kode) {
        Ok(k) => k,
        Err(m) => return tolak(ProblemCode::ValidationFailed, m),
    };
    let (kab, horizon) = match lingkup(body.kabupaten_kode.as_deref(), body.horizon_hari) {
        Ok(v) => v,
        Err(e) => return galat(e),
    };
    let input = match body.input() {
        Ok(i) => i,
        Err(m) => return tolak(ProblemCode::ValidationFailed, m),
    };
    let dasar = match ops.dasar_simulasi(kom, &kab, horizon, tanpa_demo(&env)).await {
        Ok(Some(d)) => d,
        Ok(None) => {
            return tolak(
                ProblemCode::NotFound,
                "Proyeksi model produksi tidak ditemukan untuk skenario ini",
            );
        }
        Err(e) => return galat(e),
    };
    let hasil = match simulate_scenario(&dasar, input) {
        Ok(h) => h,
        Err(e) => return galat(e),
    };
    match ops.simpan_simulasi(input, &hasil, principal.as_ref().map(|Extension(p)| p)).await {
        Ok(id) => {
            let mut data = json!(hasil);
            data["id"] = json!(id);
            data["catatan"] = json!(CATATAN_KOEFISIEN);
            created(data)
        }
        Err(e) => galat(e),
    }
}

/// Model ids are BIGINT, sent as strings because JavaScript cannot hold them exactly; numbers are accepted too.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum IdModel {
    Teks(String),
    Angka(i64),
}

impl IdModel {
    fn into_string(self) -> String {
        match self {
            Self::Teks(s) => s,
            Self::Angka(n) => n.to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct BulkRegistriReq {
    #[serde(alias = "aksi")]
    action: String,
    ids: Vec<IdModel>,
}

async fn bulk_registri(
    deps: Deps,
    principal: Aktor,
    LimitedJson(body): LimitedJson<BulkRegistriReq>,
) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let aksi = match body.action.trim().to_ascii_lowercase().as_str() {
        "promosi" => AksiModel::Promosi,
        "arsip" => AksiModel::Arsip,
        _ => {
            return tolak(ProblemCode::ValidationFailed, "Aksi tidak valid; gunakan promosi atau arsip");
        }
    };
    if body.ids.is_empty() || body.ids.len() > MAKS_MODEL_PER_AKSI {
        return tolak(ProblemCode::ValidationFailed, format!("ids harus berisi 1-{MAKS_MODEL_PER_AKSI} model"));
    }
    let ids: Vec<String> = body.ids.into_iter().map(IdModel::into_string).collect();
    match ops.aksi_model(aksi, &ids, principal.as_ref().map(|Extension(p)| p)).await {
        Ok(hasil) => {
            let detail: Vec<Value> =
                hasil.gagal.iter().map(|(id, alasan)| json!({ "id": id, "alasan": alasan })).collect();
            ok(json!({ "berhasil": hasil.berhasil, "gagal": detail.len(), "detail": detail }))
        }
        Err(e) => galat(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct KomoditasReq {
    #[serde(default)]
    komoditas_kode: String,
}

fn kode_komoditas(raw: &str) -> Result<&str, &'static str> {
    let kode = raw.trim();
    if kode.is_empty() || kode.len() > 50 {
        return Err("komoditas_kode wajib diisi (maksimal 50 karakter)");
    }
    Ok(kode)
}

/// Database and ML client, both needed to train or refresh.
fn ops_dan_ml(deps: &Deps) -> Result<(PgPrediksiOps, &MlServiceClient), Response> {
    let client = deps.as_ref().and_then(|Extension(d)| d.ml_client.as_deref());
    match (ops(deps), client) {
        (Some(ops), Some(client)) => Ok((ops, client)),
        (_, None) => {
            Err(tolak(ProblemCode::ServiceUnavailable, "Layanan ML (ML_SERVICE_URL) belum dikonfigurasi"))
        }
        (None, _) => Err(tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG)),
    }
}

/// Train a candidate model on the real consumer prices of a commodity. No price is ever made up: with too little
/// history the answer is a 422 that says so.
async fn latih_handler(deps: Deps, principal: Aktor, LimitedJson(body): LimitedJson<KomoditasReq>) -> Response {
    let (ops, client) = match ops_dan_ml(&deps) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let kom = match kode_komoditas(&body.komoditas_kode) {
        Ok(k) => k,
        Err(m) => return tolak(ProblemCode::ValidationFailed, m),
    };
    latih(&ops, client, kom, principal.as_ref().map(|Extension(p)| p)).await.unwrap_or_else(|resp| resp)
}

async fn latih(
    ops: &PgPrediksiOps,
    client: &MlServiceClient,
    kom: &str,
    aktor: Option<&Principal>,
) -> Result<Response, Response> {
    if !ops.komoditas_ada(kom).await.map_err(galat)? {
        return Err(tolak(ProblemCode::NotFound, "Komoditas tidak ditemukan di data master"));
    }
    let seri = pilih_sumber(ops.seri_harga(kom, sejak_latih()).await.map_err(galat)?);
    if seri.is_empty() {
        return Err(data_belum_cukup(&format!(
            "Belum ada harga konsumen tervalidasi untuk komoditas ini dalam {RIWAYAT_LATIH_HARI} hari terakhir, jadi \
             model tidak dapat dilatih. Proyeksi dari siklus ML tetap terbit otomatis saat ada harga baru."
        )));
    }
    // The call happens outside any database transaction: when it fails, nothing has been written.
    let jawaban = client
        .trigger_post(false, "/train", &permintaan_latih(kom, &seri), ANGGARAN_ML)
        .await
        .map_err(galat_ml)?;
    let hasil = JawabanMl::baca(jawaban).and_then(|j| Ok((j.model(kom, Utc::now(), &seri)?, j)));
    let (model, jawaban) = hasil.map_err(|e| {
        tracing::error!(error = %e, komoditas = kom, "jawaban pelatihan ditolak");
        ml_gagal()
    })?;
    let Some(model) = model else {
        return Err(data_belum_cukup(&format!(
            "Data harga tervalidasi belum cukup untuk komoditas ini: {}.",
            jawaban.alasan_dilewati().unwrap_or("tidak ada seri yang dapat dilatih")
        )));
    };
    let id = ops.simpan_model(&model, aktor).await.map_err(galat)?;
    let tersimpan = ops.model(Some(id), KABUPATEN_BAWAAN, false).await.map_err(galat)?;
    Ok(created(tersimpan.into_iter().next()))
}

/// Recompute the projections of a production model from the newest prices, with the parameters found at training
/// time. A commodity whose projection comes from the ML cycle gets a new cycle instead.
async fn segarkan_handler(
    deps: Deps,
    env: Env,
    principal: Aktor,
    LimitedJson(body): LimitedJson<KomoditasReq>,
) -> Response {
    let (ops, client) = match ops_dan_ml(&deps) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let kom = match kode_komoditas(&body.komoditas_kode) {
        Ok(k) => k,
        Err(m) => return tolak(ProblemCode::ValidationFailed, m),
    };
    let aktor = principal.as_ref().map(|Extension(p)| p);
    segarkan(&ops, client, kom, tanpa_demo(&env), aktor).await.unwrap_or_else(|resp| resp)
}

async fn segarkan(
    ops: &PgPrediksiOps,
    client: &MlServiceClient,
    kom: &str,
    tanpa_demo: bool,
    aktor: Option<&Principal>,
) -> Result<Response, Response> {
    let model = ops.model_produksi(kom).await.map_err(galat)?;
    let model = match model {
        Some(m) if m.sumber == SUMBER_MODEL => m,
        // Where seed data is hidden, the visible projection of this commodity is the published one.
        Some(_) if !tanpa_demo => {
            return Err(tolak(
                ProblemCode::Conflict,
                "Model produksi komoditas ini adalah data demo; latih model terlebih dahulu.",
            ));
        }
        _ => {
            return if ops.terbit_untuk(kom).await.map_err(galat)? {
                mulai_siklus(client).await
            } else {
                Err(tolak(ProblemCode::NotFound, "Komoditas ini tidak punya model produksi."))
            };
        }
    };
    let metrik = model.metrik().map_err(galat)?;
    let seri = ops.seri_harga(kom, sejak_latih()).await.map_err(galat)?;
    let Some(body) = permintaan_segarkan(kom, &metrik, &seri) else {
        return Err(data_belum_cukup(
            "Tidak ada harga tervalidasi baru untuk kabupaten yang dilatih, jadi proyeksi tidak dapat disegarkan.",
        ));
    };
    let jawaban = client.trigger_post(false, "/refresh", &body, ANGGARAN_ML).await.map_err(galat_ml)?;
    let hasil = JawabanMl::baca(jawaban).and_then(|j| Ok((j.proyeksi(&seri)?, j)));
    let (proyeksi, jawaban) = hasil.map_err(|e| {
        tracing::error!(error = %e, komoditas = kom, "jawaban penyegaran ditolak");
        ml_gagal()
    })?;
    if proyeksi.is_empty() {
        return Err(data_belum_cukup(&format!(
            "Data harga tervalidasi belum cukup untuk komoditas ini: {}.",
            jawaban.alasan_dilewati().unwrap_or("tidak ada seri yang dapat diproyeksikan")
        )));
    }
    let n = ops.segarkan(kom, &model, &proyeksi, aktor).await.map_err(galat)?;
    Ok(ok(json!({ "proyeksi": n })))
}

/// Ask the worker for a new training cycle; it publishes the projections by itself when it finishes.
async fn mulai_siklus(client: &MlServiceClient) -> Result<Response, Response> {
    let (dimulai, pesan) = match client.worker_run(&client.control_url, &json!({})).await {
        Ok(_) => (true, "Siklus ML dimulai. Proyeksi baru terbit otomatis setelah siklus selesai."),
        Err(WorkerRunError::Busy) => {
            (false, "Siklus ML sedang berjalan. Proyeksi baru terbit otomatis setelah siklus selesai.")
        }
        Err(WorkerRunError::Rejected(e) | WorkerRunError::Unavailable(e)) => {
            tracing::warn!(error = %e, "ml-worker gagal dihubungi");
            return Err(tolak(ProblemCode::ServiceUnavailable, "Pipeline ML tidak terjangkau. Coba lagi beberapa saat."));
        }
    };
    Ok(ok(json!({ "proyeksi": 0, "siklus_dimulai": dimulai, "pesan": pesan })))
}

#[derive(Debug, Default, Deserialize)]
struct EvaluasiQuery {
    komoditas: Option<String>,
}

/// Stored backtest and realised accuracy, of all commodities or one. Figures cover the whole of Aceh; no row of a
/// single regency leaves the database.
async fn get_evaluasi(deps: Deps, Query(q): Query<EvaluasiQuery>) -> Response {
    let Some(ops) = deps.as_ref().and_then(|Extension(d)| d.ops_11_16.as_ref()).map(|o| o.ml_evaluasi()) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    let kode = match q.komoditas.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        Some(k) => match validate_komoditas_kode(k) {
            Ok(k) => Some(k),
            Err(e) => return galat(e),
        },
        None => None,
    };
    ops.baca(kode.as_deref(), hari_ini_wib()).await.map_or_else(galat, ok)
}

/// Compare due projections with the observed prices. Needs only the database, so it works while ML is down.
async fn evaluasi_handler(deps: Deps, principal: Aktor) -> Response {
    let Some(ops) = ops(&deps) else {
        return tolak(ProblemCode::ServiceUnavailable, BELUM_TERSAMBUNG);
    };
    match ops.evaluasi(hari_ini_wib(), principal.as_ref().map(|Extension(p)| p)).await {
        Ok(0) => ok(json!({
            "dievaluasi": 0,
            "pesan": "Tidak ada proyeksi model registri yang baru jatuh tempo dan punya harga pembanding. Proyeksi \
                      siklus ML dibandingkan otomatis dengan harga baru; lihat kolom MAPE realisasi.",
        })),
        Ok(n) => ok(json!({ "dievaluasi": n })),
        Err(e) => galat(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/prediksi", get(list_prediksi))
        .route("/v1/prediksi/registri", get(list_registri))
        .route("/v1/prediksi/registri/bulk", post(bulk_registri))
        .route("/v1/prediksi/registri/{id}/promosi", get(list_promosi))
        .route("/v1/prediksi/ml", get(get_ml_status))
        .route("/v1/prediksi/simulasi", post(simulasi_handler))
        .route("/v1/prediksi/latih", post(latih_handler))
        .route("/v1/prediksi/segarkan", post(segarkan_handler))
        .route("/v1/prediksi/evaluasi", get(get_evaluasi).post(evaluasi_handler))
        .route("/v1/prediksi/{kode}", get(get_prediksi_detail))
        .route("/v1/prediksi/{kode}/export", get(export_prediksi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_payloads_are_accepted_as_sent() {
        let b: BulkRegistriReq = serde_json::from_value(json!({ "action": "promosi", "ids": ["12", 7] })).unwrap();
        assert_eq!(b.action, "promosi");
        assert_eq!(b.ids.into_iter().map(IdModel::into_string).collect::<Vec<_>>(), ["12", "7"]);

        let s: SimulasiReq = serde_json::from_value(
            json!({ "komoditas_kode": "CBM-KRT", "hujan_pct": 150, "pasokan_pct": -10, "subsidi_pct": 5 }),
        )
        .unwrap();
        assert_eq!(s.input(), Ok(SimulasiInput { hujan_pct: 150.0, pasokan_pct: -10.0, subsidi_pct: 5.0 }));
        assert!(SimulasiReq { hujan_pct: Some(301.0), ..s }.input().is_err());
    }

    #[test]
    fn scope_defaults_to_banda_aceh_and_two_weeks() {
        assert_eq!(lingkup(None, None), Ok(("1171".into(), 14)));
        assert_eq!(lingkup(Some(" 1174 "), Some(7)), Ok(("1174".into(), 7)));
        for buruk in ["11", "11a1", "11/1", "1171;", "../1", "1171\u{202e}"] {
            assert!(matches!(lingkup(Some(buruk), None), Err(KernelError::Validation(_))), "{buruk}");
        }
        assert!(lingkup(None, Some(0)).is_err() && lingkup(None, Some(366)).is_err());
        assert!(validate_komoditas_kode("CBM-KRT").is_ok() && validate_komoditas_kode("<script>").is_err());
    }
}

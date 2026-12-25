//! Public/domain master-data HTTP routes (21 `/v1/master/*` endpoints; GET endpoints wired live to PG).

use std::sync::Arc;
use std::time::Duration;

use ::master::usulan::{Entitas, GalatMaster, Keputusan};
use axum::Router;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{
    AuthMode, LimitedJson, ProblemCode, RateScope, RoutePolicy, RouteTable, map_kernel_error as map_err,
};
use kernel::{KernelError, MAX_BULK_ITEMS, Principal, normalize_multiline, validate_code};
use postgres_primary::{LokasiFilter, PedagangFilter, PerubahanFilter, PgG1Repo, PgSecondaryOps, UsulanBaru};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::live::G1LiveDeps;
use crate::umum::{Halaman, galat, galat_kode, ok, pemanggil, teks, tidak_siap};

const ALASAN_MIN: usize = 3;

pub const MASTER_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/master/komoditas", "master.lihat", 64 * 1024, 10, "Daftar komoditas"),
    (Method::GET, "/v1/master/komoditas/{kode}", "master.lihat", 64 * 1024, 10, "Detail komoditas"),
    (Method::GET, "/v1/master/komoditas/{kode}/versi", "master.lihat", 64 * 1024, 10, "Riwayat versi komoditas"),
    (Method::DELETE, "/v1/master/komoditas/{kode}", "master.setujui", 64 * 1024, 10, "Hapus komoditas aman (409 bila dirujuk)"),
    (Method::POST, "/v1/master/komoditas/bulk", "master.ajukan|master.setujui", 256 * 1024, 15, "Usulan bulk komoditas"),
    (Method::GET, "/v1/master/wilayah", "master.lihat", 64 * 1024, 10, "Daftar kabupaten/kota"),
    (Method::GET, "/v1/master/wilayah/{kode}", "master.lihat", 64 * 1024, 10, "Detail wilayah"),
    (Method::GET, "/v1/master/pasar", "master.lihat", 64 * 1024, 10, "Daftar pasar"),
    (Method::GET, "/v1/master/pasar/{kode}", "master.lihat", 64 * 1024, 10, "Detail pasar"),
    (Method::DELETE, "/v1/master/pasar/{kode}", "master.setujui", 64 * 1024, 10, "Hapus pasar aman (409 bila dirujuk)"),
    (Method::GET, "/v1/master/kecamatan", "master.lihat", 64 * 1024, 10, "Daftar 290 kecamatan BPS"),
    (Method::GET, "/v1/master/kecamatan/{kode}", "master.lihat", 64 * 1024, 10, "Detail kecamatan"),
    (Method::GET, "/v1/master/satuan", "master.lihat", 64 * 1024, 10, "Daftar satuan"),
    (Method::GET, "/v1/master/pedagang", "master.lihat", 64 * 1024, 10, "Daftar pedagang per pasar"),
    (Method::GET, "/v1/master/lokasi-spasial", "master.lihat", 64 * 1024, 10, "Data lokasi spasial master"),
    (Method::GET, "/v1/master/perubahan", "master.lihat", 64 * 1024, 10, "Antrean usulan perubahan"),
    (Method::GET, "/v1/master/perubahan/{id}", "master.lihat", 64 * 1024, 10, "Detail usulan perubahan"),
    (Method::POST, "/v1/master/perubahan", "master.ajukan", 64 * 1024, 10, "Ajukan usulan perubahan"),
    (Method::POST, "/v1/master/perubahan/{id}/setujui", "master.setujui", 64 * 1024, 10, "Setujui usulan (SoD)"),
    (Method::POST, "/v1/master/perubahan/{id}/tolak", "master.setujui", 64 * 1024, 10, "Tolak usulan (SoD)"),
    (Method::POST, "/v1/master/perubahan/{id}/batalkan", "master.ajukan", 64 * 1024, 10, "Batalkan usulan milik sendiri"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in MASTER_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.auth_mode = AuthMode::Bearer;
        policy.rate_scope = RateScope::UserOrIp;
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

fn repo(deps: Option<Extension<G1LiveDeps>>) -> Result<Arc<PgG1Repo>, Box<Response>> {
    deps.and_then(|Extension(d)| d.pg).ok_or_else(|| Box::new(tidak_siap("master")))
}

fn ops(deps: Option<Extension<G1LiveDeps>>) -> Result<Arc<PgSecondaryOps>, Box<Response>> {
    deps.and_then(|Extension(d)| d.secondary).ok_or_else(|| Box::new(tidak_siap("master")))
}

pub fn map_master(e: GalatMaster) -> Response {
    match e {
        GalatMaster::Ditolak(p) => {
            let (status, kode, pesan) = p.rincian();
            galat_kode(status, kode, pesan)
        }
        GalatMaster::Lain(e) => map_err(e),
    }
}

fn detail(hasil: Result<Option<Value>, KernelError>, nama: &str, kode: &str) -> Response {
    match hasil {
        Ok(Some(data)) => ok(data),
        Ok(None) => galat(ProblemCode::NotFound, format!("{nama} '{kode}' tidak ditemukan")),
        Err(e) => map_err(e),
    }
}

/// Rows of the typed repository as JSON.
fn baris<T: serde::Serialize>(rows: Vec<T>) -> Vec<Value> {
    rows.into_iter().filter_map(|r| serde_json::to_value(r).ok()).collect()
}

/// `q` is what the web sends, `search` the older name.
#[derive(Debug, Default, Deserialize)]
struct MasterQuery {
    #[serde(alias = "search")]
    q: Option<String>,
    provinsi_kode: Option<String>,
    kabupaten_kode: Option<String>,
    pasar_id: Option<String>,
    jenis: Option<String>,
    aktif: Option<bool>,
    page: Option<i64>,
    limit: Option<i64>,
}

impl MasterQuery {
    /// Without `limit` a list is returned whole: the pickers of the web load it once.
    fn halaman(&self) -> Halaman {
        Halaman::baru(self.page, self.limit, 500, 500)
    }
}

async fn list_komoditas(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let hal = q.halaman();
    let pg = match repo(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match pg.list_komoditas(teks(q.q).as_deref(), hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(baris(data), total),
        Err(e) => map_err(e),
    }
}

async fn get_komoditas(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    detail(sec.get_komoditas_detail(&kode).await, "komoditas", &kode)
}

async fn get_komoditas_versi(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    sec.get_komoditas_versi(&kode).await.map_or_else(map_err, ok)
}

async fn list_wilayah(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let hal = q.halaman();
    let pg = match repo(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match pg.list_wilayah(teks(q.provinsi_kode).as_deref(), hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(baris(data), total),
        Err(e) => map_err(e),
    }
}

async fn list_pasar(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let hal = q.halaman();
    let pg = match repo(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match pg.list_pasar(teks(q.kabupaten_kode).as_deref(), hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(baris(data), total),
        Err(e) => map_err(e),
    }
}

async fn list_kecamatan(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let hal = q.halaman();
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let (kabupaten, cari) = (teks(q.kabupaten_kode), teks(q.q));
    match sec.list_kecamatan(kabupaten.as_deref(), cari.as_deref(), hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(data, total),
        Err(e) => map_err(e),
    }
}

async fn list_satuan(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match sec.list_satuan(teks(q.q).as_deref()).await {
        Ok(data) => {
            let total = data.len() as i64;
            Halaman { page: 1, limit: total }.jawab(data, total)
        }
        Err(e) => map_err(e),
    }
}

async fn list_pedagang(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let hal = q.halaman();
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let filter = PedagangFilter { pasar_id: teks(q.pasar_id), aktif: q.aktif, q: teks(q.q) };
    match sec.list_pedagang(&filter, hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(data, total),
        Err(e) => map_err(e),
    }
}

async fn list_lokasi_spasial(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let hal = q.halaman();
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let filter = LokasiFilter {
        jenis: teks(q.jenis).map(|j| j.to_ascii_uppercase()),
        kabupaten_kode: teks(q.kabupaten_kode),
        q: teks(q.q),
    };
    match sec.list_lokasi_spasial(&filter, hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(data, total),
        Err(e) => map_err(e),
    }
}

async fn get_wilayah_detail(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    detail(sec.get_wilayah_detail(&kode).await, "wilayah", &kode)
}

async fn get_pasar_detail(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let hasil = sec.get_pasar_detail(&kode).await;
    let versi = hasil.as_ref().ok().and_then(Option::as_ref).and_then(|d| d["versi"].as_i64());
    let mut resp = detail(hasil, "pasar", &kode);
    if let Some(etag) = versi.and_then(|v| HeaderValue::from_str(&format!("\"{v}\"")).ok()) {
        resp.headers_mut().insert(header::ETAG, etag);
    }
    resp
}

async fn get_kecamatan_detail(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    detail(sec.get_kecamatan_detail(&kode).await, "kecamatan", &kode)
}

async fn hapus(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    entitas: Entitas,
    kode: &str,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match sec.hapus_master_tx(entitas, kode, Some(uid), Some(&p)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => map_master(e),
    }
}

async fn delete_komoditas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(kode): Path<String>,
) -> Response {
    hapus(deps, principal, Entitas::Komoditas, &kode).await
}

async fn delete_pasar(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(kode): Path<String>,
) -> Response {
    hapus(deps, principal, Entitas::Pasar, &kode).await
}

#[derive(Debug, Default, Deserialize)]
struct PerubahanQuery {
    status: Option<String>,
    entitas: Option<String>,
    entitas_id: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

async fn list_perubahan(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<PerubahanQuery>) -> Response {
    let hal = Halaman::baru(q.page, q.limit, 50, 200);
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let filter = PerubahanFilter { status: teks(q.status), entitas: teks(q.entitas), entitas_id: teks(q.entitas_id) };
    if filter.status.as_deref().is_some_and(|s| !matches!(s, "MENUNGGU" | "DISETUJUI" | "DITOLAK")) {
        return galat(ProblemCode::ValidationFailed, "status harus MENUNGGU, DISETUJUI, atau DITOLAK");
    }
    match sec.list_perubahan_master(&filter, hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(data, total),
        Err(e) => map_err(e),
    }
}

async fn get_perubahan_detail(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    sec.get_perubahan_detail(id).await.map_or_else(map_master, ok)
}

/// Reason of a proposal or decision: `None` when blank, an error when too short to mean anything.
fn alasan(nilai: Option<&str>, wajib: bool) -> Result<Option<String>, KernelError> {
    match nilai.map(str::trim).filter(|v| !v.is_empty()) {
        None if wajib => Err(KernelError::Validation("alasan wajib diisi".into())),
        None => Ok(None),
        Some(v) => normalize_multiline("alasan", v, ALASAN_MIN, 1000, false).map(Some),
    }
}

#[derive(Debug, Deserialize)]
struct CreatePerubahanReq {
    entitas: String,
    entitas_id: String,
    jenis: Option<String>,
    perubahan: Map<String, Value>,
    alasan: Option<String>,
}

async fn create_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<CreatePerubahanReq>,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let siap = validate_code("entitas_id", &body.entitas_id, 1, 64)
        .and_then(|kode| Ok((kode, alasan(body.alasan.as_deref(), true)?)));
    let (kode, alasan) = match siap {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let usulan = UsulanBaru {
        entitas: &body.entitas,
        entitas_id: &kode,
        jenis: body.jenis.as_deref().unwrap_or("UBAH"),
        perubahan: &body.perubahan,
        alasan: alasan.as_deref(),
    };
    let hasil = match sec.create_perubahan_master_tx(&usulan, uid, Some(&p)).await {
        Ok(id) => sec.get_perubahan_detail(id).await,
        Err(e) => Err(e),
    };
    match hasil {
        Ok(data) => (StatusCode::CREATED, ok(data)).into_response(),
        Err(e) => map_master(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct KeputusanReq {
    alasan: Option<String>,
}

/// The body is optional: approving sends none, and withdrawing may leave the reason out.
async fn putuskan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    id: i64,
    keputusan: Keputusan,
    body: axum::body::Bytes,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let req: KeputusanReq = if body.iter().all(u8::is_ascii_whitespace) {
        KeputusanReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => return galat(ProblemCode::ValidationFailed, format!("payload JSON tidak valid: {e}")),
        }
    };
    let alasan = match alasan(req.alasan.as_deref(), keputusan == Keputusan::Tolak) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    match sec.decide_perubahan_master_tx(id, keputusan, uid, alasan.as_deref(), Some(&p)).await {
        Ok(()) => sec.get_perubahan_detail(id).await.map_or_else(map_master, ok),
        Err(e) => map_master(e),
    }
}

async fn setujui_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    putuskan(deps, principal, id, Keputusan::Setujui, body).await
}

async fn tolak_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    putuskan(deps, principal, id, Keputusan::Tolak, body).await
}

async fn cancel_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
    body: axum::body::Bytes,
) -> Response {
    putuskan(deps, principal, id, Keputusan::Batalkan, body).await
}

#[derive(Debug, Deserialize)]
struct BulkKomoditasReq {
    action: String,
    #[serde(alias = "kodes")]
    kode: Vec<String>,
}

async fn bulk_komoditas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkKomoditasReq>,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let sec = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if body.kode.is_empty() || body.kode.len() > MAX_BULK_ITEMS {
        return galat(ProblemCode::ValidationFailed, format!("jumlah kode bulk harus 1 hingga {MAX_BULK_ITEMS}"));
    }
    if let Some(e) = body.kode.iter().find_map(|k| validate_code("kode komoditas", k, 1, 64).err()) {
        return map_err(e);
    }
    let izin = match body.action.as_str() {
        "setujui" => "master.setujui",
        "ajukan_perubahan" | "arsipkan" => "master.ajukan",
        _ => return galat(ProblemCode::ValidationFailed, "aksi harus ajukan_perubahan, setujui, atau arsipkan"),
    };
    if !p.has_permission(izin) {
        return galat(ProblemCode::Forbidden, format!("Anda tidak memiliki izin {izin}"));
    }
    sec.bulk_komoditas_action_tx(&body.kode, &body.action, uid, Some(&p)).await.map_or_else(map_err, ok)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/master/komoditas", get(list_komoditas))
        .route(
            "/v1/master/komoditas/{kode}",
            get(get_komoditas).delete(delete_komoditas),
        )
        .route("/v1/master/komoditas/{kode}/versi", get(get_komoditas_versi))
        .route("/v1/master/komoditas/bulk", post(bulk_komoditas))
        .route("/v1/master/wilayah", get(list_wilayah))
        .route("/v1/master/wilayah/{kode}", get(get_wilayah_detail))
        .route("/v1/master/pasar", get(list_pasar))
        .route(
            "/v1/master/pasar/{kode}",
            get(get_pasar_detail).delete(delete_pasar),
        )
        .route("/v1/master/kecamatan", get(list_kecamatan))
        .route("/v1/master/kecamatan/{kode}", get(get_kecamatan_detail))
        .route("/v1/master/satuan", get(list_satuan))
        .route("/v1/master/pedagang", get(list_pedagang))
        .route("/v1/master/lokasi-spasial", get(list_lokasi_spasial))
        .route(
            "/v1/master/perubahan",
            get(list_perubahan).post(create_perubahan),
        )
        .route("/v1/master/perubahan/{id}", get(get_perubahan_detail))
        .route("/v1/master/perubahan/{id}/setujui", post(setujui_perubahan))
        .route("/v1/master/perubahan/{id}/tolak", post(tolak_perubahan))
        .route(
            "/v1/master/perubahan/{id}/batalkan",
            delete(cancel_perubahan).post(cancel_perubahan),
        )
}

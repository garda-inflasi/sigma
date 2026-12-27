//! Price & validation HTTP routes (all 10 `/v1/harga*` endpoints live against PG,
//! including 3-role SoD enforcement & `DITOLAK` audit logging).

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, Utc};
use harga::application::HargaError;
use harga::application::ports::inbound::{HasilKirim, Kebijakan, KirimHargaCommand};
use harga::domain::kiriman::KirimanMentah;
use harga::transisi::AksiHarga;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_core::{LimitedJson, ProblemCode, RoutePolicy, RouteTable, map_kernel_error as map_err};
use kernel::{
    KernelError, MAX_REASONABLE_PRICE_IDR, Principal, validate_aceh_coords,
    validate_code, validate_komoditas_kode, validate_price_idr,
};
use postgres_primary::{
    CakupanPeran, HargaFilter, MAKS_LIMIT_HARGA, PgOps0510,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::live::G1LiveDeps;
use crate::umum::{BulkReq, Halaman, catatan_bersih, galat, naikkan_epoch_dashboard, ok, pemanggil, rujukan, teks, tidak_siap};

/// Largest `ids` list of one bulk action: the validation table can select every row it loaded.
const MAKS_BULK_HARGA: usize = 1000;
const STATUS_ENTRI: &[&str] = &["DRAF", "DIAJUKAN", "DIVALIDASI", "DIPUBLIKASI", "DITOLAK", "KONFLIK"];
const TIDAK_DITEMUKAN: &str = "entri harga tidak ditemukan";

pub const HARGA_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/harga", "harga.lihat", 64 * 1024, 10, "Daftar entri harga terfilter cakupan"),
    (Method::GET, "/v1/harga/ringkasan", "harga.lihat", 64 * 1024, 10, "Ringkasan statistik harga"),
    (Method::GET, "/v1/harga/tren", "harga.lihat", 64 * 1024, 10, "Tren harga harian/periodik"),
    (Method::GET, "/v1/harga/saya", "harga.input", 64 * 1024, 10, "Entri harga milik pemanggil"),
    (Method::GET, "/v1/harga/{id}", "harga.lihat", 64 * 1024, 10, "Detail entri harga"),
    (Method::GET, "/v1/harga/{id}/riwayat", "harga.lihat|harga.input", 64 * 1024, 10, "Riwayat status entri harga"),
    (Method::GET, "/v1/harga/{id}/versi", "harga.lihat|harga.input", 64 * 1024, 10, "Versi entri harga"),
    (Method::GET, "/v1/harga/{id}/lineage", "harga.lihat|harga.input", 64 * 1024, 10, "Lineage data harga"),
    (Method::POST, "/v1/harga", "harga.input", 64 * 1024, 10, "Input entri harga"),
    (Method::POST, "/v1/harga/bulk", "harga.validasi|harga.publikasi|harga.input", 256 * 1024, 15, "Aksi massal validasi/publikasi/input"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in HARGA_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct HargaQuery {
    page: Option<i64>,
    limit: Option<i64>,
    status: Option<String>,
    wilayah: Option<String>,
    komoditas: Option<String>,
    pasar_id: Option<String>,
    urut: Option<String>,
    dari: Option<String>,
    sampai: Option<String>,
}

fn tanggal(nama: &str, nilai: Option<String>) -> Result<Option<NaiveDate>, KernelError> {
    teks(nilai)
        .map(|v| {
            NaiveDate::parse_from_str(&v, "%Y-%m-%d")
                .map_err(|_| KernelError::Validation(format!("{nama} harus berformat YYYY-MM-DD")))
        })
        .transpose()
}

impl HargaQuery {
    fn pisah(self) -> Result<(HargaFilter, Halaman), KernelError> {
        let status = teks(self.status);
        if let Some(s) = &status
            && !STATUS_ENTRI.contains(&s.as_str())
        {
            return Err(KernelError::Validation(format!("status harus salah satu dari {}", STATUS_ENTRI.join(", "))));
        }
        let filter = HargaFilter {
            status,
            kabupaten_kode: teks(self.wilayah),
            komoditas_kode: teks(self.komoditas),
            pasar_id: teks(self.pasar_id),
            dari: tanggal("dari", self.dari)?,
            sampai: tanggal("sampai", self.sampai)?,
            urut_skor: self.urut.as_deref() == Some("skor"),
        };
        Ok((filter, Halaman::baru(self.page, self.limit, 100, MAKS_LIMIT_HARGA)))
    }
}

#[derive(Debug, Default, Deserialize)]
struct RingkasanQuery { hari: Option<i64> }

#[derive(Debug, Default, Deserialize)]
struct TrenQuery { komoditas: Option<String>, wilayah: Option<String>, hari: Option<i64>, interval: Option<String> }

#[derive(Debug, Deserialize)]
pub struct CreateHargaReq {
    pub komoditas_kode: String,
    pub pasar_id: String,
    pub tipe: Option<String>,
    pub harga: i32,
    pub kualitas: Option<String>,
    pub kode_pedagang: Option<String>,
    pub catatan: Option<String>,
    pub idempotency_key: Option<String>,
    pub dicatat_pada: Option<DateTime<Utc>>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    #[serde(default)]
    pub pertahankan: bool,
}

/// Database access and the rows this caller may see.
struct Akses {
    live: G1LiveDeps,
    ops: Arc<PgOps0510>,
    principal: Principal,
    uid: Uuid,
    cakupan: CakupanPeran,
}

async fn akses(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Result<Akses, Box<Response>> {
    let (principal, uid) = pemanggil(principal)?;
    let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("harga"))) };
    let (Some(ops), Some(sec)) = (live.ops_05_10.clone(), live.secondary.clone()) else {
        return Err(Box::new(tidak_siap("harga")));
    };
    let cakupan = sec.load_cakupan_from_db(uid).await.map_err(|e| Box::new(map_err(e)))?;
    Ok(Akses { live, ops, principal, uid, cakupan })
}

impl Akses {
    /// Entry in scope with its numeric id. Out-of-scope entries answer 404, so their existence is not revealed.
    async fn entri(&self, id: &str) -> Result<(i64, Value), Box<Response>> {
        let r = rujukan(id, TIDAK_DITEMUKAN)?;
        let baris = self.ops.get_harga_scoped(&self.cakupan, &r).await.map_err(|e| Box::new(map_err(e)))?;
        baris
            .and_then(|v| Some((v["id"].as_str()?.parse().ok()?, v)))
            .ok_or_else(|| Box::new(galat(ProblemCode::NotFound, TIDAK_DITEMUKAN)))
    }
}

async fn daftar(a: Akses, q: HargaQuery) -> Response {
    let (filter, hal) = match q.pisah() {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    match a.ops.list_harga_scoped(&a.cakupan, &filter, hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(data, total),
        Err(e) => map_err(e),
    }
}

async fn list_harga(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<HargaQuery>,
) -> Response {
    match akses(deps, principal).await {
        Ok(a) => daftar(a, q).await,
        Err(r) => *r,
    }
}

/// Own entries only, also for roles that may see the whole province.
async fn list_saya(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<HargaQuery>,
) -> Response {
    match akses(deps, principal).await {
        Ok(mut a) => {
            a.cakupan = CakupanPeran { semua: false, kabupaten_kode: None, pemilik_id: Some(a.uid) };
            daftar(a, q).await
        }
        Err(r) => *r,
    }
}

async fn ringkasan_harga(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<RingkasanQuery>,
) -> Response {
    let a = match akses(deps, principal).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match a.ops.harga_ringkasan(&a.cakupan, Some(q.hari.unwrap_or(7))).await {
        Ok(data) => ok(data),
        Err(e) => map_err(e),
    }
}

async fn tren_harga(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<TrenQuery>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return tidak_siap("harga");
    };
    let (Some(komoditas), Some(wilayah)) = (teks(q.komoditas), teks(q.wilayah)) else {
        return galat(ProblemCode::ValidationFailed, "komoditas dan wilayah wajib diisi");
    };
    let mingguan = match q.interval.as_deref() {
        None | Some("" | "harian") => false,
        Some("mingguan") => true,
        Some(_) => return galat(ProblemCode::ValidationFailed, "interval harus harian atau mingguan"),
    };
    match ops.harga_tren(&komoditas, &wilayah, q.hari.unwrap_or(45), mingguan).await {
        Ok(data) => ok(data),
        Err(e) => map_err(e),
    }
}

async fn get_detail(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<String>,
) -> Response {
    let a = match akses(deps, principal).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match a.entri(&id).await {
        Ok((_, data)) => ok(data),
        Err(r) => *r,
    }
}

async fn get_riwayat(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<String>,
) -> Response {
    let a = match akses(deps, principal).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match a.entri(&id).await {
        Ok((id, _)) => a.ops.get_harga_riwayat(id).await.map_or_else(map_err, ok),
        Err(r) => *r,
    }
}

async fn get_versi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<String>,
) -> Response {
    let a = match akses(deps, principal).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match a.entri(&id).await {
        Ok((id, _)) => a.ops.get_harga_versi(id).await.map_or_else(map_err, ok),
        Err(r) => *r,
    }
}

async fn get_lineage(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<String>,
) -> Response {
    let a = match akses(deps, principal).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    match a.entri(&id).await {
        Ok((id, entri)) => a.ops.get_harga_lineage(id, &entri).await.map_or_else(map_err, ok),
        Err(r) => *r,
    }
}

fn kode_bersih(nama: &str, nilai: Option<&str>, maks: usize) -> Result<Option<String>, KernelError> {
    match nilai {
        Some(v) if !v.trim().is_empty() => validate_code(nama, v, 1, maks).map(Some),
        _ => Ok(None),
    }
}

fn masukan(headers: &HeaderMap, body: CreateHargaReq, p: Principal, uid: Uuid) -> Result<KirimHargaCommand, KernelError> {
    validate_price_idr(i64::from(body.harga), 1, MAX_REASONABLE_PRICE_IDR)?;
    if let (Some(lat), Some(lng)) = (body.lat, body.lng) {
        validate_aceh_coords(lat, lng)?;
    }
    let kunci = headers.get("idempotency-key").and_then(|v| v.to_str().ok()).filter(|s| !s.trim().is_empty());
    let kiriman = KirimanMentah {
        komoditas_kode: validate_komoditas_kode(&body.komoditas_kode)?,
        pasar_id: validate_code("pasar_id", &body.pasar_id, 1, 64)?,
        tipe: teks(body.tipe).unwrap_or_else(|| "KONSUMEN".into()).to_ascii_uppercase(),
        harga: body.harga.into(),
        kualitas: teks(body.kualitas),
        kode_pedagang: kode_bersih("kode_pedagang", body.kode_pedagang.as_deref(), 32)?,
        catatan: catatan_bersih("catatan", body.catatan.as_deref(), 500)?,
        dicatat_pada: body.dicatat_pada,
        lat: body.lat,
        lng: body.lng,
        ..KirimanMentah::default()
    };
    Ok(KirimHargaCommand {
        petugas_id: uid,
        pelaku: p,
        kunci: kode_bersih("idempotency_key", kunci.or(body.idempotency_key.as_deref()), 128)?,
        tugas_id: None,
        kiriman,
        perangkat_id: None,
        versi_app: None,
        kebijakan: Kebijakan::Web { pertahankan: body.pertahankan },
    })
}

/// The web shows every rule that is broken as `400`.
fn galat_kirim(e: HargaError) -> Response {
    map_err(match e {
        HargaError::Repo(e) => KernelError::Internal(e.to_string()),
        HargaError::Kiriman(_)
        | HargaError::AcuanTidakAktif
        | HargaError::KodeEtikBelum
        | HargaError::TugasTidakCocok
        | HargaError::KunciDipakaiUlang => KernelError::Validation(e.to_string()),
        HargaError::EntriTidakDitemukan => KernelError::NotFound(e.to_string()),
        HargaError::Ditolak(_) => KernelError::Conflict(e.to_string()),
    })
}

/// Shared handler used by both `POST /v1/harga` and `POST /v1/lapangan/harga`.
pub async fn kirim_lapangan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<CreateHargaReq>,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(uc) = deps.and_then(|Extension(d)| d.harga) else {
        return tidak_siap("harga");
    };
    let cmd = match masukan(&headers, body, p, uid) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    match uc.kirim.jalankan(cmd).await {
        Ok(HasilKirim::Tersimpan(e) | HasilKirim::Konflik(e, ..)) => {
            let data = json!({ "id": e.id, "status": e.status.nama() });
            (StatusCode::CREATED, Json(json!({ "code": "CREATED", "data": data }))).into_response()
        }
        Ok(HasilKirim::Diulang(e)) => {
            let mut resp = ok(json!({ "id": e.id, "status": e.status.nama() }));
            resp.headers_mut().insert("idempotent-replayed", HeaderValue::from_static("true"));
            resp
        }
        // The offline queue of the web shows both prices and lets the officer choose.
        Ok(HasilKirim::Bentrok(lain)) => {
            let versi_server = json!({
                "id": lain.id,
                "harga": lain.harga,
                "dicatat_pada": lain.dicatat_pada.to_rfc3339(),
                "petugas": lain.petugas_nama,
            });
            let isi = json!({
                "code": "409",
                "message": "petugas lain sudah mencatat harga berbeda untuk pasar dan komoditas ini",
                "data": { "versi_server": versi_server },
            });
            (StatusCode::CONFLICT, Json(isi)).into_response()
        }
        Err(e) => galat_kirim(e),
    }
}

async fn bulk_harga(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkReq>,
) -> Response {
    let Some(aksi) = AksiHarga::parse(&body.action) else {
        return galat(ProblemCode::ValidationFailed, "action harus ajukan, validasi, publikasi, tolak, atau kembalikan");
    };
    let a = match akses(deps, principal).await {
        Ok(a) => a,
        Err(r) => return *r,
    };
    if !a.principal.has_permission(aksi.izin()) {
        return galat(ProblemCode::Forbidden, format!("Anda tidak memiliki izin {}", aksi.izin()));
    }
    let ids = match body.daftar_id(MAKS_BULK_HARGA) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let alasan = match catatan_bersih("alasan", body.alasan.as_deref(), 1000) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    if aksi.alasan_wajib() && alasan.as_deref().is_none_or(|v| v.chars().count() < 3) {
        return galat(ProblemCode::ValidationFailed, "alasan penolakan minimal 3 karakter");
    }
    match a.ops.bulk_harga_tx(&ids, aksi, a.uid, &a.cakupan, alasan.as_deref(), Some(&a.principal)).await {
        Ok(hasil) => {
            if !hasil.berhasil.is_empty() {
                naikkan_epoch_dashboard(&a.live).await;
            }
            ok(hasil.to_json())
        }
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/harga", get(list_harga).post(kirim_lapangan))
        .route("/v1/harga/ringkasan", get(ringkasan_harga))
        .route("/v1/harga/tren", get(tren_harga))
        .route("/v1/harga/saya", get(list_saya))
        .route("/v1/harga/bulk", post(bulk_harga))
        .route("/v1/harga/{id}", get(get_detail))
        .route("/v1/harga/{id}/riwayat", get(get_riwayat))
        .route("/v1/harga/{id}/versi", get(get_versi))
        .route("/v1/harga/{id}/lineage", get(get_lineage))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_of_the_validation_table_are_read() {
        let q: HargaQuery = serde_json::from_value(json!({
            "status": "DIAJUKAN", "wilayah": "1171", "komoditas": "CBM-KRT", "urut": "skor",
            "dari": "2026-12-01", "sampai": "2026-12-21", "limit": 500
        }))
        .unwrap();
        let (f, hal) = q.pisah().unwrap();
        assert_eq!((f.status.as_deref(), f.kabupaten_kode.as_deref()), (Some("DIAJUKAN"), Some("1171")));
        assert_eq!(f.sampai, NaiveDate::from_ymd_opt(2026, 12, 21));
        assert!(f.urut_skor);
        assert_eq!(hal.limit, 500);
    }

    #[test]
    fn wrong_filter_values_are_rejected_and_blank_ones_ignored() {
        for salah in [json!({ "status": "SELESAI" }), json!({ "dari": "21-12-2026" })] {
            assert!(serde_json::from_value::<HargaQuery>(salah).unwrap().pisah().is_err());
        }
        let kosong: HargaQuery = serde_json::from_value(json!({ "status": "", "wilayah": " " })).unwrap();
        assert_eq!(kosong.pisah().unwrap().0, HargaFilter::default());
    }
}

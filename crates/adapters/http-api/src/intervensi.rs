//! Interventions: the board, its stages, tiered approvals and bulk actions.

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{LimitedJson, ProblemCode, RoutePolicy, RouteTable, map_kernel_error};
use kernel::{KernelError, Principal, normalize_single_line, validate_code, validate_komoditas_kode, validate_wilayah_kode};
use postgres_primary::ops_11_16::PgOps1116;
use postgres_primary::{AksiKartu, KartuBaru, Pelaku};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::live::G1LiveDeps;
use crate::umum::{IdBaris, catatan_bersih, galat, ok, pemanggil, teks, tidak_siap};

/// Approving needs the permission of the step, which the handler checks; either one opens the route.
const IZIN_PUTUS: &str = "intervensi.setujui|intervensi.setujui_fiskal";
const IZIN_PINDAH: &str = "intervensi.kelola|intervensi.setujui|intervensi.setujui_fiskal";

pub const INTERVENSI_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/intervensi", "intervensi.lihat", 64 * 1024, 10, "Daftar kartu kanban intervensi"),
    (Method::GET, "/v1/intervensi/tahap", "intervensi.lihat", 64 * 1024, 10, "Definisi 16 tahap (intervensi-tahap.json)"),
    (Method::GET, "/v1/intervensi/alur", "intervensi.lihat", 64 * 1024, 10, "Daftar alur persetujuan beserta langkahnya"),
    (Method::GET, "/v1/intervensi/persetujuan", "intervensi.lihat", 64 * 1024, 10, "Permintaan persetujuan beserta langkahnya"),
    (Method::GET, "/v1/intervensi/{id}/riwayat", "intervensi.lihat", 64 * 1024, 10, "Riwayat kartu dan keputusan"),
    (Method::POST, "/v1/intervensi", "intervensi.kelola", 64 * 1024, 10, "Buat kartu intervensi baru"),
    (Method::POST, "/v1/intervensi/{id}/persetujuan", "intervensi.kelola", 64 * 1024, 10, "Ajukan persetujuan berjenjang"),
    (Method::POST, "/v1/intervensi/persetujuan/{pid}/keputusan", IZIN_PUTUS, 64 * 1024, 10, "Setujui atau tolak langkah yang menunggu"),
    (Method::POST, "/v1/intervensi/bulk", "intervensi.kelola", 256 * 1024, 15, "Tugaskan atau eskalasi beberapa kartu"),
    (Method::PATCH, "/v1/intervensi/{id}/tahap", IZIN_PINDAH, 64 * 1024, 10, "Pindah tahap (cek versi dan izin tiap tahap)"),
];

const MAKS_BULK: usize = 100;
const MAKS_PENANGGUNG_JAWAB: usize = 20;
const KARTU_TIDAK_ADA: &str = "Kartu intervensi tidak ditemukan";

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in INTERVENSI_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

type Deps = Option<Extension<G1LiveDeps>>;
type Masuk = Option<Extension<Principal>>;
type Hasil<T> = Result<T, Box<Response>>;

fn kernel(e: KernelError) -> Box<Response> {
    Box::new(map_kernel_error(e))
}

fn salah(pesan: impl Into<String>) -> Box<Response> {
    Box::new(galat(ProblemCode::ValidationFailed, pesan))
}

fn jawab(hasil: Hasil<Response>) -> Response {
    hasil.unwrap_or_else(|r| *r)
}

fn ops(deps: Deps) -> Hasil<(G1LiveDeps, PgOps1116)> {
    let siap = deps.and_then(|Extension(d)| d.ops_11_16.clone().map(|o| (d, (*o).clone())));
    siap.ok_or_else(|| Box::new(tidak_siap("intervensi")))
}

/// Signed-in caller with their scope as stored now, not as it was when the token was made.
async fn pelaku(live: &G1LiveDeps, principal: Masuk) -> Hasil<Pelaku> {
    let (principal, id) = pemanggil(principal)?;
    let sec = live.secondary.as_ref().ok_or_else(|| Box::new(tidak_siap("intervensi")))?;
    let cakupan = sec.load_cakupan_from_db(id).await.map_err(kernel)?;
    Ok(Pelaku { id, principal, cakupan })
}

/// Card by UUID or by its display code (`INT-301`).
async fn kartu(ops: &PgOps1116, id_atau_kode: &str) -> Hasil<Uuid> {
    let id = ops.resolve_intervensi_id(id_atau_kode).await.map_err(kernel)?;
    id.ok_or_else(|| Box::new(galat(ProblemCode::NotFound, KARTU_TIDAK_ADA)))
}

fn pilihan(nama: &str, nilai: Option<String>, sah: &[&str]) -> Hasil<Option<String>> {
    match teks(nilai) {
        Some(v) if !sah.contains(&v.as_str()) => Err(salah(format!("{nama} harus salah satu dari {}", sah.join(", ")))),
        v => Ok(v),
    }
}

const SIKLUS: &[&str] = &["NORMAL", "TEKANAN", "SURPLUS"];
const PRIORITAS: &[&str] = &["TINGGI", "SEDANG", "RENDAH"];

#[derive(Debug, Deserialize)]
struct SaringanKartu {
    siklus: Option<String>,
    tahap: Option<String>,
    prioritas: Option<String>,
}

async fn daftar(deps: Deps, Query(q): Query<SaringanKartu>) -> Response {
    jawab(async {
        let (_, ops) = ops(deps)?;
        let siklus = pilihan("siklus", q.siklus, SIKLUS)?;
        let prioritas = pilihan("prioritas", q.prioritas, PRIORITAS)?;
        let kartu = ops.intervensi_daftar(siklus.as_deref(), teks(q.tahap).as_deref(), prioritas.as_deref()).await;
        Ok(ok(kartu.map_err(kernel)?))
    }.await)
}

async fn tahap(deps: Deps) -> Response {
    jawab(async { Ok(ok(ops(deps)?.1.list_intervensi_tahap().await.map_err(kernel)?)) }.await)
}

async fn alur(deps: Deps) -> Response {
    jawab(async { Ok(ok(ops(deps)?.1.list_intervensi_alur().await.map_err(kernel)?)) }.await)
}

#[derive(Debug, Deserialize)]
struct SaringanPersetujuan {
    status: Option<String>,
}

async fn persetujuan(deps: Deps, Query(q): Query<SaringanPersetujuan>) -> Response {
    jawab(async {
        let (_, ops) = ops(deps)?;
        let status = pilihan("status", q.status, &["MENUNGGU", "DISETUJUI", "DITOLAK"])?;
        Ok(ok(ops.intervensi_persetujuan(status.as_deref()).await.map_err(kernel)?))
    }.await)
}

async fn riwayat(deps: Deps, Path(id): Path<String>) -> Response {
    jawab(async {
        let (_, ops) = ops(deps)?;
        let id = kartu(&ops, &id).await?;
        Ok(ok(ops.intervensi_riwayat(id).await.map_err(kernel)?))
    }.await)
}

#[derive(Debug, Deserialize)]
struct BuatReq {
    judul: String,
    #[serde(default)]
    deskripsi: String,
    siklus: String,
    prioritas: String,
    komoditas_kode: String,
    kabupaten_kode: String,
    tenggat: DateTime<Utc>,
    ews_alert_id: Option<IdBaris>,
    #[serde(default)]
    penanggung_jawab_ids: Vec<Uuid>,
}

impl BuatReq {
    fn kartu(self) -> Hasil<KartuBaru> {
        let wajib = |nama, nilai, sah| pilihan(nama, Some(nilai), sah)?.ok_or_else(|| salah(format!("{nama} wajib diisi")));
        if self.penanggung_jawab_ids.len() > MAKS_PENANGGUNG_JAWAB {
            return Err(salah(format!("penanggung jawab paling banyak {MAKS_PENANGGUNG_JAWAB} orang")));
        }
        Ok(KartuBaru {
            siklus: wajib("siklus", self.siklus, SIKLUS)?,
            prioritas: wajib("prioritas", self.prioritas, PRIORITAS)?,
            judul: normalize_single_line("judul", &self.judul, 1, 255).map_err(kernel)?,
            deskripsi: catatan_bersih("deskripsi", Some(&self.deskripsi), 5000).map_err(kernel)?.unwrap_or_default(),
            komoditas_kode: validate_komoditas_kode(&self.komoditas_kode).map_err(kernel)?,
            kabupaten_kode: validate_wilayah_kode(&self.kabupaten_kode).map_err(kernel)?,
            tenggat: self.tenggat,
            ews_alert_id: self.ews_alert_id.map(|IdBaris(id)| id),
            penanggung_jawab: self.penanggung_jawab_ids,
        })
    }
}

fn dibuat(data: Value) -> Response {
    (StatusCode::CREATED, Json(json!({ "code": "201", "data": data }))).into_response()
}

async fn buat(deps: Deps, principal: Masuk, LimitedJson(req): LimitedJson<BuatReq>) -> Response {
    jawab(async {
        let (live, ops) = ops(deps)?;
        let baru = req.kartu()?;
        let p = pelaku(&live, principal).await?;
        Ok(dibuat(ops.intervensi_buat(&p, &baru).await.map_err(kernel)?))
    }.await)
}

#[derive(Debug, Deserialize)]
struct PindahReq {
    tahap: String,
    /// Place in the target column, counted from 0.
    #[serde(default)]
    urutan: u32,
    versi: Option<i32>,
}

/// The version the caller saw comes in the body, or in `If-Match`.
async fn pindah(
    deps: Deps,
    principal: Masuk,
    headers: HeaderMap,
    Path(id): Path<String>,
    LimitedJson(req): LimitedJson<PindahReq>,
) -> Response {
    jawab(async {
        let (live, ops) = ops(deps)?;
        let if_match = headers.get(header::IF_MATCH).and_then(|v| v.to_str().ok()).and_then(|v| v.trim_matches('"').parse().ok());
        let versi = if_match.or(req.versi).filter(|v| *v > 0).ok_or_else(|| salah("versi wajib diisi"))?;
        let tahap = validate_code("tahap", &req.tahap, 2, 100).map_err(kernel)?;
        let p = pelaku(&live, principal).await?;
        let id = kartu(&ops, &id).await?;
        let versi = ops.intervensi_pindah(&p, id, &tahap, req.urutan as usize, versi).await.map_err(kernel)?;
        let mut resp = ok(json!({ "id": id, "tahap": tahap, "versi": versi }));
        if let Ok(etag) = HeaderValue::from_str(&format!("\"{versi}\"")) {
            resp.headers_mut().insert(header::ETAG, etag);
        }
        Ok(resp)
    }.await)
}

#[derive(Debug, Deserialize)]
struct AjukanReq {
    tahap_tujuan: String,
    catatan: Option<String>,
}

async fn ajukan(deps: Deps, principal: Masuk, Path(id): Path<String>, LimitedJson(req): LimitedJson<AjukanReq>) -> Response {
    jawab(async {
        let (live, ops) = ops(deps)?;
        let tujuan = validate_code("tahap_tujuan", &req.tahap_tujuan, 2, 100).map_err(kernel)?;
        let catatan = catatan_bersih("catatan", req.catatan.as_deref(), 500).map_err(kernel)?.unwrap_or_default();
        let p = pelaku(&live, principal).await?;
        let id = kartu(&ops, &id).await?;
        Ok(dibuat(ops.intervensi_ajukan(&p, id, &tujuan, &catatan).await.map_err(kernel)?))
    }.await)
}

#[derive(Debug, Deserialize)]
struct PutusReq {
    keputusan: String,
    catatan: Option<String>,
}

async fn putus(deps: Deps, principal: Masuk, Path(pid): Path<String>, LimitedJson(req): LimitedJson<PutusReq>) -> Response {
    jawab(async {
        let (live, ops) = ops(deps)?;
        let pid = pid.parse::<i64>().map_err(|_| Box::new(galat(ProblemCode::NotFound, "Permintaan persetujuan tidak ditemukan")))?;
        let setuju = match req.keputusan.as_str() {
            "SETUJU" => true,
            "TOLAK" => false,
            _ => return Err(salah("keputusan harus SETUJU atau TOLAK")),
        };
        let catatan = catatan_bersih("catatan", req.catatan.as_deref(), 500).map_err(kernel)?.unwrap_or_default();
        let p = pelaku(&live, principal).await?;
        Ok(ok(ops.intervensi_putus(&p, pid, setuju, &catatan).await.map_err(kernel)?))
    }.await)
}

#[derive(Debug, Deserialize)]
struct BulkKartuReq {
    action: String,
    ids: Vec<Uuid>,
}

async fn bulk(deps: Deps, principal: Masuk, LimitedJson(req): LimitedJson<BulkKartuReq>) -> Response {
    jawab(async {
        let (live, ops) = ops(deps)?;
        let aksi = match req.action.as_str() {
            "tugaskan" => AksiKartu::Tugaskan,
            "eskalasi" => AksiKartu::Eskalasi,
            _ => return Err(salah("action harus tugaskan atau eskalasi")),
        };
        if req.ids.is_empty() || req.ids.len() > MAKS_BULK {
            return Err(salah(format!("jumlah ids harus 1 hingga {MAKS_BULK}")));
        }
        let mut ids: Vec<Uuid> = Vec::with_capacity(req.ids.len());
        for id in req.ids {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let p = pelaku(&live, principal).await?;
        Ok(ok(ops.intervensi_bulk(&p, aksi, &ids).await.map_err(kernel)?))
    }.await)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/intervensi", get(daftar).post(buat))
        .route("/v1/intervensi/tahap", get(tahap))
        .route("/v1/intervensi/alur", get(alur))
        .route("/v1/intervensi/persetujuan", get(persetujuan))
        .route("/v1/intervensi/persetujuan/{pid}/keputusan", post(putus))
        .route("/v1/intervensi/bulk", post(bulk))
        .route("/v1/intervensi/{id}/riwayat", get(riwayat))
        .route("/v1/intervensi/{id}/persetujuan", post(ajukan))
        .route("/v1/intervensi/{id}/tahap", patch(pindah))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_of_the_web_becomes_a_card() {
        let badan = json!({
            "judul": " Operasi pasar cabai ", "deskripsi": "", "siklus": "TEKANAN", "prioritas": "TINGGI",
            "komoditas_kode": "CABAI-MERAH", "kabupaten_kode": "1171", "tenggat": "2026-12-24T16:59:00.000Z",
            "penanggung_jawab_ids": ["7edbb8e4-9774-4334-a16d-c14e3a2ef769"],
        });
        let baca = |b: &Value| serde_json::from_value::<BuatReq>(b.clone()).unwrap().kartu();
        let k = baca(&badan).unwrap();
        assert_eq!((k.judul.as_str(), k.siklus.as_str(), k.penanggung_jawab.len()), ("Operasi pasar cabai", "TEKANAN", 1));
        assert_eq!(k.tenggat.to_rfc3339(), "2026-12-24T16:59:00+00:00");
        for (kolom, nilai) in [("siklus", "WASPADA"), ("prioritas", ""), ("judul", "  "), ("kabupaten_kode", "x")] {
            let mut b = badan.clone();
            b[kolom] = json!(nilai);
            assert_eq!(baca(&b).unwrap_err().status(), StatusCode::BAD_REQUEST, "{kolom}");
        }
    }
}

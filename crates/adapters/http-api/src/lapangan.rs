//! Field-survey PWA HTTP routes (`/v1/lapangan/*`), reusing
//! `harga::kirim_lapangan`.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal, validate_code};
use lapangan::application::ports::inbound::{
    BuatTugasCommand, DetailTugasQuery, Peminta, Persetujuan, SelesaikanTugasCommand, SetujuiKodeEtikCommand,
    TugasSayaQuery, TugasTerbaca, UbahTugasCommand, UbahanTugas, UnduhFotoQuery, UnggahFotoCommand,
};
use lapangan::application::ports::outbound::{Penerima, RincianKomoditas};
use lapangan::application::{LapanganError, LapanganUseCases};
use lapangan::domain::acuan::{Acuan, bulatkan};
use lapangan::domain::foto::{AksesFoto, Ukuran};
use lapangan::domain::kode_etik::KodeEtik;
use lapangan::domain::tugas::{Cakupan, RencanaTugas, TugasId};
use postgres_primary::CakupanPeran;
use security::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::harga::kirim_lapangan;
use crate::live::G1LiveDeps;
use crate::umum::{BulkReq, galat, ok, pemanggil, tidak_siap};

pub const PHOTO_UPLOAD_LIMIT_BYTES: usize = 5 * 1024 * 1024;

const IZIN_TUGAS: &str = "tugas.lihat_sendiri|tugas.kelola";
const IZIN_KODE_ETIK: &str = "harga.input|tugas.lihat_sendiri|tugas.kelola";
const MAKS_BULK_TUGAS: usize = 500;

pub const LAPANGAN_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/lapangan/tugas/saya", IZIN_TUGAS, 64 * 1024, 10, "Daftar tugas petugas aktif"),
    (Method::POST, "/v1/lapangan/tugas", "tugas.kelola", 64 * 1024, 15, "Beri tugas ke satu atau beberapa petugas"),
    (Method::GET, "/v1/lapangan/tugas/penerima", "tugas.kelola", 64 * 1024, 10, "Petugas yang bisa diberi tugas"),
    (Method::PATCH, "/v1/lapangan/tugas/{id}", "tugas.kelola", 64 * 1024, 15, "Ubah tugas yang belum selesai"),
    (Method::GET, "/v1/lapangan/tugas/{id}", IZIN_TUGAS, 64 * 1024, 10, "Detail tugas lapangan"),
    (Method::POST, "/v1/lapangan/tugas/bulk", IZIN_TUGAS, 256 * 1024, 15, "Tandai selesai atau unduh acuan beberapa tugas"),
    (Method::POST, "/v1/lapangan/harga", "harga.input", 64 * 1024, 10, "Kiriman harga sync PWA (reuse harga)"),
    (Method::POST, "/v1/lapangan/harga/{id}/foto", "harga.input", PHOTO_UPLOAD_LIMIT_BYTES, 30, "Upload foto bukti lapangan (maks 5 MB)"),
    (Method::GET, "/v1/lapangan/harga/{id}/foto", "harga.input|harga.lihat|harga.validasi", 64 * 1024, 45, "Foto bukti asli, atau kecil dengan ?ukuran=thumb (nosniff, ETag)"),
    (Method::GET, "/v1/lapangan/acuan", "harga.input", 64 * 1024, 10, "Data acuan offline PWA"),
    (Method::GET, "/v1/lapangan/kode-etik", IZIN_KODE_ETIK, 64 * 1024, 10, "Status & teks kode etik"),
    (Method::POST, "/v1/lapangan/kode-etik/setuju", IZIN_KODE_ETIK, 64 * 1024, 10, "Persetujuan kode etik pencacah"),
    (Method::GET, "/v1/lapangan/kinerja", "tugas.lihat_sendiri|tugas.kelola|dashboard.operasional", 64 * 1024, 10, "Metrik kinerja petugas"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in LAPANGAN_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

fn map_err(e: KernelError) -> Response {
    let (code, detail) = match e {
        KernelError::Validation(m) => (ProblemCode::ValidationFailed, m),
        KernelError::NotFound(m) => (ProblemCode::NotFound, m),
        KernelError::Conflict(m) => (ProblemCode::Conflict, m),
        KernelError::Forbidden(m) => (ProblemCode::Forbidden, m),
        KernelError::Unauthorized(m) => (ProblemCode::Unauthorized, m),
        other => {
            tracing::error!(error = %other, "internal error in lapangan handler");
            (ProblemCode::InternalError, "Terjadi kesalahan internal server.".into())
        }
    };
    ApiError::new(code, detail).into_response()
}

fn galat_lapangan(e: LapanganError) -> Box<Response> {
    Box::new(map_err(match e {
        LapanganError::Validasi(v) => KernelError::Validation(v.violation),
        LapanganError::TugasTidakDitemukan => KernelError::NotFound(e.to_string()),
        LapanganError::EntriTidakDitemukan | LapanganError::FotoTidakAda | LapanganError::BerkasFotoTidakAda => {
            KernelError::NotFound(e.to_string())
        }
        LapanganError::DiLuarCakupan(_) => KernelError::Forbidden(e.to_string()),
        LapanganError::TugasTerkunci(_) => KernelError::Conflict(e.to_string()),
        LapanganError::EntriTerkunci => KernelError::Conflict(e.to_string()),
        LapanganError::FotoTerlaluBesar | LapanganError::FotoFormat(_) | LapanganError::FotoRusak => {
            KernelError::Validation(e.to_string())
        }
        LapanganError::KodeEtikTidakAda => KernelError::NotFound("Kode etik belum tersedia".into()),
        LapanganError::KodeEtikVersiLama { .. } => {
            KernelError::NotFound("Versi kode etik tidak ditemukan atau tidak aktif".into())
        }
        LapanganError::Repo(e) => KernelError::Internal(e.to_string()),
    }))
}

/// A task as the web reads it.
pub fn tugas_json(t: &TugasTerbaca) -> Value {
    let (status, t) = (t.status, &t.tugas);
    json!({
        "id": t.id, "kode": t.kode, "judul": t.judul, "pasar_id": t.pasar_id, "pasar_nama": t.pasar_nama,
        "petugas_id": t.petugas_id,
        "komoditas": t.komoditas, "tenggat": t.tenggat.to_rfc3339(), "target": t.target, "terisi": t.jumlah_selesai,
        "tipe": t.tipe, "status": status.nama(),
    })
}

pub fn detail_tugas_json(t: &TugasTerbaca, rincian: &[RincianKomoditas]) -> Value {
    let mut isi = tugas_json(t);
    isi["rincian_komoditas"] = rincian
        .iter()
        .map(|r| json!({ "kode": r.kode, "nama": r.nama, "terisi": r.harga.is_some() }))
        .collect();
    isi
}

async fn list_my_tasks(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let hasil = async {
        let a = akses(deps, principal).await?;
        let query = TugasSayaQuery { cakupan: a.cakupan, status: None };
        let semua = a.uc.tugas_saya.jalankan(query).await.map_err(galat_lapangan)?;
        Ok::<_, Box<Response>>(ok(semua.iter().map(tugas_json).collect::<Value>()))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

async fn get_task_detail(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(rujukan): Path<String>,
) -> Response {
    let hasil = async {
        let a = akses(deps, principal).await?;
        let query = DetailTugasQuery { cakupan: a.cakupan, rujukan };
        let (tugas, rincian) = a.uc.detail_tugas.jalankan(query).await.map_err(galat_lapangan)?;
        Ok::<_, Box<Response>>(ok(detail_tugas_json(&tugas, &rincian)))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// Rows the caller works with: their own tasks, or the scope of their role when they manage tasks.
async fn cakupan(live: &G1LiveDeps, uid: Uuid, semua: bool) -> Result<CakupanPeran, Box<Response>> {
    if !semua {
        return Ok(CakupanPeran { pemilik_id: Some(uid), ..CakupanPeran::closed() });
    }
    let sec = live.secondary.as_ref().ok_or_else(|| Box::new(tidak_siap("lapangan")))?;
    sec.load_cakupan_from_db(uid).await.map_err(|e| Box::new(map_err(e)))
}

struct Akses {
    uc: LapanganUseCases,
    cakupan: Cakupan,
    uid: Uuid,
    principal: Principal,
}

async fn akses(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Result<Akses, Box<Response>> {
    let (principal, uid) = pemanggil(principal)?;
    let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("lapangan"))) };
    let uc = live.lapangan.clone().ok_or_else(|| Box::new(tidak_siap("lapangan")))?;
    let c = cakupan(&live, uid, principal.has_permission("tugas.kelola")).await?;
    let cakupan = Cakupan { semua: c.semua, kabupaten_kode: c.kabupaten_kode, pemilik_id: c.pemilik_id };
    Ok(Akses { uc, cakupan, uid, principal })
}

#[derive(Debug, Deserialize)]
struct BuatTugasReq {
    judul: String,
    pasar_id: String,
    petugas_ids: Vec<Uuid>,
    komoditas: Vec<String>,
    tipe: String,
    tenggat: DateTime<Utc>,
}

async fn buat_tugas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(req): LimitedJson<BuatTugasReq>,
) -> Response {
    let hasil = async {
        let a = akses(deps, principal).await?;
        let cmd = BuatTugasCommand {
            aktor_id: a.uid,
            pelaku: a.principal,
            cakupan: a.cakupan,
            rencana: RencanaTugas {
                judul: req.judul,
                pasar_id: req.pasar_id,
                komoditas: req.komoditas,
                tipe: req.tipe,
                tenggat: req.tenggat,
            },
            petugas_ids: req.petugas_ids,
        };
        let h = a.uc.buat_tugas.jalankan(cmd).await.map_err(galat_lapangan)?;
        let status = if h.dibuat.is_empty() { StatusCode::OK } else { StatusCode::CREATED };
        let dibuat = h.dibuat.iter().map(|(id, petugas)| json!({ "id": id, "petugas_id": petugas }));
        let data = json!({ "dibuat": dibuat.collect::<Value>(), "sudah_ada": h.sudah_ada });
        Ok::<_, Box<Response>>((status, Json(json!({ "code": "OK", "data": data }))).into_response())
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// An unknown field is refused: a misspelled one would otherwise look as if it was changed.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UbahTugasReq {
    judul: Option<String>,
    pasar_id: Option<String>,
    petugas_id: Option<Uuid>,
    komoditas: Option<Vec<String>>,
    tipe: Option<String>,
    tenggat: Option<DateTime<Utc>>,
}

async fn ubah_tugas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(tugas_id): Path<String>,
    LimitedJson(req): LimitedJson<UbahTugasReq>,
) -> Response {
    let hasil = async {
        let a = akses(deps, principal).await?;
        let ubahan = UbahanTugas {
            judul: req.judul,
            pasar_id: req.pasar_id,
            petugas_id: req.petugas_id,
            komoditas: req.komoditas,
            tipe: req.tipe,
            tenggat: req.tenggat,
        };
        let cakupan = a.cakupan.clone();
        let cmd = UbahTugasCommand { aktor_id: a.uid, pelaku: a.principal, cakupan: a.cakupan, tugas_id, ubahan };
        let id = a.uc.ubah_tugas.jalankan(cmd).await.map_err(galat_lapangan)?;
        let query = DetailTugasQuery { cakupan, rujukan: id.to_string() };
        let (tugas, rincian) = a.uc.detail_tugas.jalankan(query).await.map_err(galat_lapangan)?;
        Ok::<_, Box<Response>>(ok(detail_tugas_json(&tugas, &rincian)))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

async fn penerima_tugas(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let hasil = async {
        let a = akses(deps, principal).await?;
        let semua = a.uc.penerima_tugas.jalankan(&a.cakupan).await.map_err(galat_lapangan)?;
        let baris = |p: &Penerima| json!({ "id": p.id, "nama": p.nama, "kabupaten_kode": p.kabupaten_kode });
        Ok::<_, Box<Response>>(ok(semua.iter().map(baris).collect::<Value>()))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// `unduh_data_acuan` only reports how many tasks the caller can take offline; it changes nothing.
async fn bulk_tugas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(req): LimitedJson<BulkReq>,
) -> Response {
    let hasil = async {
        pemanggil(principal.clone())?;
        let ids = req.daftar_id(MAKS_BULK_TUGAS)?;
        let a = akses(deps, principal).await?;
        let berhasil = match req.action.as_str() {
            "tandai_selesai" => {
                let cmd = SelesaikanTugasCommand {
                    aktor_id: a.uid,
                    pelaku: a.principal,
                    cakupan: a.cakupan,
                    tugas_ids: ids.iter().map(i64::to_string).collect(),
                };
                a.uc.selesaikan_tugas.jalankan(cmd).await.map(|h| h.diperbarui.len())
            }
            "unduh_data_acuan" => {
                let tugas: Vec<TugasId> = ids.iter().filter_map(|id| TugasId::new(*id)).collect();
                a.uc.jangkauan_tugas.jalankan(&tugas, &a.cakupan).await
            }
            _ => return Err(Box::new(galat(ProblemCode::ValidationFailed, "action harus tandai_selesai atau unduh_data_acuan"))),
        };
        let berhasil = berhasil.map_err(galat_lapangan)?;
        Ok(ok(json!({ "berhasil": berhasil, "gagal": ids.len() - berhasil })))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// What is wrong with a photo, as the web has always been told.
fn galat_foto(e: LapanganError) -> Box<Response> {
    let kode = match e {
        LapanganError::FotoFormat(_) | LapanganError::FotoRusak => ProblemCode::UnsupportedMediaType,
        LapanganError::FotoTerlaluBesar => ProblemCode::PayloadTooLarge,
        e => return galat_lapangan(e),
    };
    Box::new(galat(kode, e.to_string()))
}

/// Raw bytes; a multipart form is refused as an unknown format.
async fn upload_foto(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(entri_id): Path<i64>,
    body: Bytes,
) -> Response {
    let hasil = async {
        let (pelaku, petugas_id) = pemanggil(principal)?;
        let uc = use_cases(deps)?;
        let isi: std::sync::Arc<[u8]> = body.as_ref().into();
        let ukuran = isi.len();
        let cmd = UnggahFotoCommand { entri_id, petugas_id, pelaku, isi, wajib_terbaca: false };
        let t = uc.unggah_foto.jalankan(cmd).await.map_err(galat_foto)?;
        let data = json!({
            "id": t.foto.id, "mime": t.foto.mime, "ukuran": ukuran, "checksum": t.foto.checksum,
            "storage": t.penyimpanan,
        });
        let status = if t.is_baru { StatusCode::CREATED } else { StatusCode::OK };
        Ok::<_, Box<Response>>((status, Json(json!({ "code": "OK", "data": data }))).into_response())
    };
    hasil.await.unwrap_or_else(|r| *r)
}

#[derive(Debug, Default, Deserialize)]
struct FotoQuery {
    ukuran: Option<String>,
}

fn ukuran_foto(q: &FotoQuery) -> Result<Ukuran, Box<Response>> {
    match q.ukuran.as_deref() {
        None | Some("" | "asli") => Ok(Ukuran::Asli),
        Some("thumb") => Ok(Ukuran::Thumb),
        Some(_) => Err(Box::new(galat(ProblemCode::ValidationFailed, "ukuran harus asli atau thumb"))),
    }
}

/// Tags of `If-None-Match` without quotes and the weak mark a proxy may have added.
fn tag_klien(headers: &HeaderMap) -> Vec<String> {
    let nilai = headers.get_all(header::IF_NONE_MATCH).iter().filter_map(|v| v.to_str().ok());
    nilai
        .flat_map(|v| v.split(','))
        .map(|t| t.trim().trim_start_matches("W/").trim_matches('"').to_owned())
        .collect()
}

/// Managers and validators see every photo, everybody else those from their own regency.
async fn download_foto(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(entri_id): Path<i64>,
    Query(q): Query<FotoQuery>,
    headers: HeaderMap,
) -> Response {
    let hasil = async {
        let (p, pemilik_id) = pemanggil(principal)?;
        let semua = p.has_any_permission(&["harga.validasi", "harga.publikasi", "tugas.kelola"]) || p.has_role("ADMIN_SISTEM");
        let kabupaten_kode = match deps.as_ref().and_then(|Extension(d)| d.ops_05_10.clone()) {
            Some(ops) if !semua => ops.kabupaten_pengguna(pemilik_id).await.map_err(|e| Box::new(map_err(e)))?,
            _ => None,
        };
        let uc = use_cases(deps)?;
        let query = UnduhFotoQuery {
            entri_id,
            peminta: Peminta::Akses(AksesFoto { pemilik_id, semua, kabupaten_kode }),
            ukuran: ukuran_foto(&q)?,
            sudah_punya: tag_klien(&headers),
        };
        let foto = uc.unduh_foto.jalankan(query).await.map_err(galat_foto)?;
        let mut resp = match foto.isi {
            Some(isi) => isi.into_response(),
            None => StatusCode::NOT_MODIFIED.into_response(),
        };
        let ct = HeaderValue::from_str(&foto.mime)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
        let h = resp.headers_mut();
        h.insert(header::CONTENT_TYPE, ct);
        h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
        h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("inline; filename=\"bukti-lapangan\""));
        // Kept by the browser but asked for every time: the next account on this computer may not be allowed to see it.
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
        if let Ok(tag) = HeaderValue::from_str(&format!("\"{}\"", foto.tag)) {
            h.insert(header::ETAG, tag);
        }
        Ok::<_, Box<Response>>(resp)
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// How far a price may lie from the median before the web asks for a second look.
const TOLERANSI_ACUAN: f64 = 0.25;

/// The reference data as the web reads it, without its version.
pub fn acuan_json(a: &Acuan) -> Value {
    let ratusan = |nilai: f64| bulatkan(nilai / 100.0) * 100;
    let komoditas = a.komoditas.iter();
    let komoditas = komoditas
        .map(|k| json!({ "kode": k.kode, "nama": k.nama, "satuan": k.satuan, "harga_acuan": k.harga_acuan }));
    let pasar = a.pasar.iter().map(|p| {
        json!({
            "id": p.kode, "nama": p.nama, "kabupaten_kode": p.kabupaten_kode, "lat": p.lat, "lng": p.lng,
            "radius_meter": p.radius_meter,
        })
    });
    let harga = a.kabupaten.iter().map(|s| {
        json!({
            "komoditas_kode": s.komoditas_kode, "kabupaten_kode": s.kabupaten_kode, "tipe": s.tipe,
            "median": bulatkan(s.median), "bawah": ratusan(s.median * (1.0 - TOLERANSI_ACUAN)),
            "atas": ratusan(s.median * (1.0 + TOLERANSI_ACUAN)), "sampel": s.jumlah,
        })
    });
    json!({
        "toleransi": TOLERANSI_ACUAN, "komoditas": komoditas.collect::<Value>(), "pasar": pasar.collect::<Value>(),
        "harga_acuan": harga.collect::<Value>(),
    })
}

/// Reference data with a version made from its content, so an unchanged copy is answered with `304`.
async fn get_acuan(deps: Option<Extension<G1LiveDeps>>, headers: HeaderMap) -> Response {
    let Some(uc) = deps.and_then(|Extension(d)| d.lapangan) else {
        return tidak_siap("lapangan");
    };
    let mut data = match uc.acuan.jalankan().await {
        Ok(acuan) => acuan_json(&acuan),
        Err(e) => return *galat_lapangan(e),
    };
    let versi = sha256_hex(data.to_string().as_bytes())[..16].to_string();
    let etag = format!("\"{versi}\"");
    let sama = headers.get(header::IF_NONE_MATCH).is_some_and(|v| v.as_bytes() == etag.as_bytes());
    data["versi"] = json!(versi);
    let mut resp = if sama { StatusCode::NOT_MODIFIED.into_response() } else { ok(data) };
    if let Ok(v) = HeaderValue::from_str(&etag) {
        resp.headers_mut().insert(header::ETAG, v);
    }
    resp
}

/// The code of ethics as the web reads it: `disetujui_pada` is left out until the caller agreed.
pub fn kode_etik_json(k: &KodeEtik) -> Value {
    let mut isi = json!({
        "versi": k.versi, "judul": k.judul, "isi": k.isi, "sudah_setuju": k.disetujui_pada.is_some(),
    });
    if let Some(pada) = k.disetujui_pada {
        isi["disetujui_pada"] = json!(pada.to_rfc3339());
    }
    isi
}

pub fn persetujuan_json(p: &Persetujuan) -> Value {
    json!({ "id": p.id.to_string(), "versi": p.versi, "disetujui_pada": p.disetujui_pada.to_rfc3339() })
}

async fn get_kode_etik(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let hasil = async {
        let (_, uid) = pemanggil(principal)?;
        let uc = use_cases(deps)?;
        let kode = uc.kode_etik_aktif.jalankan(uid).await.map_err(galat_lapangan)?;
        Ok::<_, Box<Response>>(ok(kode_etik_json(&kode)))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

#[derive(Debug, Deserialize)]
struct SetujuKodeEtikReq { versi: String }

async fn setuju_kode_etik(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<SetujuKodeEtikReq>,
) -> Response {
    let hasil = async {
        let (pelaku, pengguna_id) = pemanggil(principal)?;
        let uc = use_cases(deps)?;
        let versi = validate_code("versi kode etik", &body.versi, 1, 32).map_err(|e| Box::new(map_err(e)))?;
        let cmd = SetujuiKodeEtikCommand { pengguna_id, pelaku, versi };
        let p = uc.setujui_kode_etik.jalankan(cmd).await.map_err(galat_lapangan)?;
        Ok::<_, Box<Response>>(ok(persetujuan_json(&p)))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

fn use_cases(deps: Option<Extension<G1LiveDeps>>) -> Result<LapanganUseCases, Box<Response>> {
    deps.and_then(|Extension(d)| d.lapangan).ok_or_else(|| Box::new(tidak_siap("lapangan")))
}

/// Enumerators in the scope of the caller's role; without a managing permission only the caller themselves.
async fn get_kinerja(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let hasil = async {
        let (p, uid) = pemanggil(principal)?;
        let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("lapangan"))) };
        let ops = live.ops_05_10.clone().ok_or_else(|| Box::new(tidak_siap("lapangan")))?;
        let c = cakupan(&live, uid, p.has_any_permission(&["tugas.kelola", "dashboard.operasional"])).await?;
        Ok(ok(ops.lapangan_kinerja(&c).await.map_err(|e| Box::new(map_err(e)))?))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/lapangan/tugas/saya", get(list_my_tasks))
        .route("/v1/lapangan/tugas/bulk", post(bulk_tugas))
        .route("/v1/lapangan/tugas", post(buat_tugas))
        .route("/v1/lapangan/tugas/penerima", get(penerima_tugas))
        .route("/v1/lapangan/tugas/{id}", get(get_task_detail).patch(ubah_tugas))
        .route("/v1/lapangan/harga", post(kirim_lapangan))
        .route(
            "/v1/lapangan/harga/{id}/foto",
            post(upload_foto).get(download_foto),
        )
        .route("/v1/lapangan/acuan", get(get_acuan))
        .route("/v1/lapangan/kode-etik", get(get_kode_etik))
        .route("/v1/lapangan/kode-etik/setuju", post(setuju_kode_etik))
        .route("/v1/lapangan/kinerja", get(get_kinerja))
}

#[cfg(test)]
mod tests {
    use lapangan::domain::acuan::Sampel;

    use super::*;

    #[test]
    fn the_web_reads_regency_medians_with_a_range_in_hundreds() {
        let sampel = |median| Sampel {
            komoditas_kode: "K".into(),
            kabupaten_kode: "1171".into(),
            pasar_id: None,
            tipe: "KONSUMEN".into(),
            median,
            jumlah: 4,
        };
        let acuan = Acuan {
            dibuat_pada: chrono::DateTime::UNIX_EPOCH,
            pasar: vec![],
            komoditas: vec![],
            median: vec![],
            kabupaten: vec![sampel(62_550.5), sampel(200.0)],
        };
        let baris = |median, bawah, atas| {
            json!({ "komoditas_kode": "K", "kabupaten_kode": "1171", "tipe": "KONSUMEN", "median": median,
                    "bawah": bawah, "atas": atas, "sampel": 4 })
        };
        let harga = json!([baris(62_550, 46_900, 78_200), baris(200, 200, 200)]);
        let isi = json!({ "toleransi": 0.25, "komoditas": [], "pasar": [], "harga_acuan": harga });
        assert_eq!(acuan_json(&acuan), isi);
    }
}

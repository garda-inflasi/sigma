//! Field-survey PWA HTTP routes (all 10 `/v1/lapangan/*` endpoints live), reusing
//! `harga::kirim_lapangan`, magic-byte validation (`lapangan::sniff_image_magic_bytes`),
//! and path-traversal protection (`lapangan::validate_storage_key`).

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal, validate_code};
use lapangan::{new_safe_photo_key, sniff_image_magic_bytes, validate_storage_key};
use postgres_primary::CakupanPeran;
use security::sha256_hex;
use serde::Deserialize;
use serde_json::json;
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
    (Method::GET, "/v1/lapangan/tugas/{id}", IZIN_TUGAS, 64 * 1024, 10, "Detail tugas lapangan"),
    (Method::POST, "/v1/lapangan/tugas/bulk", IZIN_TUGAS, 256 * 1024, 15, "Tandai selesai atau unduh acuan beberapa tugas"),
    (Method::POST, "/v1/lapangan/harga", "harga.input", 64 * 1024, 10, "Kiriman harga sync PWA (reuse harga)"),
    (Method::POST, "/v1/lapangan/harga/{id}/foto", "harga.input", PHOTO_UPLOAD_LIMIT_BYTES, 30, "Upload foto bukti lapangan (maks 5 MB)"),
    (Method::GET, "/v1/lapangan/harga/{id}/foto", "harga.input|harga.lihat|harga.validasi", 64 * 1024, 15, "Download foto bukti (nosniff)"),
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

async fn list_my_tasks(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk lapangan belum di-wire").into_response();
    };
    match repo.list_my_tasks(&p.user_id).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_task_detail(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter lapangan belum di-wire").into_response();
    };
    let can_manage = p.has_permission("tugas.kelola");
    match ops.get_tugas_detail(id, uid, can_manage).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "tugas tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

/// Rows the caller works with: their own tasks, or the scope of their role when they manage tasks.
async fn cakupan(live: &G1LiveDeps, uid: Uuid, semua: bool) -> Result<CakupanPeran, Box<Response>> {
    if !semua {
        return Ok(CakupanPeran { pemilik_id: Some(uid), ..CakupanPeran::closed() });
    }
    let sec = live.secondary.as_ref().ok_or_else(|| Box::new(tidak_siap("lapangan")))?;
    sec.load_cakupan_from_db(uid).await.map_err(|e| Box::new(map_err(e)))
}

/// `unduh_data_acuan` only reports how many tasks the caller can take offline; it changes nothing.
async fn bulk_tugas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(req): LimitedJson<BulkReq>,
) -> Response {
    let hasil = async {
        let (p, uid) = pemanggil(principal)?;
        let ids = req.daftar_id(MAKS_BULK_TUGAS)?;
        let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("lapangan"))) };
        let ops = live.ops_05_10.clone().ok_or_else(|| Box::new(tidak_siap("lapangan")))?;
        let c = cakupan(&live, uid, p.has_permission("tugas.kelola")).await?;
        let berhasil = match req.action.as_str() {
            "tandai_selesai" => ops.lapangan_tandai_selesai(&ids, &c, uid, &p).await,
            "unduh_data_acuan" => ops.lapangan_tugas_terjangkau(&ids, &c).await,
            _ => return Err(Box::new(galat(ProblemCode::ValidationFailed, "action harus tandai_selesai atau unduh_data_acuan"))),
        };
        let berhasil = berhasil.map_err(|e| Box::new(map_err(e)))?;
        Ok(ok(json!({ "berhasil": berhasil, "gagal": ids.len() - berhasil })))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// Pluggable photo storage backend: uses S3/R2 when `live.s3` is configured, else local disk.
#[derive(Debug, Clone)]
pub enum PhotoStorage {
    Local(std::path::PathBuf),
    S3(std::sync::Arc<object_store_adapter::S3ArchiveReader>),
}

impl PhotoStorage {
    pub fn from_live(live: &G1LiveDeps) -> Self {
        match &live.s3 {
            Some(s3) => Self::S3(std::sync::Arc::clone(s3)),
            None => Self::Local(
                live.upload_dir
                    .clone()
                    .unwrap_or_else(|| std::path::PathBuf::from("./uploads/lapangan")),
            ),
        }
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            Self::Local(_) => "local",
            Self::S3(_) => "s3",
        }
    }

    pub async fn put(&self, key: &str, data: &[u8]) -> Result<(), KernelError> {
        validate_storage_key(key)?;
        match self {
            Self::Local(dir) => {
                tokio::fs::create_dir_all(dir)
                    .await
                    .map_err(|e| KernelError::Internal(format!("gagal buat direktori upload: {e}")))?;
                tokio::fs::write(dir.join(key), data)
                    .await
                    .map_err(|e| KernelError::Internal(format!("gagal simpan berkas foto: {e}")))?;
                Ok(())
            }
            Self::S3(s3) => s3.put_bytes(&format!("lapangan/foto/{key}"), data.to_vec()).await,
        }
    }

    pub async fn get(&self, key: &str) -> Result<Vec<u8>, KernelError> {
        validate_storage_key(key)?;
        match self {
            Self::Local(dir) => tokio::fs::read(dir.join(key))
                .await
                .map_err(|_| KernelError::NotFound("berkas foto tidak ditemukan di penyimpanan".into())),
            Self::S3(s3) => s3.get_bytes(&format!("lapangan/foto/{key}")).await,
        }
    }

    pub async fn delete(&self, key: &str) {
        if validate_storage_key(key).is_err() {
            return;
        }
        match self {
            Self::Local(dir) => {
                let _ = tokio::fs::remove_file(dir.join(key)).await;
            }
            Self::S3(s3) => {
                let _ = s3.delete_object(&format!("lapangan/foto/{key}")).await;
            }
        }
    }
}

async fn upload_foto(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(entri_id): Path<i64>,
    body: Bytes,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter lapangan belum di-wire").into_response();
    };
    let Some(ref ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter lapangan belum di-wire").into_response();
    };
    let fmt = match sniff_image_magic_bytes(&body) {
        Ok(f) => f,
        Err(e) => {
            return ApiError::new(ProblemCode::UnsupportedMediaType, e.to_string()).into_response();
        }
    };
    let key = new_safe_photo_key(fmt);
    let storage = PhotoStorage::from_live(&live);
    if let Err(e) = storage.put(&key, &body).await {
        return map_err(e);
    }
    let checksum = sha256_hex(&body);
    match ops
        .save_lampiran_foto(entri_id, &key, fmt.mime(), body.len() as i32, &checksum, uid, Some(&p))
        .await
    {
        Ok(id) => (
            StatusCode::CREATED,
            Json(json!({
                "code": "OK",
                "data": {
                    "id": id,
                    "mime": fmt.mime(),
                    "ukuran": body.len(),
                    "checksum": checksum,
                    "storage": storage.backend_name()
                }
            })),
        )
            .into_response(),
        Err(e) => {
            storage.delete(&key).await;
            map_err(e)
        }
    }
}

async fn download_foto(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(entri_id): Path<i64>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter lapangan belum di-wire").into_response();
    };
    let Some(ref ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter lapangan belum di-wire").into_response();
    };
    let can_view_all = p.has_permission("harga.validasi")
        || p.has_permission("harga.publikasi")
        || p.has_permission("tugas.kelola")
        || p.has_role("ADMIN_SISTEM");
    let (key, mime) = match ops.get_latest_lampiran_foto(entri_id, uid, can_view_all).await {
        Ok(Some(v)) => v,
        Ok(None) => return ApiError::new(ProblemCode::NotFound, "foto bukti tidak ditemukan").into_response(),
        Err(e) => return map_err(e),
    };
    let storage = PhotoStorage::from_live(&live);
    let data = match storage.get(&key).await {
        Ok(b) => b,
        Err(e) => return map_err(e),
    };
    let mut resp = Response::new(axum::body::Body::from(data));
    *resp.status_mut() = StatusCode::OK;
    let ct = HeaderValue::from_str(&mime)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    resp.headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    resp.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline; filename=\"bukti-lapangan\""),
    );
    resp
}

/// Reference data with a version made from its content, so an unchanged copy is answered with `304`.
async fn get_acuan(deps: Option<Extension<G1LiveDeps>>, headers: HeaderMap) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return tidak_siap("lapangan");
    };
    let mut data = match ops.lapangan_acuan().await {
        Ok(data) => data,
        Err(e) => return map_err(e),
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

async fn get_kode_etik(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let uid = match pemanggil(principal) {
        Ok((_, uid)) => uid,
        Err(r) => return *r,
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return tidak_siap("lapangan");
    };
    match ops.lapangan_kode_etik(uid).await {
        Ok(Some(data)) => ok(data),
        Ok(None) => galat(ProblemCode::NotFound, "Kode etik belum tersedia"),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct SetujuKodeEtikReq { versi: String }

async fn setuju_kode_etik(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<SetujuKodeEtikReq>,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return tidak_siap("lapangan");
    };
    let versi = match validate_code("versi kode etik", &body.versi, 1, 32) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    match ops.lapangan_setujui_kode_etik(uid, &versi, &p).await {
        Ok(data) => ok(data),
        Err(e) => map_err(e),
    }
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
        .route("/v1/lapangan/tugas/{id}", get(get_task_detail))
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

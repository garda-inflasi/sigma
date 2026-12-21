//! Intervention (kanban) & tiered approval HTTP routes (10 `/v1/intervensi*` endpoints live,
//! with optimistic locking `ETag`/`If-Match` & in-transaction SoD `DITOLAK` audit logging).

use std::time::Duration;

use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    KernelError, MAX_BULK_ITEMS, Principal, normalize_multiline, normalize_single_line,
    validate_code, validate_komoditas_kode, validate_wilayah_kode,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const INTERVENSI_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/intervensi", "intervensi.lihat", 64 * 1024, 10, "Daftar kartu kanban intervensi"),
    (Method::GET, "/v1/intervensi/tahap", "intervensi.lihat", 64 * 1024, 10, "Definisi 16 tahap (intervensi-tahap.json)"),
    (Method::GET, "/v1/intervensi/alur", "intervensi.lihat", 64 * 1024, 10, "Daftar alur transisi tahap"),
    (Method::GET, "/v1/intervensi/persetujuan", "intervensi.lihat", 64 * 1024, 10, "Antrean persetujuan"),
    (Method::GET, "/v1/intervensi/{id}/riwayat", "intervensi.lihat", 64 * 1024, 10, "Riwayat kartu & keputusan"),
    (Method::POST, "/v1/intervensi", "intervensi.kelola", 64 * 1024, 10, "Buat kartu intervensi baru"),
    (Method::POST, "/v1/intervensi/{id}/persetujuan", "intervensi.kelola", 64 * 1024, 10, "Ajukan persetujuan berjenjang"),
    (Method::POST, "/v1/intervensi/persetujuan/{pid}/keputusan", "intervensi.setujui", 64 * 1024, 10, "Keputusan setuju/tolak (SoD)"),
    (Method::POST, "/v1/intervensi/bulk", "intervensi.kelola", 256 * 1024, 15, "Aksi massal kartu intervensi"),
    (Method::PATCH, "/v1/intervensi/{id}/tahap", "intervensi.kelola", 64 * 1024, 10, "Pindah tahap (optimistic lock + izin tahap tujuan)"),
];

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

fn map_err(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

async fn list_intervensi(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk intervensi belum di-wire").into_response();
    };
    match repo.list_intervensi(100).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_tahap(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    match ops.list_intervensi_tahap().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_alur(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    match ops.list_intervensi_alur().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_persetujuan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    match ops.list_intervensi_persetujuan().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_riwayat(deps: Option<Extension<G1LiveDeps>>, Path(id_or_kode): Path<String>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    let uuid = match ops.resolve_intervensi_id(&id_or_kode).await {
        Ok(Some(u)) => u,
        Ok(None) => return ApiError::new(ProblemCode::NotFound, "kartu intervensi tidak ditemukan").into_response(),
        Err(e) => return map_err(e),
    };
    match ops.list_intervensi_riwayat(uuid).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct MoveTahapReq {
    tahap: String,
    versi: Option<i32>,
    alasan: Option<String>,
}

async fn move_tahap(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<MoveTahapReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    let tahap = match validate_code("tahap", &body.tahap, 2, 48) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let alasan = match body.alasan.as_deref() {
        Some(a) if !a.trim().is_empty() => match normalize_multiline("alasan", a, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let if_match = headers
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim_matches('"').parse::<i32>().ok());
    match ops
        .move_intervensi_tahap_tx(id, &tahap, if_match.or(body.versi), uid, alasan.as_deref(), Some(&p))
        .await
    {
        Ok(new_v) => {
            let mut resp = Json(json!({ "code": "OK", "data": { "id": id, "tahap": body.tahap, "versi": new_v } })).into_response();
            let etag = HeaderValue::from_str(&format!("\"{new_v}\""))
                .unwrap_or_else(|_| HeaderValue::from_static("\"0\""));
            resp.headers_mut().insert(header::ETAG, etag);
            resp
        }
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct KeputusanReq {
    setuju: Option<bool>,
    keputusan: Option<String>,
    catatan: Option<String>,
}

async fn keputusan_persetujuan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(pid_str): Path<String>,
    LimitedJson(body): LimitedJson<KeputusanReq>,
) -> Response {
    let Ok(pid) = pid_str.parse::<i64>() else {
        return ApiError::new(ProblemCode::NotFound, "pengajuan persetujuan tidak ditemukan").into_response();
    };
    let setuju = match (body.setuju, body.keputusan.as_deref()) {
        (Some(b), _) => b,
        (None, Some(k)) if k.eq_ignore_ascii_case("SETUJU") => true,
        (None, Some(k)) if k.eq_ignore_ascii_case("TOLAK") => false,
        _ => return ApiError::new(ProblemCode::ValidationFailed, "field setuju atau keputusan (SETUJU|TOLAK) wajib diisi").into_response(),
    };
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    match ops
        .decide_intervensi_persetujuan_tx(pid, setuju, uid, body.catatan.as_deref(), Some(&p))
        .await
    {
        Ok(()) => Json(json!({ "code": "OK", "message": "Keputusan persetujuan tercatat" })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct CreateIntervensiReq {
    siklus: String,
    tahap: Option<String>,
    judul: String,
    komoditas_kode: String,
    kabupaten_kode: String,
    prioritas: Option<String>,
    ews_alert_id: Option<i64>,
    deskripsi: Option<String>,
}

fn default_first_stage(siklus: &str) -> &'static str {
    match siklus.trim().to_ascii_uppercase().as_str() {
        "NORMAL" => "n-pantau",
        "SURPLUS" => "s-deteksi",
        _ => "t-ews",
    }
}

async fn create_intervensi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<CreateIntervensiReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    let judul = match normalize_single_line("judul intervensi", &body.judul, 1, 200) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let komoditas_kode = match validate_komoditas_kode(&body.komoditas_kode) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let kabupaten_kode = match validate_wilayah_kode(&body.kabupaten_kode) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let deskripsi = match body.deskripsi.as_deref() {
        Some(d) if !d.trim().is_empty() => match normalize_multiline("deskripsi", d, 1, 2000, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let siklus_upper = body.siklus.trim().to_ascii_uppercase();
    let tahap = match body.tahap.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(t) => match validate_code("tahap", t, 2, 48) {
            Ok(v) => v,
            Err(e) => return map_err(e),
        },
        None => default_first_stage(&siklus_upper).to_string(),
    };
    let prioritas = match validate_code("prioritas", body.prioritas.as_deref().unwrap_or("SEDANG"), 2, 24) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    match sec
        .create_intervensi_tx(
            &siklus_upper,
            &tahap,
            &judul,
            &komoditas_kode,
            &kabupaten_kode,
            &prioritas,
            body.ews_alert_id,
            deskripsi.as_deref(),
            uid,
            Some(&p),
        )
        .await
    {
        Ok(id) => (
            StatusCode::CREATED,
            Json(json!({ "code": "201", "data": { "id": id, "tahap": tahap } })),
        )
            .into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct SubmitPersetujuanReq {
    jenis: String,
    tahap_tujuan: Option<String>,
    catatan: Option<String>,
}

async fn submit_persetujuan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<SubmitPersetujuanReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    match sec
        .submit_intervensi_persetujuan_tx(
            id,
            &body.jenis,
            body.tahap_tujuan.as_deref(),
            body.catatan.as_deref(),
            uid,
            Some(&p),
        )
        .await
    {
        Ok(pid) => (
            StatusCode::CREATED,
            Json(json!({ "code": "OK", "data": { "id": pid } })),
        )
            .into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct BulkIntervensiReq {
    ids: Vec<Uuid>,
    prioritas: Option<String>,
    tahap: Option<String>,
}

async fn bulk_intervensi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkIntervensiReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter intervensi belum di-wire").into_response();
    };
    if body.ids.is_empty() || body.ids.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah ids bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    if let Some(ref pri) = body.prioritas
        && let Err(e) = validate_code("prioritas", pri, 2, 24)
    {
        return map_err(e);
    }
    if let Some(ref t) = body.tahap
        && let Err(e) = validate_code("tahap", t, 2, 48)
    {
        return map_err(e);
    }
    match sec
        .bulk_intervensi_tx(&body.ids, body.prioritas.as_deref(), body.tahap.as_deref(), uid, Some(&p))
        .await
    {
        Ok(affected) => Json(json!({ "code": "OK", "data": { "affected": affected } })).into_response(),
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/intervensi", get(list_intervensi).post(create_intervensi))
        .route("/v1/intervensi/tahap", get(list_tahap))
        .route("/v1/intervensi/alur", get(list_alur))
        .route("/v1/intervensi/persetujuan", get(list_persetujuan))
        .route("/v1/intervensi/persetujuan/{pid}/keputusan", post(keputusan_persetujuan))
        .route("/v1/intervensi/bulk", post(bulk_intervensi))
        .route("/v1/intervensi/{id}/riwayat", get(list_riwayat))
        .route("/v1/intervensi/{id}/persetujuan", post(submit_persetujuan))
        .route("/v1/intervensi/{id}/tahap", patch(move_tahap))
}

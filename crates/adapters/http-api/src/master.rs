//! Public/domain master-data HTTP routes (21 `/v1/master/*` endpoints; GET endpoints wired live to PG).

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use http::Method;
use http_core::{ApiError, AuthMode, LimitedJson, ProblemCode, RateScope, RoutePolicy, RouteTable};
use kernel::{
    KernelError, MAX_BULK_ITEMS, Principal, normalize_multiline, reject_markup_or_script,
    reject_unsafe_chars, validate_code,
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const MASTER_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/master/komoditas", "master.lihat", 64 * 1024, 10, "Daftar komoditas"),
    (Method::GET, "/v1/master/komoditas/{kode}", "master.lihat", 64 * 1024, 10, "Detail komoditas"),
    (Method::GET, "/v1/master/komoditas/{kode}/versi", "master.lihat", 64 * 1024, 10, "Riwayat versi komoditas"),
    (Method::DELETE, "/v1/master/komoditas/{kode}", "master.setujui", 64 * 1024, 10, "Hapus komoditas aman (409 bila dirujuk)"),
    (Method::POST, "/v1/master/komoditas/bulk", "", 256 * 1024, 15, "Usulan bulk komoditas"),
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
        policy.required_permission = if perm.is_empty() {
            None
        } else {
            Some((*perm).to_string())
        };
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct MasterQuery {
    search: Option<String>,
    provinsi_kode: Option<String>,
    kabupaten_kode: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

impl MasterQuery {
    fn limit_offset(&self) -> (i64, i64, i64) {
        let limit = self.limit.unwrap_or(50).clamp(1, 500);
        let page = self.page.unwrap_or(1).max(1);
        (page, limit, (page - 1) * limit)
    }
}

fn require_pg(deps: Option<Extension<G1LiveDeps>>) -> Result<std::sync::Arc<postgres_primary::PgG1Repo>, Response> {
    match deps.and_then(|Extension(d)| d.pg) {
        Some(pg) => Ok(pg),
        None => Err(ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk master data belum di-wire",
        )
        .into_response()),
    }
}

async fn list_komoditas(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    let (page, limit, offset) = q.limit_offset();
    match pg.list_komoditas(q.search.as_deref(), limit, offset).await {
        Ok((data, total)) => Json(json!({ "code": "OK", "data": data, "meta": { "total": total, "page": page, "limit": limit } })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn get_komoditas(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    match pg.get_komoditas(&kode).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("komoditas '{kode}' tidak ditemukan")).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_wilayah(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    let (page, limit, offset) = q.limit_offset();
    match pg.list_wilayah(q.provinsi_kode.as_deref(), limit, offset).await {
        Ok((data, total)) => Json(json!({ "code": "OK", "data": data, "meta": { "total": total, "page": page, "limit": limit } })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_pasar(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    let (page, limit, offset) = q.limit_offset();
    match pg.list_pasar(q.kabupaten_kode.as_deref(), limit, offset).await {
        Ok((data, total)) => Json(json!({ "code": "OK", "data": data, "meta": { "total": total, "page": page, "limit": limit } })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_kecamatan(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    let (page, limit, offset) = q.limit_offset();
    match pg.list_kecamatan(q.kabupaten_kode.as_deref(), limit, offset).await {
        Ok((data, total)) => Json(json!({ "code": "OK", "data": data, "meta": { "total": total, "page": page, "limit": limit } })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_satuan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    match pg.list_satuan().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_pedagang(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    let (_, limit, _) = q.limit_offset();
    match pg.list_pedagang(limit).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_lokasi_spasial(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<MasterQuery>) -> Response {
    let pg = match require_pg(deps) { Ok(p) => p, Err(r) => return r };
    let (_, limit, _) = q.limit_offset();
    match pg.list_lokasi_spasial(limit).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn get_komoditas_versi(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.master_ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match ops.get_komoditas_versi(&kode).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn delete_komoditas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(kode): Path<String>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.master_ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    let actor_id = principal.and_then(|Extension(p)| Uuid::parse_str(&p.user_id).ok());
    match ops.delete_komoditas_safe(&kode, actor_id).await {
        Ok(true) => Json(json!({ "code": "OK", "message": "Komoditas dihapus" })).into_response(),
        Ok(false) => ApiError::new(ProblemCode::NotFound, format!("komoditas '{kode}' tidak ditemukan")).into_response(),
        Err(KernelError::Conflict(msg)) => ApiError::new(ProblemCode::Conflict, msg).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn list_perubahan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.master_ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match ops.list_perubahan_master(100).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn decide_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
    approve: bool,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(reviewer_id) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::Unauthorized, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.master_ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match ops.decide_perubahan_master_tx(id, reviewer_id, approve, None).await {
        Ok(()) => Json(json!({ "code": "OK", "message": if approve { "Usulan disetujui" } else { "Usulan ditolak" } })).into_response(),
        Err(KernelError::Forbidden(m)) => ApiError::new(ProblemCode::Forbidden, m).into_response(),
        Err(KernelError::Conflict(m)) => ApiError::new(ProblemCode::Conflict, m).into_response(),
        Err(KernelError::NotFound(m)) => ApiError::new(ProblemCode::NotFound, m).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn setujui_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    id: Path<i64>,
) -> Response {
    decide_perubahan(deps, principal, id, true).await
}

async fn tolak_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    id: Path<i64>,
) -> Response {
    decide_perubahan(deps, principal, id, false).await
}

async fn get_wilayah_detail(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match sec.get_wilayah_detail(&kode).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("wilayah '{kode}' tidak ditemukan")).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn get_pasar_detail(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match sec.get_pasar_detail(&kode).await {
        Ok(Some((data, versi))) => {
            let mut resp = Json(json!({ "code": "OK", "data": data })).into_response();
            match http::HeaderValue::from_str(&format!("\"{versi}\"")) {
                Ok(etag) => {
                    resp.headers_mut().insert(http::header::ETAG, etag);
                }
                Err(err) => {
                    tracing::warn!(error = %err, versi = %versi, "header ETag pasar tidak valid");
                }
            }
            resp
        }
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("pasar '{kode}' tidak ditemukan")).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn delete_pasar(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(kode): Path<String>,
) -> Response {
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match sec.delete_pasar_safe(&kode, p_ref).await {
        Ok(true) => Json(json!({ "code": "OK", "message": "Pasar dihapus" })).into_response(),
        Ok(false) => ApiError::new(ProblemCode::NotFound, format!("pasar '{kode}' tidak ditemukan")).into_response(),
        Err(KernelError::Conflict(m)) => ApiError::new(ProblemCode::Conflict, m).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn get_kecamatan_detail(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match sec.get_kecamatan_detail(&kode).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("kecamatan '{kode}' tidak ditemukan")).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn get_perubahan_detail(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match sec.get_perubahan_detail(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("usulan '{id}' tidak ditemukan")).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

#[derive(Debug, Deserialize)]
struct CreatePerubahanReq {
    entitas: String,
    entitas_id: String,
    jenis: Option<String>,
    perubahan: Value,
    alasan: Option<String>,
}

async fn create_perubahan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<CreatePerubahanReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    let entitas = match validate_code("entitas", &body.entitas, 2, 48) {
        Ok(v) => v,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    let entitas_id = match validate_code("entitas_id", &body.entitas_id, 1, 64) {
        Ok(v) => v,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    let alasan = match body.alasan.as_deref() {
        Some(a) if !a.trim().is_empty() => match normalize_multiline("alasan", a, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
        },
        _ => None,
    };
    fn check_perubahan_val(v: &Value, depth: usize) -> Result<(), KernelError> {
        if depth > 8 {
            return Err(KernelError::Validation("kedalaman perubahan terlalu besar".into()));
        }
        match v {
            Value::String(s) => {
                reject_unsafe_chars("perubahan", s, true)?;
                reject_markup_or_script("perubahan", s)
            }
            Value::Array(arr) => arr.iter().try_for_each(|i| check_perubahan_val(i, depth + 1)),
            Value::Object(map) => map.iter().try_for_each(|(k, val)| {
                validate_code("kunci perubahan", k, 1, 64)?;
                check_perubahan_val(val, depth + 1)
            }),
            _ => Ok(()),
        }
    }
    if let Err(e) = check_perubahan_val(&body.perubahan, 0) {
        return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
    }
    let jenis = match validate_code("jenis", body.jenis.as_deref().unwrap_or("UBAH"), 2, 24) {
        Ok(v) => v,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    match sec
        .create_perubahan_master_tx(&entitas, &entitas_id, &jenis, &body.perubahan, alasan.as_deref(), uid, Some(&p))
        .await
    {
        Ok(id) => (
            http::StatusCode::CREATED,
            Json(json!({ "code": "OK", "data": { "id": id } })),
        )
            .into_response(),
        Err(KernelError::Conflict(m)) => ApiError::new(ProblemCode::Conflict, m).into_response(),
        Err(KernelError::Validation(m)) => ApiError::new(ProblemCode::ValidationFailed, m).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

async fn cancel_perubahan(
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
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    match sec.cancel_perubahan_master_tx(id, uid, Some(&p)).await {
        Ok(()) => Json(json!({ "code": "OK", "message": "Usulan dibatalkan" })).into_response(),
        Err(KernelError::Forbidden(m)) => ApiError::new(ProblemCode::Forbidden, m).into_response(),
        Err(KernelError::Conflict(m)) => ApiError::new(ProblemCode::Conflict, m).into_response(),
        Err(KernelError::NotFound(m)) => ApiError::new(ProblemCode::NotFound, m).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
}

#[derive(Debug, Deserialize)]
struct BulkKomoditasReq {
    action: Option<String>,
    #[serde(alias = "kodes")]
    kode: Vec<String>,
    alasan: Option<String>,
}

async fn bulk_komoditas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkKomoditasReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master belum di-wire").into_response();
    };
    if body.kode.is_empty() || body.kode.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah kode bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    for k in &body.kode {
        if let Err(e) = validate_code("kode komoditas", k, 1, 64) {
            return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
        }
    }
    let alasan = match body.alasan.as_deref() {
        Some(a) if !a.trim().is_empty() => match normalize_multiline("alasan", a, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
        },
        _ => None,
    };
    if let Some(action) = body.action.as_deref() {
        let required_perm = match action {
            "setujui" => "master.setujui",
            "ajukan_perubahan" | "arsipkan" => "master.ajukan",
            _ => {
                return ApiError::new(ProblemCode::ValidationFailed, "Aksi tidak valid").into_response();
            }
        };
        if !p.has_permission(required_perm) {
            return ApiError::new(
                ProblemCode::Forbidden,
                "Akses ditolak: peran Anda tidak boleh menjalankan aksi ini",
            )
            .into_response();
        }
        return match sec
            .bulk_komoditas_action_tx(&body.kode, action, uid, Some(&p))
            .await
        {
            Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
            Err(KernelError::Validation(m)) => {
                ApiError::new(ProblemCode::ValidationFailed, m).into_response()
            }
            Err(e) => http_core::internal_error("master", e),
        };
    }
    if !p.has_permission("master.ajukan") {
        return ApiError::new(ProblemCode::Forbidden, "memerlukan izin master.ajukan").into_response();
    }
    match sec.bulk_komoditas_proposal_tx(&body.kode, alasan.as_deref(), uid, Some(&p)).await {
        Ok(created) => Json(json!({ "code": "OK", "data": { "created": created } })).into_response(),
        Err(e) => http_core::internal_error("master", e),
    }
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

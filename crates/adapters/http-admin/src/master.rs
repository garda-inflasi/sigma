//! Master-data emergency direct CRUD admin routes (`/admin/v1/master/langsung/*`)
//! restricted strictly to role `ADMIN_SISTEM` (fail-closed `RouteSpec`) with `ETag`/`If-Match`
//! optimistic locking and transactional `audit_log` (dual-actor impersonation metadata).

use axum::extract::{Extension, Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use axum::{Json, Router};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode};
use kernel::{
    KernelError, Principal, reject_markup_or_script, reject_unsafe_chars, validate_code,
    validate_enum,
};
use serde_json::{Value, json};

const ALLOWED_MASTER_ENTITIES: &[&str] = &[
    "komoditas",
    "wilayah",
    "kabupaten",
    "pasar",
    "kecamatan",
    "satuan",
    "pedagang",
];

fn validate_master_json(v: &Value, depth: usize) -> Result<(), KernelError> {
    if depth > 8 {
        return Err(KernelError::Validation("kedalaman objek master terlalu besar".into()));
    }
    match v {
        Value::String(s) => {
            reject_unsafe_chars("field master", s, true)?;
            reject_markup_or_script("field master", s)?;
            if s.chars().count() > 1000 {
                return Err(KernelError::Validation("nilai teks master maksimal 1000 karakter".into()));
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                validate_master_json(item, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, val) in map {
                validate_code("nama kolom master", k, 1, 64)?;
                validate_master_json(val, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

use crate::access::{AdminAccessConfig, check_client_key};
use crate::live::AdminLiveDeps;
use crate::registry::{RouteSpec, SpecMethod};

pub mod specs {
    use super::*;

    pub const MASTER_DIRECT_CREATE: RouteSpec = RouteSpec::role(
        SpecMethod::Post,
        "/admin/v1/master/langsung/{entitas}",
        "ADMIN_SISTEM",
        "Tambah langsung master data (darurat superadmin)",
    );
    pub const MASTER_DIRECT_UPDATE: RouteSpec = RouteSpec::role(
        SpecMethod::Put,
        "/admin/v1/master/langsung/{entitas}/{kode}",
        "ADMIN_SISTEM",
        "Perbarui langsung master data (darurat superadmin, ETag/If-Match)",
    );
    pub const MASTER_DIRECT_DELETE: RouteSpec = RouteSpec::role(
        SpecMethod::Delete,
        "/admin/v1/master/langsung/{entitas}/{kode}",
        "ADMIN_SISTEM",
        "Hapus langsung master data (darurat superadmin)",
    );
}

pub fn route_specs() -> Vec<RouteSpec> {
    vec![
        specs::MASTER_DIRECT_CREATE,
        specs::MASTER_DIRECT_UPDATE,
        specs::MASTER_DIRECT_DELETE,
    ]
}

fn map_err(e: KernelError) -> Response {
    let (code, detail) = match e {
        KernelError::Validation(m) => (ProblemCode::ValidationFailed, m),
        KernelError::NotFound(m) => (ProblemCode::NotFound, m),
        KernelError::Conflict(m) => (ProblemCode::Conflict, m),
        KernelError::Forbidden(m) => (ProblemCode::Forbidden, m),
        other => {
            tracing::error!(error = %other, "internal error in admin master handler");
            (ProblemCode::InternalError, "Terjadi kesalahan internal server.".into())
        }
    };
    ApiError::new(code, detail).into_response()
}

async fn direct_create(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(entitas): Path<String>,
    LimitedJson(body): LimitedJson<Value>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    if let Err(e) = validate_enum("entitas master", &entitas, ALLOWED_MASTER_ENTITIES) {
        return map_err(e);
    }
    if let Err(e) = validate_master_json(&body, 0) {
        return map_err(e);
    }
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master langsung belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match sec.direct_master_create_tx(&entitas, &body, p_ref).await {
        Ok((kode, versi)) => {
            let mut resp = (
                StatusCode::CREATED,
                Json(json!({ "code": "OK", "data": { "entitas": entitas, "kode": kode, "versi": versi } })),
            )
                .into_response();
            if let Ok(etag) = HeaderValue::from_str(&format!("\"{versi}\"")) {
                resp.headers_mut().insert(header::ETAG, etag);
            }
            resp
        }
        Err(e) => map_err(e),
    }
}

async fn direct_update(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path((entitas, kode)): Path<(String, String)>,
    LimitedJson(body): LimitedJson<Value>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    if let Err(e) = validate_enum("entitas master", &entitas, ALLOWED_MASTER_ENTITIES)
        .and_then(|_| validate_code("kode master", &kode, 1, 64))
        .and_then(|_| validate_master_json(&body, 0))
    {
        return map_err(e);
    }
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master langsung belum di-wire").into_response();
    };
    let expected_versi = headers
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim_matches('"').parse::<i32>().ok());
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match sec.direct_master_update_tx(&entitas, &kode, &body, expected_versi, p_ref).await {
        Ok(new_v) => {
            let mut resp = Json(json!({ "code": "OK", "data": { "entitas": entitas, "kode": kode, "versi": new_v } })).into_response();
            if let Ok(etag) = HeaderValue::from_str(&format!("\"{new_v}\"")) {
                resp.headers_mut().insert(header::ETAG, etag);
            }
            resp
        }
        Err(e) => map_err(e),
    }
}

async fn direct_delete(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path((entitas, kode)): Path<(String, String)>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    if let Err(e) = validate_enum("entitas master", &entitas, ALLOWED_MASTER_ENTITIES)
        .and_then(|_| validate_code("kode master", &kode, 1, 64))
    {
        return map_err(e);
    }
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter master langsung belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match sec.direct_master_delete_tx(&entitas, &kode, p_ref).await {
        Ok(true) => Json(json!({
            "code": "OK",
            "message": "Data master dihapus",
            "data": { "entitas": entitas, "kode": kode, "deleted": true }
        }))
        .into_response(),
        Ok(false) => ApiError::new(ProblemCode::NotFound, "data master tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

pub fn routes(cfg: AdminAccessConfig) -> Router {
    Router::new()
        .route("/admin/v1/master/langsung/{entitas}", post(direct_create))
        .route("/v1/master/langsung/{entitas}", post(direct_create))
        .route(
            "/admin/v1/master/langsung/{entitas}/{kode}",
            put(direct_update).delete(direct_delete),
        )
        .route(
            "/v1/master/langsung/{entitas}/{kode}",
            put(direct_update).delete(direct_delete),
        )
        .with_state(cfg)
}

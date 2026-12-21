//! Master-data emergency direct CRUD admin routes (`/admin/v1/master/langsung/*`)
//! restricted strictly to role `ADMIN_SISTEM` (fail-closed `RouteSpec`) with `ETag`/`If-Match`
//! optimistic locking and transactional `audit_log` (dual-actor impersonation metadata).

use std::sync::Arc;

use ::master::langsung::EntitasLangsung;
use ::master::usulan::GalatMaster;
use axum::extract::{Extension, Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{post, put};
use axum::{Json, Router};
use http::{HeaderMap, HeaderValue, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode, map_kernel_error};
use kernel::Principal;
use postgres_primary::PgSecondaryOps;
use serde_json::{Value, json};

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

fn map_err(e: GalatMaster) -> Response {
    match e {
        GalatMaster::Ditolak(p) => {
            let (status, kode, pesan) = p.rincian();
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            (status, Json(json!({ "code": kode, "message": pesan, "detail": pesan }))).into_response()
        }
        GalatMaster::Lain(e) => map_kernel_error(e),
    }
}

fn adapter(deps: Option<Extension<AdminLiveDeps>>) -> Result<Arc<PgSecondaryOps>, Box<Response>> {
    deps.and_then(|Extension(d)| d.secondary).ok_or_else(|| {
        let pesan = "adapter master langsung belum di-wire";
        Box::new(ApiError::new(ProblemCode::ServiceUnavailable, pesan).into_response())
    })
}

fn jawab(status: StatusCode, entitas: &str, kode: &str, versi: i32) -> Response {
    let data = json!({ "entitas": entitas, "kode": kode, "versi": versi });
    let mut resp = (status, Json(json!({ "code": "OK", "data": data }))).into_response();
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{versi}\"")) {
        resp.headers_mut().insert(header::ETAG, etag);
    }
    resp
}

async fn direct_create(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(entitas): Path<String>,
    LimitedJson(body): LimitedJson<Value>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) {
        return e.into_response();
    }
    let e = match EntitasLangsung::cari(&entitas).and_then(|e| e.validasi(&body, true).map(|_| e)) {
        Ok(v) => v,
        Err(e) => return map_kernel_error(e),
    };
    let sec = match adapter(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match sec.direct_master_create_tx(e, &body, principal.as_ref().map(|Extension(p)| p)).await {
        Ok((kode, versi)) => jawab(StatusCode::CREATED, e.nama, &kode, versi),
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
    if let Err(e) = check_client_key(&cfg, &headers) {
        return e.into_response();
    }
    let sec = match adapter(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let e = match EntitasLangsung::cari(&entitas) {
        Ok(v) => v,
        Err(e) => return map_kernel_error(e),
    };
    let versi = headers
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim_matches('"').parse::<i32>().ok());
    match sec.direct_master_update_tx(e, &kode, &body, versi, principal.as_ref().map(|Extension(p)| p)).await {
        Ok(versi) => jawab(StatusCode::OK, e.nama, &kode, versi),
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
    if let Err(e) = check_client_key(&cfg, &headers) {
        return e.into_response();
    }
    let sec = match adapter(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let e = match EntitasLangsung::cari(&entitas) {
        Ok(v) => v,
        Err(e) => return map_kernel_error(e),
    };
    match sec.direct_master_delete_tx(e, &kode, principal.as_ref().map(|Extension(p)| p)).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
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

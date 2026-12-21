//! Economic cycle HTTP routes (all 3 `/v1/siklus/*` endpoints live against PG).

use axum::extract::{Extension, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::Method;
use http_core::{ApiError, ProblemCode, RoutePolicy, RouteTable};
use kernel::Principal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const SIKLUS_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/siklus/aktif", "dashboard.operasional", 64 * 1024, 10, "Status siklus ekonomi aktif"),
    (Method::GET, "/v1/siklus/aturan", "ews.lihat", 64 * 1024, 10, "Daftar aturan siklus ekonomi"),
    (Method::POST, "/v1/siklus/evaluasi", "ews.atur_ambang", 64 * 1024, 10, "Evaluasi manual penentuan siklus"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in SIKLUS_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = std::time::Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct SiklusQuery {
    wilayah: Option<String>,
}

async fn get_aktif(
    deps: Option<Extension<G1LiveDeps>>,
    Query(q): Query<SiklusQuery>,
) -> Response {
    let Some(pg) = deps.and_then(|Extension(d)| d.pg) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk siklus belum di-wire").into_response();
    };
    let wilayah = q.wilayah.as_deref().filter(|s| !s.is_empty()).unwrap_or("11");
    match pg.get_siklus_aktif(wilayah).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "message": "Siklus aktif berhasil diambil", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("tidak ada siklus aktif untuk wilayah '{wilayah}'")).into_response(),
        Err(e) => http_core::internal_error("siklus", e),
    }
}

async fn list_aturan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(pg) = deps.and_then(|Extension(d)| d.pg) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk siklus belum di-wire").into_response();
    };
    match pg.list_siklus_aturan().await {
        Ok(data) => Json(json!({ "code": "OK", "message": "Daftar aturan siklus berhasil diambil", "data": data })).into_response(),
        Err(e) => http_core::internal_error("siklus", e),
    }
}

async fn evaluasi_siklus(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<SiklusQuery>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter siklus belum di-wire").into_response();
    };
    let wilayah = q.wilayah.as_deref().filter(|s| !s.is_empty()).unwrap_or("11");
    match ops.evaluate_and_save_siklus_tx(wilayah, uid).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("siklus", e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/siklus/aktif", get(get_aktif))
        .route("/v1/siklus/aturan", get(list_aturan))
        .route("/v1/siklus/evaluasi", post(evaluasi_siklus))
}

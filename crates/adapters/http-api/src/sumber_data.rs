//! Data source & ingestion HTTP routes (all 7 `/v1/sumber-data*` endpoints live against PG).

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, MAX_BULK_ITEMS, Principal, validate_enum};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const SUMBER_DATA_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/sumber-data", "sumber.lihat", 64 * 1024, 10, "Daftar katalog sumber data"),
    (Method::GET, "/v1/sumber-data/pipeline", "sumber.lihat", 64 * 1024, 10, "Status pipeline medallion"),
    (Method::GET, "/v1/sumber-data/{id}", "sumber.lihat", 64 * 1024, 10, "Detail konfigurasi sumber (tanpa secret)"),
    (Method::GET, "/v1/sumber-data/{id}/eksekusi", "sumber.lihat", 64 * 1024, 10, "Riwayat eksekusi sumber"),
    (Method::GET, "/v1/sumber-data/{id}/sampel", "sumber.lihat", 64 * 1024, 10, "Sampel data mentah (bronze)"),
    (Method::POST, "/v1/sumber-data/bulk", "sumber.kelola", 256 * 1024, 15, "Aksi massal sumber data"),
    (Method::POST, "/v1/sumber-data/{id}/jalankan", "sumber.kelola", 64 * 1024, 15, "Picu run ingestion asinkron (202)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in SUMBER_DATA_ROUTE_SPECS {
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
            tracing::error!(error = %other, "internal error in sumber-data handler");
            (ProblemCode::InternalError, "Terjadi kesalahan internal server.".into())
        }
    };
    ApiError::new(code, detail).into_response()
}

async fn list_sumber(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk sumber-data belum di-wire").into_response();
    };
    match repo.list_sumber_data().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn pipeline_status(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter sumber-data belum di-wire").into_response();
    };
    match ops.sumber_pipeline_status().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_sumber_detail(
    deps: Option<Extension<G1LiveDeps>>,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter sumber-data belum di-wire").into_response();
    };
    match ops.get_sumber_detail(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "sumber data tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct LimitQuery { limit: Option<i64> }

async fn list_eksekusi(
    deps: Option<Extension<G1LiveDeps>>,
    Path(id): Path<Uuid>,
    Query(q): Query<LimitQuery>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter sumber-data belum di-wire").into_response();
    };
    match ops.list_sumber_eksekusi(id, q.limit.unwrap_or(50).clamp(1, 200)).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_sampel(
    deps: Option<Extension<G1LiveDeps>>,
    Path(id): Path<Uuid>,
    Query(q): Query<LimitQuery>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter sumber-data belum di-wire").into_response();
    };
    match ops.list_sumber_sampel(id, q.limit.unwrap_or(10).clamp(1, 100)).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct BulkSumberReq {
    ids: Vec<Uuid>,
    status: String,
}

async fn bulk_sumber(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkSumberReq>,
) -> Response {
    if body.ids.is_empty() || body.ids.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah ids bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    if let Err(e) = validate_enum(
        "status sumber data",
        &body.status,
        &["AKTIF", "NONAKTIF", "DIJEDA", "aktif", "nonaktif", "dijeda"],
    ) {
        return map_err(e);
    }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter sumber-data belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    let (actor_id, actor_role) = p_ref
        .map(|p| (Uuid::parse_str(&p.user_id).ok(), p.role.clone()))
        .unwrap_or((None, "ADMIN_SISTEM".into()));
    match ops.bulk_update_sumber_status(&body.ids, &body.status, actor_id, &actor_role, p_ref).await {
        Ok(updated) => Json(json!({ "code": "OK", "data": { "updated": updated } })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn jalankan_sumber(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter sumber-data belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    let actor_id = p_ref.and_then(|p| Uuid::parse_str(&p.user_id).ok());
    match ops.trigger_sumber_run(id, actor_id, p_ref).await {
        Ok(run_id) => (
            StatusCode::ACCEPTED,
            Json(json!({
                "code": "ACCEPTED",
                "message": "Eksekusi sumber data dijadwalkan",
                "data": { "eksekusi_id": run_id, "sumber_id": id, "status": "BERJALAN" }
            })),
        )
            .into_response(),
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/sumber-data", get(list_sumber))
        .route("/v1/sumber-data/pipeline", get(pipeline_status))
        .route("/v1/sumber-data/bulk", post(bulk_sumber))
        .route("/v1/sumber-data/{id}", get(get_sumber_detail))
        .route("/v1/sumber-data/{id}/eksekusi", get(list_eksekusi))
        .route("/v1/sumber-data/{id}/sampel", get(list_sampel))
        .route("/v1/sumber-data/{id}/jalankan", post(jalankan_sumber))
}

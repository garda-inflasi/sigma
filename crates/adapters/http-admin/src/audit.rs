//! Audit Trail Admin routes: 4 `/admin/v1/audit*` `RouteSpec` declarations + `/v1/audit*`
//! BFF transition aliases, wired live to PostgreSQL & `garda-audit-v1` chain verification.

use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use backoffice::rbac::AUDIT_READ_PERMISSION;
use http::HeaderMap;
use http_core::{ApiError, ProblemCode};
use kernel::reject_unsafe_chars;
use postgres_primary::verify_audit_chain_live;
use serde::Deserialize;
use serde_json::json;

use crate::access::{AdminAccessConfig, check_client_key};
use crate::live::AdminLiveDeps;
use crate::registry::{RouteSpec, SpecMethod};

pub mod specs {
    use super::*;

    pub const AUDIT_LIST: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/audit",
        AUDIT_READ_PERMISSION,
        "Daftar audit log (filter & paginasi)",
    );
    pub const AUDIT_EXPORT: RouteSpec = RouteSpec {
        timeout_secs: 15,
        ..RouteSpec::perm(
            SpecMethod::Get,
            "/admin/v1/audit/export",
            AUDIT_READ_PERMISSION,
            "Ekspor audit log CSV/JSON (PII tersamar)",
        )
    };
    pub const AUDIT_INTEGRITY: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/audit/integritas",
        AUDIT_READ_PERMISSION,
        "Status verifikasi rantai hash SHA-256 garda-audit-v1",
    );
    pub const AUDIT_GET: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/audit/{id}",
        AUDIT_READ_PERMISSION,
        "Detail entri audit log",
    );
}

pub fn route_specs() -> Vec<RouteSpec> {
    vec![
        specs::AUDIT_LIST,
        specs::AUDIT_EXPORT,
        specs::AUDIT_INTEGRITY,
        specs::AUDIT_GET,
    ]
}

#[derive(Debug, Default, Deserialize)]
struct AuditQuery {
    entitas: Option<String>,
    entitas_id: Option<String>,
    aksi: Option<String>,
    hasil: Option<String>,
    #[serde(alias = "aktor_email")]
    aktor: Option<String>,
    #[serde(alias = "search")]
    q: Option<String>,
    cursor: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

async fn list_audit(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    for (field, val) in [
        ("entitas", q.entitas.as_deref()),
        ("entitas_id", q.entitas_id.as_deref()),
        ("aksi", q.aksi.as_deref()),
        ("hasil", q.hasil.as_deref()),
        ("aktor", q.aktor.as_deref()),
        ("q", q.q.as_deref()),
        ("cursor", q.cursor.as_deref()),
    ] {
        if let Some(s) = val
            && (s.len() > 200 || reject_unsafe_chars(field, s, false).is_err())
        {
            return ApiError::new(
                ProblemCode::ValidationFailed,
                format!("parameter filter {field} mengandung karakter tidak valid atau terlalu panjang"),
            )
            .into_response();
        }
    }
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk audit belum di-wire").into_response();
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let page = q.page.unwrap_or(1).max(1);
    let cursor = q.cursor.as_deref().and_then(|s| s.trim().parse::<i64>().ok());
    let offset = if cursor.is_some() { 0 } else { (page - 1) * limit };
    match repo
        .list_audit_query(postgres_primary::AuditListQuery {
            entitas: q.entitas.as_deref(),
            entitas_id: q.entitas_id.as_deref(),
            aksi: q.aksi.as_deref(),
            hasil: q.hasil.as_deref(),
            aktor: q.aktor.as_deref(),
            q: q.q.as_deref(),
            cursor,
            limit,
            offset,
        })
        .await
    {
        Ok((items, total)) => {
            let next_cursor = if offset + (items.len() as i64) < total {
                items.last().and_then(|r| r.get("id").and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_string))))
            } else {
                None
            };
            let mut page_obj = json!({ "items": items });
            if let Some(cur) = next_cursor {
                page_obj["next_cursor"] = json!(cur);
            }
            Json(json!({ "code": "OK", "data": page_obj, "meta": { "total": total, "page": page, "limit": limit } })).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "internal error in list_audit");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

async fn get_audit(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk audit belum di-wire").into_response();
    };
    match repo.get_audit(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, format!("audit log '{id}' tidak ditemukan")).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "internal error in get_audit");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

async fn check_integrity(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk audit belum di-wire").into_response();
    };
    match verify_audit_chain_live(repo.pool(), 50_000).await {
        Ok(report) => Json(json!({ "code": "OK", "data": report })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "internal error in check_integrity");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

async fn export_audit(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter audit export belum di-wire").into_response();
    };
    match ops.export_audit_csv(5_000).await {
        Ok(csv) => {
            let mut resp = Response::new(axum::body::Body::from(csv));
            *resp.status_mut() = http::StatusCode::OK;
            resp.headers_mut().insert(
                http::header::CONTENT_TYPE,
                http::HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            resp.headers_mut().insert(
                http::header::CONTENT_DISPOSITION,
                http::HeaderValue::from_static("attachment; filename=\"audit_log.csv\""),
            );
            resp.headers_mut().insert(
                http::header::X_CONTENT_TYPE_OPTIONS,
                http::HeaderValue::from_static("nosniff"),
            );
            resp
        }
        Err(e) => {
            tracing::error!(error = %e, "internal error in export_audit");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

pub fn routes(cfg: AdminAccessConfig) -> Router {
    Router::new()
        .route("/admin/v1/audit", get(list_audit))
        .route("/v1/audit", get(list_audit))
        .route("/admin/v1/audit/export", get(export_audit))
        .route("/v1/audit/export", get(export_audit))
        .route("/admin/v1/audit/integritas", get(check_integrity))
        .route("/v1/audit/integritas", get(check_integrity))
        .route("/admin/v1/audit/{id}", get(get_audit))
        .route("/v1/audit/{id}", get(get_audit))
        .with_state(cfg)
}

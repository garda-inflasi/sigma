//! Fail-closed Admin/Backoffice HTTP adapter (`RouteSpec` + `x-permission` + `X-Client-Key`).
//! STRICT ISOLATION: MUST NEVER depend on `http-api`.
#![allow(deprecated)]

pub mod access;
pub mod audit;
pub mod iam;
pub mod impersonation;
pub mod live;
pub mod master;
pub mod openapi;
pub mod registry;

use axum::Router;
use http_core::RouteTable;

pub use access::{AdminAccessConfig, StaffContext, check_client_key};
pub use live::AdminLiveDeps;
pub use openapi::build_admin_openapi;
pub use registry::{Access, ALLOWED_ADMIN_ROLES, RouteSpec, UNGUARDED_ALLOWLIST, validate_route_specs};

/// All fail-closed backoffice route specifications (22 IAM + 4 Audit + 3 Master + 4 Impersonation = 33 specs).
pub fn all_route_specs() -> Vec<RouteSpec> {
    let mut specs = Vec::with_capacity(33);
    specs.extend(iam::route_specs());
    specs.extend(audit::route_specs());
    specs.extend(master::route_specs());
    specs.extend(impersonation::route_specs());
    specs
}

/// Register all admin route policies into the pre-routing `RouteTable`.
pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    let specs = all_route_specs();
    validate_route_specs(&specs)?;
    for spec in specs {
        let (perm, role) = match spec.access {
            Access::Permission(code) => (Some(code.to_string()), None),
            Access::Role(r) => (None, Some(r.to_string())),
            Access::PermissionAndRole(code, r) => (Some(code.to_string()), Some(r.to_string())),
            Access::Login | Access::Authenticated => (None, None),
        };
        let policy = http_core::RoutePolicy::admin(
            spec.path,
            perm.clone(),
            role.clone(),
            spec.body_limit_bytes,
            std::time::Duration::from_secs(spec.timeout_secs),
        );
        table.insert(spec.method.to_http(), policy)?;

        // Register matching `/v1/*` and `/v1/admin/*` BFF transition aliases with identical fail-closed policy!
        if let Some(rest) = spec.path.strip_prefix("/admin/v1/") {
            let alias = if matches!(
                rest,
                "users"
                    | "users/bulk"
                    | "users/undang"
                    | "users/impor"
                    | "users/ekspor"
                    | "users/{id}"
                    | "users/{id}/undang-ulang"
                    | "users/{id}/reset-password"
                    | "users/{id}/buka-kunci"
                    | "users/{id}/revoke-sessions"
                    | "users/{id}/roles"
                    | "users/{id}/reset-mfa"
                    | "users/{id}/riwayat-peran"
                    | "users/{id}/permissions"
                    | "users/{id}/permissions/{izin}"
                    | "roles"
                    | "roles/{id}/permissions"
                    | "permissions"
                    | "audit"
                    | "audit/export"
                    | "audit/integritas"
                    | "audit/{id}"
                    | "master/langsung/{entitas}"
                    | "master/langsung/{entitas}/{kode}"
            ) {
                Some(format!("/v1/{rest}"))
            } else if matches!(
                rest,
                "impersonation/policy"
                    | "impersonation/riwayat"
                    | "impersonation/riwayat/{id}/akhiri"
            ) {
                Some(format!("/v1/admin/{rest}"))
            } else {
                None
            };
            if let Some(alias) = alias {
                let alias_policy = http_core::RoutePolicy::admin(
                    alias,
                    perm,
                    role,
                    spec.body_limit_bytes,
                    std::time::Duration::from_secs(spec.timeout_secs),
                );
                table.insert(spec.method.to_http(), alias_policy)?;
            }
        }
    }
    Ok(())
}

/// Normalize symbolic envelope `"code": "OK"|"CREATED"|"ACCEPTED"` to HTTP status strings
/// (`"200"|"201"|"202"`) matching Go `apps/api` and Next.js BFF (`apps/web/src/lib/bff/api-client.ts`).
async fn normalize_envelope_code(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let resp = next.run(req).await;
    let is_json = resp
        .headers()
        .get(http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("application/json"));
    if !is_json || !resp.status().is_success() {
        return resp;
    }
    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 16 * 1024 * 1024).await else {
        use axum::response::IntoResponse;
        return http_core::ApiError::new(
            http_core::ProblemCode::InternalError,
            "Ukuran respons admin melebihi batas buffer server",
        )
        .into_response();
    };
    let Ok(mut json_val) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return axum::response::Response::from_parts(parts, axum::body::Body::from(bytes));
    };
    if let Some(obj) = json_val.as_object_mut()
        && let Some(code_val) = obj.get_mut("code")
        && let Some(code_str) = code_val.as_str()
        && matches!(code_str, "OK" | "CREATED" | "ACCEPTED")
    {
        *code_val = serde_json::Value::String(parts.status.as_u16().to_string());
    }
    let out = serde_json::to_vec(&json_val).unwrap_or_else(|_| bytes.to_vec());
    parts.headers.remove(http::header::CONTENT_LENGTH);
    axum::response::Response::from_parts(parts, axum::body::Body::from(out))
}

/// Build the admin router mounted under `/admin/v1` (and optional v1 transition aliases).
pub fn build_admin_router(access: AdminAccessConfig) -> Result<Router, String> {
    let specs = all_route_specs();
    validate_route_specs(&specs)?;
    let router = Router::new()
        .merge(iam::routes(access.clone()))
        .merge(audit::routes(access.clone()))
        .merge(master::routes(access.clone()))
        .merge(impersonation::routes(access))
        .layer(axum::middleware::from_fn(normalize_envelope_code));
    Ok(router)
}

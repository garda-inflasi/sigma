//! Admin impersonation policy & forced-end routes (`/admin/v1/impersonation/*`)
//! requiring BOTH `Permission("impersonasi.kelola")` AND `Role("ADMIN_SISTEM")`, all live!

use axum::extract::{Extension, Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::HeaderMap;
use http_core::{ApiError, LimitedJson, ProblemCode};
use kernel::{Principal, validate_bounded_int};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::access::{AdminAccessConfig, check_client_key};
use crate::live::AdminLiveDeps;
use crate::registry::{RouteSpec, SpecMethod};

pub mod specs {
    use super::*;

    pub const IMP_POLICY_GET: RouteSpec = RouteSpec::perm_and_role(
        SpecMethod::Get,
        "/admin/v1/impersonation/policy",
        "impersonasi.kelola",
        "ADMIN_SISTEM",
        "Baca kebijakan impersonasi",
    );
    pub const IMP_POLICY_PUT: RouteSpec = RouteSpec::perm_and_role(
        SpecMethod::Put,
        "/admin/v1/impersonation/policy",
        "impersonasi.kelola",
        "ADMIN_SISTEM",
        "Simpan kebijakan impersonasi (+ audit transaksional)",
    );
    pub const IMP_HISTORY_LIST: RouteSpec = RouteSpec::perm_and_role(
        SpecMethod::Get,
        "/admin/v1/impersonation/riwayat",
        "impersonasi.kelola",
        "ADMIN_SISTEM",
        "Riwayat seluruh sesi impersonasi",
    );
    pub const IMP_FORCE_END: RouteSpec = RouteSpec::perm_and_role(
        SpecMethod::Post,
        "/admin/v1/impersonation/riwayat/{id}/akhiri",
        "impersonasi.kelola",
        "ADMIN_SISTEM",
        "Akhiri paksa sesi impersonasi aktif",
    );
}

pub fn route_specs() -> Vec<RouteSpec> {
    vec![
        specs::IMP_POLICY_GET,
        specs::IMP_POLICY_PUT,
        specs::IMP_HISTORY_LIST,
        specs::IMP_FORCE_END,
    ]
}

async fn get_policy(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi admin belum di-wire").into_response();
    };
    match ops.get_impersonation_policy().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("impersonation", e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PutPolicyReq {
    aktif: bool,
    wajib_alasan: bool,
    durasi_maks_menit: i32,
}

async fn put_policy(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<PutPolicyReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    if let Err(e) = validate_bounded_int("durasi_maks_menit", i64::from(body.durasi_maks_menit), 1, 240) {
        return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
    }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi admin belum di-wire").into_response();
    };
    let actor_id = principal
        .and_then(|Extension(p)| Uuid::parse_str(&p.user_id).ok())
        .unwrap_or_else(Uuid::nil);
    match ops
        .upsert_impersonation_policy_tx(body.aktif, body.wajib_alasan, body.durasi_maks_menit, actor_id)
        .await
    {
        Ok(()) => Json(json!({
            "code": "OK",
            "message": "Kebijakan impersonasi diperbarui",
            "data": { "updated": true }
        }))
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "internal error in put_policy");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

async fn list_history(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi admin belum di-wire").into_response();
    };
    match ops.list_impersonation_history(100).await {
        Ok(items) => Json(json!({
            "code": "OK",
            "data": {
                "items": items,
                "next_cursor": ""
            }
        }))
        .into_response(),
        Err(e) => http_core::internal_error("impersonation", e),
    }
}

async fn force_end(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi admin belum di-wire").into_response();
    };
    let Some(ops) = live.ops_17_21 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi admin belum di-wire").into_response();
    };
    let actor_id = principal
        .and_then(|Extension(p)| Uuid::parse_str(&p.user_id).ok())
        .unwrap_or_else(Uuid::nil);
    match ops.end_impersonation_tx(id, actor_id, "diakhiri_paksa_admin").await {
        Ok(true) => {
            if let Some(ref redis) = live.redis {
                redis.set_impersonation_status(&id.to_string(), false, 300).await;
            }
            Json(json!({
                "code": "OK",
                "message": "Sesi impersonasi diakhiri paksa",
                "data": { "berakhir": true, "id": id }
            }))
            .into_response()
        }
        Ok(false) => ApiError::new(ProblemCode::NotFound, "sesi impersonasi aktif tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("impersonation", e),
    }
}

pub fn routes(cfg: AdminAccessConfig) -> Router {
    Router::new()
        .route(
            "/admin/v1/impersonation/policy",
            get(get_policy).put(put_policy),
        )
        .route("/admin/v1/impersonation/riwayat", get(list_history))
        .route(
            "/admin/v1/impersonation/riwayat/{id}/akhiri",
            post(force_end),
        )
        // Transition aliases matching Go BFF paths (`/v1/admin/impersonation/*`).
        .route(
            "/v1/admin/impersonation/policy",
            get(get_policy).put(put_policy),
        )
        .route("/v1/admin/impersonation/riwayat", get(list_history))
        .route(
            "/v1/admin/impersonation/riwayat/{id}/akhiri",
            post(force_end),
        )
        .with_state(cfg)
}

//! User-facing impersonation session routes (3 `/v1/auth/impersonation/*` endpoints live).

use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use http::{Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    ImpersonatedBy, ImpersonationClaim, KernelError, Principal, TokenClaims,
    normalize_multiline, validate_bounded_int,
};
use security::jwt::{DEFAULT_API_AUDIENCE, DEFAULT_ISSUER};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const IMPERSONATION_ROUTE_SPECS: &[(Method, &str, Option<&str>, &str)] = &[
    // Go parity: any authenticated caller may query targets; returns `boleh: false, peran: []` when disallowed.
    (Method::GET, "/v1/auth/impersonation/targets", None, "Daftar akun sasaran yang boleh di-impersonasi"),
    (Method::POST, "/v1/auth/impersonation/start", Some("impersonasi.kelola"), "Mulai impersonasi ber-klaim imp"),
    (Method::POST, "/v1/auth/impersonation/stop", None, "Akhiri impersonasi & pulihkan sesi pelaku asli"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, _) in IMPERSONATION_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.required_permission = perm.map(ToOwned::to_owned);
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

fn map_err(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

async fn list_targets(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi belum di-wire").into_response();
    };
    let can_manage = p.has_permission("impersonasi.kelola");
    let is_imp = p.impersonation.is_some();
    match ops
        .list_impersonation_targets_envelope(uid, can_manage, is_imp)
        .await
    {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct StartImpReq {
    sasaran_id: Uuid,
    alasan: String,
    durasi_menit: Option<i64>,
}

async fn start_imp(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<StartImpReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    if p.impersonation.is_some() {
        return ApiError::new(ProblemCode::Forbidden, "dilarang melakukan impersonasi berantai").into_response();
    }
    let alasan = match normalize_multiline("alasan impersonasi", &body.alasan, 1, 500, false) {
        Ok(v) => v,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    let durasi = body.durasi_menit.unwrap_or(30);
    if let Err(e) = validate_bounded_int("durasi_menit", durasi, 1, 240) {
        return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
    }
    let Ok(actor_id) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi belum di-wire").into_response();
    };
    let (Some(ops), Some(domain), Some(jwt)) = (live.ops_17_21, live.domain, live.jwt) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi/JWT belum di-wire").into_response();
    };
    let (sid, exp) = match ops
        .start_impersonation_tx(actor_id, body.sasaran_id, &alasan, durasi)
        .await
    {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let target = match domain.get_me(&body.sasaran_id.to_string()).await {
        Ok(Some(v)) => v,
        _ => return ApiError::new(ProblemCode::NotFound, "akun sasaran tidak ditemukan").into_response(),
    };
    let actor_me = domain.get_me(&actor_id.to_string()).await.ok().flatten();
    if let Some(ref redis) = live.redis {
        redis.set_impersonation_status(&sid.to_string(), true, 30).await;
    }
    let target_role = target["role"].as_str().unwrap_or_default().to_string();
    let target_perms = domain
        .effective_permissions(body.sasaran_id, &target_role)
        .await
        .unwrap_or_default();
    let now_ts = Utc::now().timestamp();
    let claims = TokenClaims {
        user_id: body.sasaran_id.to_string(),
        role: target_role,
        permissions: target_perms,
        wajib_ganti_password: false,
        wajib_setup_mfa: false,
        sid: Some(sid.to_string()),
        metode_login: Some("impersonation".into()),
        name: target["nama"].as_str().map(ToOwned::to_owned),
        email: target["email"].as_str().map(ToOwned::to_owned),
        org: None,
        kab: None,
        imp: Some(ImpersonationClaim {
            id: sid.to_string(),
            by: ImpersonatedBy {
                user_id: p.user_id,
                name: actor_me
                    .as_ref()
                    .and_then(|v| v["nama"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                email: actor_me
                    .as_ref()
                    .and_then(|v| v["email"].as_str())
                    .unwrap_or_default()
                    .to_string(),
                role: p.role,
            },
            started_at: now_ts,
        }),
        iss: DEFAULT_ISSUER.into(),
        aud: vec![DEFAULT_API_AUDIENCE.into()],
        exp: exp.timestamp(),
        iat: Some(now_ts),
        jti: Some(Uuid::new_v4().to_string()),
    };
    match jwt.sign(&claims) {
        Ok(token) => (
            StatusCode::CREATED,
            Json(json!({ "code": "OK", "data": { "access_token": token, "session_id": sid, "expires_at": exp } })),
        )
            .into_response(),
        Err(e) => http_core::internal_error("impersonation", e),
    }
}

async fn stop_imp(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(imp) = p.impersonation else {
        return ApiError::new(ProblemCode::ValidationFailed, "tidak sedang dalam sesi impersonasi").into_response();
    };
    let (Ok(sid), Ok(actor_id)) = (Uuid::parse_str(&imp.id), Uuid::parse_str(&imp.by.user_id)) else {
        return ApiError::new(ProblemCode::ValidationFailed, "ID sesi impersonasi tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi belum di-wire").into_response();
    };
    let Some(ops) = live.ops_17_21 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi belum di-wire").into_response();
    };
    match ops.end_impersonation_tx(sid, actor_id, "diakhiri_pelaku").await {
        Ok(_) => {
            if let Some(ref redis) = live.redis {
                redis.set_impersonation_status(&imp.id, false, 300).await;
            }
            Json(json!({ "code": "OK", "message": "Sesi impersonasi diakhiri" })).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/auth/impersonation/targets", get(list_targets))
        .route("/v1/auth/impersonation/start", post(start_imp))
        .route("/v1/auth/impersonation/stop", post(stop_imp))
}

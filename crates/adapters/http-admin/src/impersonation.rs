//! Admin impersonation policy & forced-end routes (`/admin/v1/impersonation/*`)
//! requiring BOTH `Permission("impersonasi.kelola")` AND `Role("ADMIN_SISTEM")`, all live!

use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use geoip::device_label;
use http::{HeaderMap, header};
use http_core::{ApiError, ClientIp, LimitedJson, ProblemCode, coded_error};
use kernel::{Principal, decode_cursor, encode_cursor};
use postgres_primary::impersonasi_ops::{GalatImpersonasi, KebijakanBaru};
use postgres_primary::sesi_ops::Asal;
use security::jwt::DEFAULT_ACCESS_TTL_SECS;
use serde::Deserialize;
use serde_json::{Value, json};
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

type Deps = Option<Extension<AdminLiveDeps>>;

fn unwired() -> Response {
    ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi admin belum di-wire").into_response()
}

fn actor(principal: Option<Extension<Principal>>) -> Option<Uuid> {
    principal.and_then(|Extension(p)| Uuid::parse_str(&p.user_id).ok())
}

fn origin(ip: Option<Extension<ClientIp>>, headers: &HeaderMap) -> Asal {
    Asal::new(
        ip.as_ref().map(|Extension(c)| c.0.as_str()),
        headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()),
    )
}

/// Tokens of ended impersonations are refused at once instead of after the cache expires.
async fn forget(live: &AdminLiveDeps, id: Uuid, family: Uuid) {
    if let Some(redis) = &live.redis {
        redis.set_impersonation_status(&id.to_string(), false, 300).await;
        redis.mark_session_revoked(&family.to_string(), DEFAULT_ACCESS_TTL_SECS as u64).await;
    }
}

async fn get_policy(State(cfg): State<AdminAccessConfig>, deps: Deps, headers: HeaderMap) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(auth) = deps.and_then(|Extension(d)| d.auth_ops) else { return unwired() };
    match auth.impersonation_policy().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("impersonation", e),
    }
}

async fn put_policy(
    State(cfg): State<AdminAccessConfig>,
    deps: Deps,
    principal: Option<Extension<Principal>>,
    ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<KebijakanBaru>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(actor_id) = actor(principal) else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else { return unwired() };
    let Some(auth) = &live.auth_ops else { return unwired() };
    match auth.save_impersonation_policy(actor_id, &body, &origin(ip, &headers)).await {
        Ok((data, ended)) => {
            for rec in ended {
                forget(&live, rec.id, rec.family_id).await;
            }
            Json(json!({ "code": "OK", "data": data })).into_response()
        }
        Err(GalatImpersonasi::VersiBerubah(current)) => coded_error(
            ProblemCode::Conflict,
            "VERSI_KEBIJAKAN_BERUBAH",
            "Kebijakan sudah diubah admin lain. Muat ulang lalu ulangi perubahan Anda.",
            Some(current),
        ),
        Err(GalatImpersonasi::KebijakanTidakValid(why)) => coded_error(
            ProblemCode::ValidationFailed,
            "KEBIJAKAN_TIDAK_VALID",
            &format!("Kebijakan tidak valid: {why}"),
            None,
        ),
        Err(e) => http_core::internal_error("impersonation", format!("{e:?}")),
    }
}

#[derive(Debug, Deserialize)]
struct HistoryQuery {
    status: Option<String>,
    limit: Option<i64>,
    cursor: Option<String>,
}

async fn list_history(
    State(cfg): State<AdminAccessConfig>,
    deps: Deps,
    headers: HeaderMap,
    Query(q): Query<HistoryQuery>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(auth) = deps.and_then(|Extension(d)| d.auth_ops) else { return unwired() };
    let only_running = match q.status.as_deref() {
        None | Some("" | "semua") => Some(false),
        Some("aktif") => Some(true),
        Some(_) => None,
    };
    let (Some(only_running), Ok(after)) = (only_running, decode_cursor::<Uuid>(q.cursor.as_deref())) else {
        return ApiError::new(ProblemCode::ValidationFailed, "Status atau cursor tidak valid").into_response();
    };
    let limit = q.limit.filter(|n| *n > 0).unwrap_or(20).min(100);
    let mut rows = match auth.impersonation_history(only_running, after, limit + 1).await {
        Ok(rows) => rows,
        Err(e) => return http_core::internal_error("impersonation", e),
    };
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next = rows.last().filter(|_| more).map(|r| encode_cursor(r.mulai, &r.id.to_string()));
    let items: Vec<Value> = rows
        .into_iter()
        .map(|mut r| {
            r.isi["perangkat"] = device_label(r.user_agent.as_deref().unwrap_or_default()).into();
            r.isi
        })
        .collect();
    Json(json!({ "code": "OK", "data": { "items": items, "next_cursor": next.unwrap_or_default() } })).into_response()
}

async fn force_end(
    State(cfg): State<AdminAccessConfig>,
    deps: Deps,
    principal: Option<Extension<Principal>>,
    ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(actor_id) = actor(principal) else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else { return unwired() };
    let Some(auth) = &live.auth_ops else { return unwired() };
    match auth.end_impersonation(id, "DIAKHIRI", Some(actor_id), &origin(ip, &headers)).await {
        Ok(Some(family)) => {
            forget(&live, id, family).await;
            Json(json!({ "code": "OK", "data": { "berakhir": true } })).into_response()
        }
        Ok(None) => {
            ApiError::new(ProblemCode::NotFound, "Sesi impersonasi tidak ditemukan atau sudah berakhir").into_response()
        }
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

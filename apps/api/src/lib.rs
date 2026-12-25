//! Composition root helpers exposed for integration tests and `main.rs`.
#![allow(deprecated)]

pub mod config;
pub mod ops;
pub mod state;

use std::sync::Arc;

use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;
use axum::{Extension, Router};
use chrono::Utc;
use http_admin::{AdminAccessConfig, AdminLiveDeps};
use http_api::G1LiveDeps;
use http_core::{
    ApiError, BearerAuthFn, ClientIp, LayerProbe, ProblemCode, RateLimitFn, RateScope, RedMetrics,
    RouteTable, StackConfig, build_9layer_stack,
};
use kernel::Principal;
use postgres_primary::PgAuthOps;
use postgres_primary::audit_tx::{AuditWriteEvent, attach_impersonation_metadata};
use postgres_primary::impersonasi_ops::Pemanggil;
use postgres_primary::sesi_ops::Asal;
use security::jwt::JwtManager;

pub fn build_merged_router(
    admin_access: AdminAccessConfig,
    probe: Option<LayerProbe>,
) -> Result<Router, String> {
    build_live_router(admin_access, probe, G1LiveDeps::default(), None, 10)
}

pub fn build_live_router(
    admin_access: AdminAccessConfig,
    probe: Option<LayerProbe>,
    g1_deps: G1LiveDeps,
    jwt_manager: Option<Arc<JwtManager>>,
    auth_rate_limit_per_min: u64,
) -> Result<Router, String> {
    build_live_router_with_metrics(admin_access, probe, g1_deps, jwt_manager, auth_rate_limit_per_min, None)
}

pub fn build_live_router_with_metrics(
    admin_access: AdminAccessConfig,
    probe: Option<LayerProbe>,
    g1_deps: G1LiveDeps,
    jwt_manager: Option<Arc<JwtManager>>,
    auth_rate_limit_per_min: u64,
    metrics: Option<RedMetrics>,
) -> Result<Router, String> {
    let mut route_table = RouteTable::new();
    http_api::register_policies(&mut route_table)?;
    http_admin::register_policies(&mut route_table)?;

    let rate_limiter: Option<RateLimitFn> = g1_deps.redis.clone().map(|redis| {
        let rl: RateLimitFn = Arc::new(move |ip: String, scope: RateScope| {
            let redis = Arc::clone(&redis);
            Box::pin(async move {
                let (bucket, limit) = match scope {
                    RateScope::AuthCredentialsIp => ("auth_cred", auth_rate_limit_per_min),
                    RateScope::AuthSsoIp => ("auth_sso", auth_rate_limit_per_min.max(10)),
                    RateScope::StaffAndIp => ("admin", 120),
                    RateScope::UserOrIp => ("user", 300),
                    RateScope::WebhookProviderIp => ("webhook", 60),
                    RateScope::GlobalIp => ("global", 600),
                };
                let key = format!("apiv2:rl:{bucket}:{ip}");
                redis.check_rate_limit(&key, limit, 60).await
            })
        });
        rl
    });

    let bearer_auth: Option<BearerAuthFn> = jwt_manager.map(|mgr| {
        let redis = g1_deps.redis.clone();
        let domain = g1_deps.domain.clone();
        let auth_imp = g1_deps.auth_ops.clone();
        let auth_fn: BearerAuthFn = Arc::new(move |token: String| {
            let mgr = Arc::clone(&mgr);
            let redis = redis.clone();
            let domain = domain.clone();
            let auth_imp = auth_imp.clone();
            Box::pin(async move {
                let claims = mgr
                    .verify(&token)
                    .map_err(|e| ApiError::new(ProblemCode::Unauthorized, e.to_string()))?;
                // Fail-closed live check for `imp` impersonation JWT claims (Redis cache -> PG fallback).
                if let Some(ref imp) = claims.imp {
                    if !imp.is_valid() {
                        return Err(ApiError::new(
                            ProblemCode::Unauthorized,
                            "klaim impersonasi tidak valid",
                        ));
                    }
                    let cached = match &redis {
                        Some(r) => r.get_impersonation_status(&imp.id).await,
                        None => None,
                    };
                    let active = match cached {
                        Some(v) => v,
                        None => {
                            let id = |raw: &str| uuid::Uuid::parse_str(raw).ok();
                            let db_active = match (&auth_imp, id(&claims.user_id), id(&imp.id)) {
                                (Some(auth), Some(user_id), Some(record)) => auth
                                    .check_impersonation(Pemanggil {
                                        user_id,
                                        sid: claims.sid.as_deref().and_then(id),
                                        impersonasi: Some(record),
                                    })
                                    .await
                                    .map_err(|e| {
                                        tracing::error!(error = %e, "gagal memeriksa sesi impersonasi");
                                        ApiError::new(
                                            ProblemCode::ServiceUnavailable,
                                            "tidak dapat memverifikasi sesi impersonasi",
                                        )
                                    })?
                                    .is_some(),
                                _ => false,
                            };
                            if let Some(r) = &redis {
                                let ttl = if db_active { 30 } else { 300 };
                                r.set_impersonation_status(&imp.id, db_active, ttl).await;
                            }
                            db_active
                        }
                    };
                    if !active {
                        return Err(ApiError::new(
                            ProblemCode::Unauthorized,
                            "sesi impersonasi tidak aktif atau telah diakhiri",
                        ));
                    }
                }
                if let Some(ref sid) = claims.sid {
                    let redis_status = match &redis {
                        Some(r) => r.try_is_session_revoked(sid).await,
                        None => None,
                    };
                    let revoked = match redis_status {
                        Some(v) => v,
                        None => match &domain {
                            // Always fall back to DB on Redis miss/error/degraded state (SEC-03).
                            Some(db) => db.is_session_revoked_db(sid).await,
                            None => {
                                return Err(ApiError::new(
                                    ProblemCode::ServiceUnavailable,
                                    "tidak dapat memverifikasi status revokasi sesi",
                                ));
                            }
                        },
                    };
                    if revoked {
                        return Err(ApiError::new(
                            ProblemCode::Unauthorized,
                            "sesi telah dicabut",
                        ));
                    }
                }
                // Compare JWT permission claims against live effective permissions (Redis TTL <= 15s -> PG).
                // On mismatch, reject stale token with `401 PERMISSIONS_CHANGED` matching Go `apps/api`.
                let effective_perms = if let (Some(db), Ok(uid)) = (&domain, uuid::Uuid::parse_str(&claims.user_id)) {
                    let bypass_cache = db.has_expiring_direct_permission(uid, 20).await;
                    let cached = if bypass_cache {
                        None
                    } else {
                        match &redis {
                            Some(r) => r.get_cached_permissions(&claims.user_id).await,
                            None => None,
                        }
                    };
                    let live_perms = match cached {
                        Some(perms) => perms,
                        None => match db.effective_permissions(uid, &claims.role).await {
                            Ok(perms) => {
                                if !bypass_cache
                                    && let Some(r) = &redis
                                {
                                    r.set_cached_permissions(&claims.user_id, &perms).await;
                                }
                                perms
                            }
                            Err(e) => {
                                tracing::warn!(user_id = %claims.user_id, error = %e, "gagal verifikasi izin efektif (fail-closed)");
                                return Err(ApiError::new(
                                    ProblemCode::ServiceUnavailable,
                                    "gagal memverifikasi izin terkini",
                                ));
                            }
                        },
                    };
                    let mut c_set: Vec<&str> = claims.permissions.iter().map(String::as_str).collect();
                    let mut l_set: Vec<&str> = live_perms.iter().map(String::as_str).collect();
                    c_set.sort_unstable();
                    c_set.dedup();
                    l_set.sort_unstable();
                    l_set.dedup();
                    if c_set != l_set {
                        return Err(ApiError::new(
                            ProblemCode::PermissionsChanged,
                            "izin akun berubah; silakan segarkan sesi",
                        ));
                    }
                    live_perms
                } else {
                    claims.permissions
                };
                Ok(Principal {
                    user_id: claims.user_id,
                    role: claims.role,
                    permissions: effective_perms,
                    session_id: claims.sid,
                    password_change_required: claims.wajib_ganti_password,
                    mfa_setup_required: claims.wajib_setup_mfa,
                    impersonation: claims.imp,
                    authenticated_at: Utc::now(),
                })
            })
        });
        auth_fn
    });

    let admin_deps = AdminLiveDeps {
        domain: g1_deps.domain.clone(),
        ops: g1_deps.master_ops.clone(),
        auth_ops: g1_deps.auth_ops.clone(),
        ops_17_21: g1_deps.ops_17_21.clone(),
        secondary: g1_deps.secondary.clone(),
        redis: g1_deps.redis.clone(),
        email: g1_deps.email.clone(),
    };

    let inner = Router::new()
        .merge(http_api::build_api_router())
        .merge(http_admin::build_admin_router(admin_access)?)
        .layer(axum::middleware::from_fn_with_state(g1_deps.auth_ops.clone(), audit_impersonated_change))
        .layer(Extension(g1_deps))
        .layer(Extension(admin_deps));

    let trusted_proxies: Vec<http_core::Cidr> = std::env::var("TRUSTED_PROXIES")
        .unwrap_or_default()
        .split(',')
        .filter_map(http_core::Cidr::parse)
        .collect();
    let allowed_origins: std::collections::HashSet<String> = std::env::var("APP_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    let is_tls = std::env::var("COOKIE_SECURE")
        .map(|v| v.trim().eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let stack_cfg = StackConfig {
        trusted_proxies,
        allowed_origins,
        is_tls,
        route_table: Arc::new(route_table),
        probe,
        metrics,
        rate_limiter,
        bearer_auth,
        ..StackConfig::default()
    };

    Ok(build_9layer_stack(inner, stack_cfg))
}

/// Every change made while impersonating is recorded under the account really acting, whatever the handler
/// itself writes. Starting, switching and stopping have their own rows.
async fn audit_impersonated_change(
    State(auth): State<Option<Arc<PgAuthOps>>>,
    req: Request,
    next: Next,
) -> Response {
    let impersonated = req.extensions().get::<Principal>().filter(|p| p.impersonation.is_some()).cloned();
    let method = req.method().clone();
    let route = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_owned()).unwrap_or_default();
    let (Some(p), Some(auth), false, false) =
        (impersonated, auth, method.is_safe(), route.starts_with("/v1/auth/"))
    else {
        return next.run(req).await;
    };
    let asal = Asal::new(
        req.extensions().get::<ClientIp>().map(|c| c.0.as_str()),
        req.headers().get(http::header::USER_AGENT).and_then(|v| v.to_str().ok()),
    );
    let response = next.run(req).await;
    let status = response.status().as_u16();
    let (actor, id) = p
        .impersonation
        .as_ref()
        .map(|imp| (uuid::Uuid::parse_str(&imp.by.user_id).ok(), imp.id.clone()))
        .unwrap_or_default();
    let metadata = serde_json::json!({ "metode": method.as_str(), "rute": route, "status": status });
    let event = AuditWriteEvent {
        hasil: match status {
            401 | 403 => "DITOLAK",
            400.. => "GAGAL",
            _ => "BERHASIL",
        }
        .into(),
        ip: asal.ip,
        user_agent: asal.user_agent,
        metadata: attach_impersonation_metadata(Some(metadata), Some(&p)),
        ..AuditWriteEvent::baru(actor, "IMPERSONASI_AKSI", "impersonasi_sesi", id)
    };
    if let Err(e) = auth.record_impersonated_request(event).await {
        tracing::error!(error = %e, "gagal mencatat perubahan selama impersonasi");
    }
    response
}

//! Single `ServiceBuilder` implementing the exact 9-layer HTTP middleware pipeline:
//! L1 TrustedProxy -> L2 RequestId/Tracing -> L3 BodyLimit/Timeout -> L4 SecurityHeaders
//! -> L5 CORS -> L6 RateLimiter -> L7 Authentication -> L8 CSRF -> L9 Authorization -> CatchPanic.

use std::collections::HashSet;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use http::{HeaderValue, Method, Request, Response, StatusCode, header};
use tower::{Layer, Service, ServiceBuilder};
use uuid::Uuid;

/// Tracks how the request authenticated at `L7_AUTHENTICATION`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthSource {
    BearerHeader,
    CookieSession,
}

fn constant_time_eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_cookie_value(headers: &http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|pair| {
                let (k, v) = pair.trim().split_once('=')?;
                if k == name && !v.trim().is_empty() {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
        })
}

use crate::client_ip::{Cidr, resolve_client_ip};
use crate::data_env::DataEnv;
use crate::headers::apply_security_headers;
use crate::metrics::RedMetrics;
use crate::problem::{ApiError, ProblemCode};
use crate::routes::{AuthMode, RoutePolicy, RouteTable};

pub const LAYER_ORDER: &[&str] = &[
    "L1_TRUSTED_PROXY",
    "L2_REQUEST_ID_TRACING",
    "L3_BODY_LIMIT_TIMEOUT",
    "L4_SECURITY_HEADERS",
    "L5_CORS",
    "L6_RATE_LIMITER",
    "L7_AUTHENTICATION",
    "L8_CSRF",
    "L9_AUTHORIZATION",
    "INNER_CATCH_PANIC",
];

/// Test hook recording exact middleware traversal order per request.
#[derive(Debug, Clone, Default)]
pub struct LayerProbe(Arc<Mutex<Vec<&'static str>>>);

impl LayerProbe {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, label: &'static str) {
        self.0.lock().expect("probe mutex").push(label);
    }

    pub fn snapshot(&self) -> Vec<&'static str> {
        self.0.lock().expect("probe mutex").clone()
    }
}

/// Async L6 rate limiter hook returning `Ok(())` or `Err(retry_after_secs)`.
pub type RateLimitFn = Arc<
    dyn Fn(String, crate::routes::RateScope) -> Pin<Box<dyn Future<Output = Result<(), u64>> + Send>>
        + Send
        + Sync,
>;

/// Async L7 authenticator hook (verifies JWT HS256 + revocation check in Redis).
pub type BearerAuthFn = Arc<
    dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<kernel::Principal, ApiError>> + Send>>
        + Send
        + Sync,
>;

#[derive(Clone)]
pub struct StackConfig {
    pub trusted_proxies: Vec<Cidr>,
    pub allowed_origins: HashSet<String>,
    pub is_tls: bool,
    pub default_body_limit: usize,
    pub default_timeout: Duration,
    pub route_table: Arc<RouteTable>,
    pub probe: Option<LayerProbe>,
    pub metrics: Option<RedMetrics>,
    pub rate_limiter: Option<RateLimitFn>,
    pub bearer_auth: Option<BearerAuthFn>,
}

impl std::fmt::Debug for StackConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StackConfig")
            .field("is_tls", &self.is_tls)
            .field("default_body_limit", &self.default_body_limit)
            .field("default_timeout", &self.default_timeout)
            .field("rate_limiter_enabled", &self.rate_limiter.is_some())
            .field("bearer_auth_enabled", &self.bearer_auth.is_some())
            .finish()
    }
}

impl Default for StackConfig {
    fn default() -> Self {
        Self {
            trusted_proxies: Vec::new(),
            allowed_origins: HashSet::new(),
            is_tls: false,
            default_body_limit: 64 * 1024,
            default_timeout: Duration::from_secs(10),
            route_table: Arc::new(RouteTable::new()),
            probe: None,
            metrics: None,
            rate_limiter: None,
            bearer_auth: None,
        }
    }
}

#[derive(Clone)]
struct StageLayer {
    label: &'static str,
    cfg: Arc<StackConfig>,
}

impl<S> Layer<S> for StageLayer {
    type Service = StageService<S>;

    fn layer(&self, inner: S) -> Self::Service {
        StageService {
            inner,
            label: self.label,
            cfg: Arc::clone(&self.cfg),
        }
    }
}

#[derive(Clone)]
struct StageService<S> {
    inner: S,
    label: &'static str,
    cfg: Arc<StackConfig>,
}

impl<S> std::fmt::Debug for StageService<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StageService")
            .field("label", &self.label)
            .finish()
    }
}

impl<S> Service<Request<Body>> for StageService<S>
where
    S: Service<Request<Body>, Response = Response<Body>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    S::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    type Response = Response<Body>;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, mut req: Request<Body>) -> Self::Future {
        if let Some(ref probe) = self.cfg.probe {
            probe.record(self.label);
        }

        let cfg = Arc::clone(&self.cfg);
        let label = self.label;
        let mut inner = self.inner.clone();

        let policy: Option<RoutePolicy> = cfg.route_table.lookup(req.method(), req.uri().path()).cloned();

        Box::pin(async move {
            match label {
                "L1_TRUSTED_PROXY" => {
                    let peer: IpAddr = req
                        .extensions()
                        .get::<ConnectInfo<SocketAddr>>()
                        .map(|ci| ci.0.ip())
                        .unwrap_or_else(|| IpAddr::from([0, 0, 0, 0]));
                    let xff = req
                        .headers()
                        .get("x-forwarded-for")
                        .and_then(|v| v.to_str().ok());
                    let client_ip = resolve_client_ip(peer, xff, &cfg.trusted_proxies);
                    req.extensions_mut().insert(client_ip);
                    inner.call(req).await
                }
                "L2_REQUEST_ID_TRACING" => {
                    let req_id = req
                        .headers()
                        .get("x-request-id")
                        .and_then(|v| v.to_str().ok())
                        .filter(|s| kernel::is_safe_request_id(s))
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| Uuid::new_v4().to_string());
                    let data_env = DataEnv::from_headers(req.headers());
                    req.extensions_mut().insert(req_id.clone());
                    req.extensions_mut().insert(data_env);

                    let method_str = req.method().as_str().to_string();
                    let route_label = policy
                        .as_ref()
                        .map(|p| p.path_template.clone())
                        .unwrap_or_else(|| "unmatched".into());
                    let t0 = std::time::Instant::now();
                    let mut resp = inner.call(req).await?;
                    if let Some(ref m) = cfg.metrics {
                        m.record(&method_str, &route_label, resp.status().as_u16(), t0.elapsed());
                    }
                    if let Ok(v) = HeaderValue::from_str(&req_id) {
                        resp.headers_mut().insert("x-request-id", v);
                    }
                    data_env.apply_header(resp.headers_mut());
                    Ok(resp)
                }
                "L3_BODY_LIMIT_TIMEOUT" => {
                    let limit = policy
                        .as_ref()
                        .map_or(cfg.default_body_limit, |p| p.body_limit_bytes);
                    let timeout = policy.as_ref().map_or(cfg.default_timeout, |p| p.timeout);

                    if let Some(len) = req
                        .headers()
                        .get(header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<usize>().ok())
                        && len > limit
                    {
                        let mut err = ApiError::new(
                            ProblemCode::PayloadTooLarge,
                            format!("ukuran body melebihi batas {limit} byte"),
                        );
                        if let Some(id) = req.extensions().get::<String>() {
                            err = err.with_request_id(id.clone());
                        }
                        use axum::response::IntoResponse;
                        return Ok(err.into_response());
                    }

                    let is_streaming = policy.as_ref().is_some_and(|p| p.is_streaming);
                    if is_streaming {
                        return inner.call(req).await;
                    }

                    // Enforce per-route body limit even when `Content-Length` is omitted (chunked transfer).
                    if matches!(*req.method(), Method::POST | Method::PUT | Method::PATCH) {
                        let req_id = req.extensions().get::<String>().cloned();
                        let (parts, body) = req.into_parts();
                        let bytes = match to_bytes(body, limit).await {
                            Ok(b) => b,
                            Err(_) => {
                                let mut err = ApiError::new(
                                    ProblemCode::PayloadTooLarge,
                                    format!("ukuran body melebihi batas {limit} byte"),
                                );
                                if let Some(id) = req_id {
                                    err = err.with_request_id(id);
                                }
                                use axum::response::IntoResponse;
                                return Ok(err.into_response());
                            }
                        };
                        req = Request::from_parts(parts, Body::from(bytes));
                    }

                    match tokio::time::timeout(timeout, inner.call(req)).await {
                        Ok(res) => res,
                        Err(_) => {
                            use axum::response::IntoResponse;
                            Ok(ApiError::new(ProblemCode::Timeout, "batas waktu permintaan terlampaui").into_response())
                        }
                    }
                }
                "L4_SECURITY_HEADERS" => {
                    let allow_public_cache = policy.as_ref().is_some_and(|p| p.allow_public_cache);
                    let mut resp = inner.call(req).await?;
                    apply_security_headers(resp.headers_mut(), cfg.is_tls, allow_public_cache);
                    Ok(resp)
                }
                "L5_CORS" => {
                    // Default-deny CORS for unmatched routes and all admin/alias paths.
                    let allow_cors = policy.as_ref().is_some_and(|p| p.allow_cors);
                    let origin = req
                        .headers()
                        .get(header::ORIGIN)
                        .and_then(|v| v.to_str().ok())
                        .map(ToOwned::to_owned);
                    let mut resp = inner.call(req).await?;
                    if allow_cors
                        && let Some(orig) = origin
                        && cfg.allowed_origins.contains(&orig)
                        && let Ok(hv) = HeaderValue::from_str(&orig)
                    {
                        resp.headers_mut()
                            .insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, hv);
                        resp.headers_mut().insert(
                            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
                            HeaderValue::from_static("true"),
                        );
                        resp.headers_mut()
                            .insert(header::VARY, HeaderValue::from_static("Origin"));
                    }
                    Ok(resp)
                }
                "L6_RATE_LIMITER" => {
                    if let Some(limiter) = &cfg.rate_limiter
                        && let Some(p) = &policy
                    {
                        let ip = req
                            .extensions()
                            .get::<crate::client_ip::ClientIp>()
                            .map_or_else(|| "unknown".into(), |c| c.0.clone());
                        if let Err(retry_after) = limiter(ip, p.rate_scope).await {
                            return Ok(crate::problem::rate_limited_response(retry_after));
                        }
                    }
                    inner.call(req).await
                }
                "L7_AUTHENTICATION" => {
                    if let Some(auth_fn) = &cfg.bearer_auth
                        && let Some(p) = &policy
                        && matches!(p.auth_mode, AuthMode::Bearer | AuthMode::StaffClientKeyAndBearer)
                        && req.extensions().get::<kernel::Principal>().is_none()
                    {
                        let bearer_hdr = req
                            .headers()
                            .get(header::AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|t| (t.to_string(), AuthSource::BearerHeader));
                        let bearer = bearer_hdr.or_else(|| {
                            // Browser clients calling `/api/v1/*` send the session JWT in the
                            // `garda_access` cookie rather than an Authorization header.
                            extract_cookie_value(req.headers(), "garda_access")
                                .map(|t| (t, AuthSource::CookieSession))
                        });
                        match bearer {
                            Some((tok, source)) => match auth_fn(tok).await {
                                Ok(principal) => {
                                    req.extensions_mut().insert(source);
                                    req.extensions_mut().insert(principal);
                                }
                                Err(err) => {
                                    use axum::response::IntoResponse;
                                    return Ok(err.into_response());
                                }
                            },
                            None => {
                                use axum::response::IntoResponse;
                                return Ok(ApiError::new(
                                    ProblemCode::Unauthorized,
                                    "token autentikasi Bearer tidak ditemukan",
                                )
                                .into_response());
                            }
                        }
                    }
                    // Enforce `wajib_ganti_password` & `wajib_setup_mfa` allowlists live!
                    if let Some(principal) = req.extensions().get::<kernel::Principal>() {
                        let path = req.uri().path();
                        // Reading the own profile stays open during a forced step, changing it does not.
                        let edits_profile = path == "/v1/auth/me" && *req.method() != Method::GET;
                        if principal.impersonation.is_some()
                            && identity::is_forbidden_during_impersonation(req.method().as_str(), path)
                        {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::ImpersonationRestricted,
                                "Aksi ini tidak tersedia selama impersonasi. Kembali ke akun asli terlebih dahulu",
                            )
                            .into_response());
                        }
                        if principal.password_change_required
                            && (edits_profile || !identity::is_allowed_during_password_change(path))
                        {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::PasswordChangeRequired,
                                "wajib mengganti kata sandi sebelum mengakses endpoint ini",
                            )
                            .into_response());
                        }
                        if principal.mfa_setup_required
                            && (edits_profile || !identity::is_allowed_during_mfa_setup(path))
                        {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::MfaSetupRequired,
                                "wajib mengaktifkan MFA sebelum mengakses endpoint ini",
                            )
                            .into_response());
                        }
                    }
                    inner.call(req).await
                }
                "L8_CSRF" => {
                    // Enforce Origin + double-submit CSRF token for cookie-authenticated mutations.
                    let is_mutation = matches!(
                        *req.method(),
                        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
                    );
                    let is_cookie_auth = req.extensions().get::<AuthSource>().copied()
                        == Some(AuthSource::CookieSession);
                    if is_mutation && is_cookie_auth {
                        let origin_ok = {
                            let raw = req
                                .headers()
                                .get(header::ORIGIN)
                                .or_else(|| req.headers().get(header::REFERER))
                                .and_then(|v| v.to_str().ok());
                            match raw {
                                Some(o) if !cfg.allowed_origins.is_empty() => {
                                    let normalized = o
                                        .find("://")
                                        .map(|idx| {
                                            let rest = &o[idx + 3..];
                                            let end = rest.find('/').unwrap_or(rest.len());
                                            format!("{}{}", &o[..idx + 3], &rest[..end])
                                        })
                                        .unwrap_or_else(|| o.to_string());
                                    cfg.allowed_origins.contains(&normalized)
                                }
                                Some(_) => false,
                                None => false,
                            }
                        };
                        let csrf_cookie = extract_cookie_value(req.headers(), "garda_csrf");
                        let csrf_header = req
                            .headers()
                            .get("x-csrf-token")
                            .and_then(|v| v.to_str().ok())
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        let token_ok = match (csrf_cookie, csrf_header) {
                            (Some(c), Some(h)) => constant_time_eq_bytes(c.as_bytes(), h.as_bytes()),
                            _ => false,
                        };
                        if !origin_ok || !token_ok {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::Forbidden,
                                "validasi CSRF/Origin gagal untuk permintaan berbasis cookie",
                            )
                            .into_response());
                        }
                    }
                    inner.call(req).await
                }
                "L9_AUTHORIZATION" => {
                    if let Some(p) = policy
                        && let Some(principal) = req.extensions().get::<kernel::Principal>()
                    {
                        if let Some(required) = p.required_permission
                            && !principal.has_any_permission(&required.split('|').collect::<Vec<_>>())
                        {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::Forbidden,
                                format!("memerlukan izin {}", required.replace('|', " atau ")),
                            )
                            .into_response());
                        }
                        if let Some(second) = p.secondary_permission
                            && !principal.has_permission(&second)
                        {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::Forbidden,
                                format!("memerlukan izin tambahan {second}"),
                            )
                            .into_response());
                        }
                        if let Some(role) = p.required_role
                            && !principal.has_role(&role)
                        {
                            use axum::response::IntoResponse;
                            return Ok(ApiError::new(
                                ProblemCode::Forbidden,
                                format!("memerlukan peran {role}"),
                            )
                            .into_response());
                        }
                    }
                    inner.call(req).await
                }
                "INNER_CATCH_PANIC" => {
                    let resp = inner.call(req).await?;
                    if resp.status() == StatusCode::INTERNAL_SERVER_ERROR {
                        tracing::warn!(path = %resp.status(), "internal error normalized");
                    }
                    Ok(resp)
                }
                _ => inner.call(req).await,
            }
        })
    }
}

/// Build the single ordered 9-layer `ServiceBuilder` wrapping an Axum `Router`.
/// Declaration order top -> bottom is outer -> inner.
pub fn build_9layer_stack(router: Router, cfg: StackConfig) -> Router {
    let cfg = Arc::new(cfg);
    let make = |label: &'static str| StageLayer {
        label,
        cfg: Arc::clone(&cfg),
    };
    let stack = ServiceBuilder::new()
        .layer(make("L1_TRUSTED_PROXY"))
        .layer(make("L2_REQUEST_ID_TRACING"))
        .layer(make("L3_BODY_LIMIT_TIMEOUT"))
        .layer(make("L4_SECURITY_HEADERS"))
        .layer(make("L5_CORS"))
        .layer(make("L6_RATE_LIMITER"))
        .layer(make("L7_AUTHENTICATION"))
        .layer(make("L8_CSRF"))
        .layer(make("L9_AUTHORIZATION"))
        .layer(make("INNER_CATCH_PANIC"));

    router.layer(stack)
}

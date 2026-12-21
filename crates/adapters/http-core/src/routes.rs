//! Pre-routing `RoutePolicy` & `RouteTable` backed by `matchit`.

use std::collections::HashMap;
use std::time::Duration;

use http::Method;
use matchit::Router as MatchRouter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMode {
    Public,
    OptionalBearer,
    Bearer,
    MfaChallenge,
    CookieSession,
    StaffClientKeyAndBearer,
    S2sHmac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateScope {
    GlobalIp,
    AuthCredentialsIp,
    AuthSsoIp,
    UserOrIp,
    StaffAndIp,
    WebhookProviderIp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutePolicy {
    pub path_template: String,
    pub body_limit_bytes: usize,
    pub timeout: Duration,
    pub auth_mode: AuthMode,
    pub rate_scope: RateScope,
    pub allow_cors: bool,
    pub allow_public_cache: bool,
    /// One permission, or several separated by `|` when any of them is enough; the handler then checks the
    /// permission of the concrete action.
    pub required_permission: Option<String>,
    pub secondary_permission: Option<String>,
    pub required_role: Option<String>,
    /// When `true`, L3 skips the short request timeout (e.g. SSE `/v1/ews/stream`).
    pub is_streaming: bool,
}

impl RoutePolicy {
    pub fn default_public(path_template: impl Into<String>) -> Self {
        Self {
            path_template: path_template.into(),
            body_limit_bytes: 64 * 1024,
            timeout: Duration::from_secs(10),
            auth_mode: AuthMode::Public,
            rate_scope: RateScope::GlobalIp,
            allow_cors: true,
            allow_public_cache: false,
            required_permission: None,
            secondary_permission: None,
            required_role: None,
            is_streaming: false,
        }
    }

    pub fn bearer(path_template: impl Into<String>) -> Self {
        Self {
            auth_mode: AuthMode::Bearer,
            rate_scope: RateScope::UserOrIp,
            ..Self::default_public(path_template)
        }
    }

    pub fn admin(
        path_template: impl Into<String>,
        permission: Option<String>,
        role: Option<String>,
        body_limit_bytes: usize,
        timeout: Duration,
    ) -> Self {
        Self {
            path_template: path_template.into(),
            body_limit_bytes,
            timeout,
            auth_mode: AuthMode::StaffClientKeyAndBearer,
            rate_scope: RateScope::StaffAndIp,
            allow_cors: false, // Admin CORS strictly disabled
            allow_public_cache: false,
            required_permission: permission,
            secondary_permission: None,
            required_role: role,
            is_streaming: false,
        }
    }
}

#[derive(Debug, Default)]
pub struct RouteTable {
    by_method: HashMap<Method, MatchRouter<RoutePolicy>>,
}

impl RouteTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, method: Method, policy: RoutePolicy) -> Result<(), String> {
        let router = self.by_method.entry(method).or_default();
        let path = policy.path_template.clone();
        router
            .insert(path.clone(), policy)
            .map_err(|e| format!("duplikat/invalid route policy '{path}': {e}"))
    }

    pub fn lookup(&self, method: &Method, path: &str) -> Option<&RoutePolicy> {
        let router = self.by_method.get(method)?;
        router.at(path).ok().map(|m| m.value)
    }
}

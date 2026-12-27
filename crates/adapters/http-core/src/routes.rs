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
    semua: Vec<(Method, RoutePolicy)>,
    cadangan: Option<Box<RouteTable>>,
}

impl RouteTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, method: Method, policy: RoutePolicy) -> Result<(), String> {
        let router = self.by_method.entry(method.clone()).or_default();
        let path = policy.path_template.clone();
        router
            .insert(path.clone(), policy.clone())
            .map_err(|e| format!("duplikat/invalid route policy '{path}': {e}"))?;
        self.semua.push((method, policy));
        Ok(())
    }

    /// Everything that was inserted, in that order; not what [`Self::dengan_cadangan`] adds.
    pub fn semua(&self) -> &[(Method, RoutePolicy)] {
        &self.semua
    }

    /// `HEAD` follows the policy of `GET`: axum answers it with the `GET` handler, so without this it would run
    /// with no sign-in, permission or rate limit.
    pub fn lookup(&self, method: &Method, path: &str) -> Option<&RoutePolicy> {
        let method = if method == Method::HEAD { &Method::GET } else { method };
        let sendiri = self.by_method.get(method).and_then(|r| r.at(path).ok()).map(|m| m.value);
        sendiri.or_else(|| self.cadangan.as_ref()?.lookup(method, path))
    }

    /// Ask `lain` for every path this table does not have itself, like a router with a fallback service.
    pub fn dengan_cadangan(mut self, lain: Self) -> Self {
        self.cadangan = Some(Box::new(lain));
        self
    }

    /// Methods with a policy for `path`, sorted by name.
    pub fn metode(&self, path: &str) -> Vec<&Method> {
        let mut ada: Vec<_> = self.by_method.iter().filter(|(_, r)| r.at(path).is_ok()).map(|(m, _)| m).collect();
        ada.extend(self.cadangan.iter().flat_map(|c| c.metode(path)));
        ada.sort_unstable_by_key(|m| m.as_str());
        ada.dedup();
        ada
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_policy_wins_over_the_fallback() {
        let (mut sendiri, mut lain) = (RouteTable::new(), RouteTable::new());
        sendiri.insert(Method::GET, RoutePolicy::bearer("/v1/a")).unwrap();
        lain.insert(Method::GET, RoutePolicy::default_public("/v1/a")).unwrap();
        lain.insert(Method::POST, RoutePolicy::default_public("/v1/a")).unwrap();
        let table = sendiri.dengan_cadangan(lain);
        assert_eq!(table.lookup(&Method::GET, "/v1/a").map(|p| p.auth_mode), Some(AuthMode::Bearer));
        assert_eq!(table.lookup(&Method::POST, "/v1/a").map(|p| p.auth_mode), Some(AuthMode::Public));
        assert_eq!(table.metode("/v1/a"), [&Method::GET, &Method::POST]);
        assert!(table.lookup(&Method::GET, "/v1/b").is_none());
    }

    #[test]
    fn head_follows_the_policy_of_get() {
        let mut table = RouteTable::new();
        table.insert(Method::GET, RoutePolicy::default_public("/v1/a/{id}")).unwrap();
        table.insert(Method::POST, RoutePolicy::default_public("/v1/b")).unwrap();
        assert_eq!(table.lookup(&Method::HEAD, "/v1/a/1"), table.lookup(&Method::GET, "/v1/a/1"));
        assert!(table.lookup(&Method::HEAD, "/v1/a/1").is_some());
        assert!(table.lookup(&Method::HEAD, "/v1/b").is_none());
    }
}

//! External ingestion HTTP connectors (`pihps`, `bmkg`, `bps`, `bapanas`, `openweather`)
//! with defense-in-depth protections:
//! - SSRF guard (blocks non-HTTP(S), loopback, RFC1918 private, link-local, metadata `169.254.169.254`, IPv6 ULA)
//! - `robots.txt` per-host rule parser & cache
//! - Per-host minimum interval rate limiter
//! - Exponential backoff retry with `CancellationToken`
//! - 3-state circuit breaker (`Closed` / `Open` / `HalfOpen`)
//! - Env-only `SecretString` API keys (`BPS_API_KEY`, `OPENWEATHER_API_KEY`) never logged or serialized.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kernel::{KernelError, SecretString};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use url::Url;

pub const DEFAULT_USER_AGENT: &str = "GardaInflasiBot/2.0 (+https://gardainflasi.id)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorKind {
    Pihps,
    Bmkg,
    Bps,
    Bapanas,
    OpenWeather,
}

impl ConnectorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pihps => "pihps",
            Self::Bmkg => "bmkg",
            Self::Bps => "bps",
            Self::Bapanas => "bapanas",
            Self::OpenWeather => "openweather",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::Pihps => "https://www.bi.go.id/hargapangan",
            Self::Bmkg => "https://api.bmkg.go.id/publik",
            Self::Bps => "https://webapi.bps.go.id/v1/api",
            Self::Bapanas => "https://panelharga.badanpangan.go.id/api",
            Self::OpenWeather => "https://api.openweathermap.org/data/2.5",
        }
    }
}

/// Env-only connector configuration (never stores API keys in DB).
#[derive(Clone)]
pub struct ConnectorConfig {
    pub kind: ConnectorKind,
    pub base_url: String,
    pub api_key: Option<SecretString>,
    pub min_interval: Duration,
    pub max_retries: u32,
    pub timeout: Duration,
    pub respect_robots_txt: bool,
}

impl std::fmt::Debug for ConnectorConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectorConfig")
            .field("kind", &self.kind)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .field("min_interval_ms", &self.min_interval.as_millis())
            .field("max_retries", &self.max_retries)
            .field("respect_robots_txt", &self.respect_robots_txt)
            .finish()
    }
}

impl ConnectorConfig {
    pub fn from_env(kind: ConnectorKind) -> Self {
        let api_key = match kind {
            ConnectorKind::Bps => std::env::var("BPS_API_KEY")
                .ok()
                .filter(|s| !s.is_empty())
                .map(SecretString::new),
            ConnectorKind::OpenWeather => std::env::var("OPENWEATHER_API_KEY")
                .ok()
                .filter(|s| !s.is_empty())
                .map(SecretString::new),
            _ => None,
        };
        Self {
            kind,
            base_url: kind.default_base_url().into(),
            api_key,
            min_interval: Duration::from_millis(500),
            max_retries: 2,
            timeout: Duration::from_secs(12),
            respect_robots_txt: true,
        }
    }
}

// ── SSRF Guard ──────────────────────────────────────────────────────────────

/// Reject URLs targeting non-HTTP(S) schemes, loopback, RFC1918 private networks,
/// link-local/cloud metadata endpoints (`169.254.169.254`), or IPv6 ULA/loopback.
pub fn validate_outbound_url(raw: &str) -> Result<Url, KernelError> {
    let url = Url::parse(raw)
        .map_err(|e| KernelError::Validation(format!("URL konektor tidak valid: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(KernelError::Forbidden(format!(
            "skema URL '{}' ditolak (SSRF guard)",
            url.scheme()
        )));
    }
    let Some(host) = url.host_str() else {
        return Err(KernelError::Validation("host URL kosong".into()));
    };
    let lower = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower == "metadata.google.internal"
    {
        return Err(KernelError::Forbidden(format!(
            "host internal '{lower}' ditolak (SSRF guard)"
        )));
    }
    if let Ok(ip) = lower.parse::<IpAddr>()
        && is_forbidden_ip(ip)
    {
        return Err(KernelError::Forbidden(format!(
            "alamat IP privat/metadata '{ip}' ditolak (SSRF guard)"
        )));
    }
    Ok(url)
}

fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // ULA
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // link-local
        }
    }
}

// ── Robots.txt Parser ───────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct RobotsRules {
    disallowed_prefixes: Vec<String>,
}

impl RobotsRules {
    /// Parse `Disallow:` rules matching `User-agent: *` or `GardaInflasiBot`.
    pub fn parse(content: &str) -> Self {
        let mut active = false;
        let mut disallowed = Vec::new();
        for raw_line in content.lines() {
            let line = raw_line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "user-agent" {
                let ua = val.to_ascii_lowercase();
                active = ua == "*" || ua.contains("gardainflasi");
            } else if active && key == "disallow" && !val.is_empty() {
                disallowed.push(val.to_string());
            }
        }
        Self {
            disallowed_prefixes: disallowed,
        }
    }

    pub fn is_allowed(&self, path: &str) -> bool {
        !self
            .disallowed_prefixes
            .iter()
            .any(|p| p == "/" || path.starts_with(p.as_str()))
    }
}

// ── Circuit Breaker ─────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open,
    HalfOpen,
}

#[derive(Debug, Clone)]
struct BreakerEntry {
    failures: u32,
    opened_at: Option<Instant>,
}

// ── Connector Client ────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct IngestionClient {
    http: reqwest::Client,
    last_request: Arc<Mutex<HashMap<String, Instant>>>,
    breakers: Arc<Mutex<HashMap<String, BreakerEntry>>>,
    robots_cache: Arc<Mutex<HashMap<String, RobotsRules>>>,
    failure_threshold: u32,
    reset_after: Duration,
}

impl Default for IngestionClient {
    fn default() -> Self {
        Self::new(5, Duration::from_secs(30))
    }
}

impl IngestionClient {
    pub fn new(failure_threshold: u32, reset_after: Duration) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(DEFAULT_USER_AGENT)
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::none()) // prevent SSRF via redirect
            .build()
            .expect("reqwest client");
        Self {
            http,
            last_request: Arc::new(Mutex::new(HashMap::new())),
            breakers: Arc::new(Mutex::new(HashMap::new())),
            robots_cache: Arc::new(Mutex::new(HashMap::new())),
            failure_threshold: failure_threshold.max(1),
            reset_after,
        }
    }

    pub async fn circuit_state(&self, host: &str) -> CircuitState {
        let map = self.breakers.lock().await;
        match map.get(host) {
            Some(e) if e.failures >= self.failure_threshold => match e.opened_at {
                Some(t) if t.elapsed() >= self.reset_after => CircuitState::HalfOpen,
                Some(_) => CircuitState::Open,
                None => CircuitState::Closed,
            },
            _ => CircuitState::Closed,
        }
    }

    async fn record_success(&self, host: &str) {
        self.breakers.lock().await.remove(host);
    }

    async fn record_failure(&self, host: &str) {
        let mut map = self.breakers.lock().await;
        let entry = map.entry(host.to_string()).or_insert(BreakerEntry {
            failures: 0,
            opened_at: None,
        });
        entry.failures += 1;
        if entry.failures >= self.failure_threshold {
            entry.opened_at = Some(Instant::now());
        }
    }

    async fn wait_rate_limit(&self, host: &str, min_interval: Duration, cancel: &CancellationToken) -> Result<(), KernelError> {
        let sleep_dur = {
            let mut map = self.last_request.lock().await;
            let now = Instant::now();
            if let Some(prev) = map.get(host) {
                let elapsed = now.saturating_duration_since(*prev);
                if elapsed < min_interval {
                    let wait = min_interval - elapsed;
                    map.insert(host.to_string(), now + wait);
                    Some(wait)
                } else {
                    map.insert(host.to_string(), now);
                    None
                }
            } else {
                map.insert(host.to_string(), now);
                None
            }
        };
        if let Some(w) = sleep_dur {
            tokio::select! {
                _ = cancel.cancelled() => return Err(KernelError::Conflict("eksekusi konektor dibatalkan".into())),
                _ = tokio::time::sleep(w) => {}
            }
        }
        Ok(())
    }

    async fn ensure_robots_allowed(&self, url: &Url) -> Result<(), KernelError> {
        let Some(host) = url.host_str() else {
            return Ok(());
        };
        let cached = self.robots_cache.lock().await.get(host).cloned();
        let rules = match cached {
            Some(r) => r,
            None => {
                let robots_url = format!("{}://{host}/robots.txt", url.scheme());
                let parsed = match self
                    .http
                    .get(&robots_url)
                    .timeout(Duration::from_secs(3))
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        let txt = resp.text().await.unwrap_or_default();
                        RobotsRules::parse(&txt)
                    }
                    _ => RobotsRules::default(),
                };
                self.robots_cache.lock().await.insert(host.to_string(), parsed.clone());
                parsed
            }
        };
        if !rules.is_allowed(url.path()) {
            return Err(KernelError::Forbidden(format!(
                "path '{}' dilarang oleh robots.txt host '{host}'",
                url.path()
            )));
        }
        Ok(())
    }

    /// Perform an SSRF-guarded, rate-limited, robots-checked HTTP GET with exponential backoff
    /// retry, circuit breaker, and cooperative `CancellationToken`.
    pub async fn fetch_json(
        &self,
        cfg: &ConnectorConfig,
        raw_url: &str,
        cancel: &CancellationToken,
    ) -> Result<serde_json::Value, KernelError> {
        let url = validate_outbound_url(raw_url)?;
        let host = url.host_str().unwrap_or_default().to_string();

        if self.circuit_state(&host).await == CircuitState::Open {
            return Err(KernelError::Internal(format!(
                "circuit breaker konektor '{host}' sedang terbuka"
            )));
        }
        if cfg.respect_robots_txt {
            self.ensure_robots_allowed(&url).await?;
        }

        let mut last_err = String::new();
        for attempt in 0..=cfg.max_retries {
            if cancel.is_cancelled() {
                return Err(KernelError::Conflict("eksekusi konektor dibatalkan".into()));
            }
            self.wait_rate_limit(&host, cfg.min_interval, cancel).await?;

            let mut req = self.http.get(url.clone()).timeout(cfg.timeout);
            // Attach env-only API keys securely (never logged).
            if let Some(ref key) = cfg.api_key {
                req = match cfg.kind {
                    ConnectorKind::Bps => req.query(&[("key", key.expose())]),
                    ConnectorKind::OpenWeather => req.query(&[("appid", key.expose())]),
                    _ => req.bearer_auth(key.expose()),
                };
            }

            match req.send().await {
                Ok(resp) if resp.status().is_success() => {
                    let val: serde_json::Value = resp
                        .json()
                        .await
                        .map_err(|e| KernelError::Validation(format!("JSON sumber tidak valid: {e}")))?;
                    self.record_success(&host).await;
                    return Ok(val);
                }
                Ok(resp) => {
                    last_err = format!("HTTP {}", resp.status());
                    tracing::warn!(
                        connector = cfg.kind.as_str(),
                        host = %host,
                        status = %resp.status(),
                        attempt,
                        "external connector returned non-2xx"
                    );
                }
                Err(e) => {
                    last_err = e.to_string();
                    tracing::warn!(
                        connector = cfg.kind.as_str(),
                        host = %host,
                        attempt,
                        error = %e,
                        "external connector request failed"
                    );
                }
            }

            self.record_failure(&host).await;
            if attempt < cfg.max_retries {
                let backoff = Duration::from_millis(250 * 2u64.pow(attempt));
                tokio::select! {
                    _ = cancel.cancelled() => return Err(KernelError::Conflict("eksekusi konektor dibatalkan".into())),
                    _ = tokio::time::sleep(backoff) => {}
                }
            }
        }
        Err(KernelError::Internal(format!(
            "konektor {} gagal setelah {} percobaan: {last_err}",
            cfg.kind.as_str(),
            cfg.max_retries + 1
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_guard_blocks_private_loopback_metadata_and_non_http() {
        assert!(validate_outbound_url("http://127.0.0.1:8080/secret").is_err());
        assert!(validate_outbound_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_outbound_url("http://10.0.0.1/internal").is_err());
        assert!(validate_outbound_url("http://192.168.1.10/router").is_err());
        assert!(validate_outbound_url("http://localhost:5432/").is_err());
        assert!(validate_outbound_url("file:///etc/passwd").is_err());
        assert!(validate_outbound_url("http://[::1]/x").is_err());
        assert!(validate_outbound_url("https://api.bmkg.go.id/publik/prakiraan-cuaca").is_ok());
    }

    #[test]
    fn robots_parser_and_secret_debug_redaction() {
        let rules = RobotsRules::parse(
            "User-agent: *\nDisallow: /private/\nDisallow: /admin\n\nUser-agent: OtherBot\nDisallow: /\n",
        );
        assert!(rules.is_allowed("/publik/data"));
        assert!(!rules.is_allowed("/private/keys"));
        assert!(!rules.is_allowed("/admin/panel"));

        let cfg = ConnectorConfig {
            kind: ConnectorKind::Bps,
            base_url: ConnectorKind::Bps.default_base_url().into(),
            api_key: Some(SecretString::new("SUPER_SECRET_BPS_KEY_123")),
            min_interval: Duration::from_millis(200),
            max_retries: 2,
            timeout: Duration::from_secs(5),
            respect_robots_txt: true,
        };
        assert!(!format!("{cfg:?}").contains("SUPER_SECRET_BPS_KEY_123"));
    }

    #[tokio::test]
    async fn circuit_breaker_opens_after_threshold() {
        let client = IngestionClient::new(2, Duration::from_secs(60));
        assert_eq!(client.circuit_state("example.test").await, CircuitState::Closed);
        client.record_failure("example.test").await;
        assert_eq!(client.circuit_state("example.test").await, CircuitState::Closed);
        client.record_failure("example.test").await;
        assert_eq!(client.circuit_state("example.test").await, CircuitState::Open);
        client.record_success("example.test").await;
        assert_eq!(client.circuit_state("example.test").await, CircuitState::Closed);
    }
}

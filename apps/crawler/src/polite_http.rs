//! Polite async HTTP client (`reqwest` + `rustls`) enforcing:
//! - SSRF guard (blocks non-HTTP(S), loopback, RFC1918 private, link-local, metadata `169.254.169.254`)
//! - `robots.txt` parsing & TTL caching per origin (explicit allowlist for official JSON APIs only)
//! - Anti-bot challenge detection: reported, never bypassed
//! - Per-host minimum interval throttling (incl. BMKG 1100 ms floor)
//! - Exponential backoff retry + jitter for 429/5xx/transient transport errors
//! - 3-state per-host circuit breaker (`Closed` / `Open` / `HalfOpen`)
//! - `CancellationToken` graceful cancellation
//! - Anonymous sessions: cookies the caller holds and that go to one host only
//! - Secret redaction (`key=`, `api_key=`, `token=`, `/key/<secret>`, `/trusted/<ticket>`, plus registered secrets)

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use crawler_core::domain::{BLOCKED_CAPTCHA, CrawlerError, HttpSession, HttpTransport};
use kernel::SecretString;
use rand::Rng;
use reqwest::Client;
use serde_json::Value;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use url::Url;

const ROBOTS_CACHE_TTL: Duration = Duration::from_secs(3600);
const CIRCUIT_FAILURE_THRESHOLD: u32 = 3;
const CIRCUIT_OPEN_DURATION: Duration = Duration::from_secs(30);

fn min_host_delay_ms(host: &str) -> u64 {
    if host.eq_ignore_ascii_case("api.bmkg.go.id") || host.eq_ignore_ascii_case("www.bmkg.go.id") {
        1100
    } else {
        0
    }
}

/// Mask registered secrets plus common query/path credential parameters.
pub fn redact_secrets(text: &str, secrets: &[String]) -> String {
    let mut cleaned = mask_param_values(text);
    for secret in secrets {
        if !secret.is_empty() {
            cleaned = cleaned.replace(secret, "***");
        }
    }
    cleaned
}

fn mask_param_values(input: &str) -> String {
    let mut s = input.to_string();
    for needle in ["key=", "api_key=", "token="] {
        let mut out = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some(pos) = rest.to_ascii_lowercase().find(needle) {
            let end_prefix = pos + needle.len();
            out.push_str(&rest[..end_prefix]);
            let after = &rest[end_prefix..];
            let val_len = after
                .find(|c: char| c == '&' || c.is_whitespace() || c == '"')
                .unwrap_or(after.len());
            out.push_str("***");
            rest = &after[val_len..];
        }
        out.push_str(rest);
        s = out;
    }
    // Path segments: `/key/<secret>` of BPS and `/trusted/<ticket>` of Tableau.
    mask_segment_after(&mask_segment_after(&s, "/key/"), "/trusted/")
}

fn mask_segment_after(s: &str, needle: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.to_ascii_lowercase().find(needle) {
        let end_prefix = pos + needle.len();
        out.push_str(&rest[..end_prefix]);
        let after = &rest[end_prefix..];
        let val_len = after
            .find(|c: char| c == '/' || c == '?' || c.is_whitespace() || c == '"')
            .unwrap_or(after.len());
        out.push_str("***");
        rest = &after[val_len..];
    }
    out.push_str(rest);
    out
}

/// Reject URLs targeting non-HTTP(S) schemes, loopback, RFC1918 private, link-local,
/// cloud metadata (`169.254.169.254`), or IPv6 ULA/loopback.
pub fn validate_outbound_url(raw: &str, allow_private_for_test: bool) -> Result<Url, CrawlerError> {
    let url = Url::parse(raw).map_err(|e| CrawlerError::HttpFetch(format!("URL tidak valid: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(CrawlerError::SsrfBlocked(format!("skema '{}'", url.scheme())));
    }
    let Some(host) = url.host_str() else {
        return Err(CrawlerError::SsrfBlocked("host kosong".into()));
    };
    if allow_private_for_test {
        return Ok(url);
    }
    let lower = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.ends_with(".local")
        || lower.ends_with(".internal")
        || lower == "metadata.google.internal"
    {
        return Err(CrawlerError::SsrfBlocked(host.to_string()));
    }
    if let Ok(ip) = lower.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_multicast()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6.is_multicast()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if blocked {
            return Err(CrawlerError::SsrfBlocked(host.to_string()));
        }
    }
    Ok(url)
}

/// Evaluates Allow/Disallow directives matched by User-Agent using longest-prefix precedence.
#[derive(Debug, Clone, Default)]
pub struct RobotsPolicy {
    pub rules: Vec<(bool, String)>,
}

impl RobotsPolicy {
    pub fn is_allowed(&self, path_and_query: &str) -> bool {
        let mut best_len: Option<usize> = None;
        let mut allowed = true;
        for (is_allow, pattern) in &self.rules {
            if pattern.is_empty() {
                continue;
            }
            if path_and_query.starts_with(pattern)
                && best_len.is_none_or(|b| pattern.len() > b)
            {
                best_len = Some(pattern.len());
                allowed = *is_allow;
            }
        }
        allowed
    }
}

type RobotsGroup = (Vec<String>, Vec<(bool, String)>);

pub fn parse_robots(content: &str, user_agent: &str) -> RobotsPolicy {
    let mut groups: Vec<RobotsGroup> = Vec::new();
    let mut agents: Vec<String> = Vec::new();
    let mut rules: Vec<(bool, String)> = Vec::new();
    let mut saw_rule = false;

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        let Some((directive, value)) = line.split_once(':') else {
            continue;
        };
        let d = directive.trim().to_ascii_lowercase();
        let v = value.trim();
        if d == "user-agent" {
            if saw_rule && !agents.is_empty() {
                groups.push((std::mem::take(&mut agents), std::mem::take(&mut rules)));
                saw_rule = false;
            }
            agents.push(v.to_ascii_lowercase());
        } else if matches!(d.as_str(), "allow" | "disallow") && !agents.is_empty() {
            saw_rule = true;
            rules.push((d == "allow", v.to_string()));
        }
    }
    if !agents.is_empty() {
        groups.push((agents, rules));
    }

    let base = user_agent.trim().to_ascii_lowercase();
    let product = base
        .split(['/', ' '])
        .next()
        .unwrap_or("")
        .to_string();

    let mut specific = Vec::new();
    let mut wildcard = Vec::new();
    for (g_agents, g_rules) in groups {
        if g_agents.iter().any(|a| *a == base || (!product.is_empty() && *a == product)) {
            specific.extend(g_rules);
        } else if g_agents.iter().any(|a| a == "*") {
            wildcard.extend(g_rules);
        }
    }
    RobotsPolicy {
        rules: if !specific.is_empty() { specific } else { wildcard },
    }
}

#[derive(Debug, Clone)]
struct CircuitState {
    failures: u32,
    opened_until: Option<Instant>,
}

impl CircuitState {
    fn new() -> Self {
        Self { failures: 0, opened_until: None }
    }

    fn check(&mut self, host: &str) -> Result<(), CrawlerError> {
        if let Some(until) = self.opened_until {
            if Instant::now() < until {
                return Err(CrawlerError::CircuitOpen(host.to_string()));
            }
            // Half-open probe allowed
            self.opened_until = None;
        }
        Ok(())
    }

    fn record_success(&mut self) {
        self.failures = 0;
        self.opened_until = None;
    }

    fn record_failure(&mut self, open_duration: Duration) {
        self.failures += 1;
        if self.failures >= CIRCUIT_FAILURE_THRESHOLD {
            self.opened_until = Some(Instant::now() + open_duration);
        }
    }
}

/// What the caller expects back; only JSON API calls may use the robots allowlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestKind {
    JsonApi,
    Page,
}

/// How a request differs from an ordinary one.
#[derive(Clone, Copy, Default)]
struct SendOptions<'a> {
    session: Option<&'a HttpSession>,
    timeout: Option<Duration>,
    /// Trade a single-use address for a session: one attempt, and the caller judges whatever the site answers.
    exchange: bool,
}

/// `name=value` of every cookie an answer sets, as one `Cookie` header.
fn cookies_of(resp: &reqwest::Response) -> String {
    resp.headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok()?.split(';').next())
        .map(str::trim)
        .filter(|c| c.split_once('=').is_some_and(|(_, value)| !value.is_empty()))
        .collect::<Vec<_>>()
        .join("; ")
}

fn is_antibot_challenge(resp: &reqwest::Response) -> bool {
    resp.headers()
        .get("cf-mitigated")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("challenge"))
}

/// True when a body that should have been data asks for a CAPTCHA instead.
///
/// Only called for a refusal or a non-data answer: many public pages load a CAPTCHA library for an unrelated form.
fn asks_for_captcha(body: &str) -> bool {
    let head: String = body.chars().take(20_000).collect::<String>().to_ascii_lowercase();
    ["captcha", "cf-turnstile", "challenges.cloudflare.com", "cf-chl-"].iter().any(|m| head.contains(m))
}

/// True for a JSON answer that reports a missing or wrong CAPTCHA token instead of data.
fn json_asks_for_captcha(value: &Value) -> bool {
    let failed = value.get("status").is_some_and(|s| s != "success" && s != "OK")
        || value.get("success") == Some(&Value::Bool(false))
        || value.get("error").is_some_and(|e| !e.is_null());
    failed
        && ["message", "error", "errors"]
            .iter()
            .filter_map(|k| value.get(k))
            .any(|v| v.to_string().to_ascii_lowercase().contains("captcha"))
}

#[derive(Debug, Clone)]
pub struct PoliteHttpConfig {
    pub user_agent: String,
    pub delay_ms: u64,
    pub max_attempts: u32,
    pub timeout: Duration,
    pub respect_robots_txt: bool,
    /// Official public JSON API hosts whose `robots.txt` only addresses search-engine indexing.
    /// Applies to JSON calls (`get_json`); HTML pages on the same host still obey `robots.txt`.
    pub api_hosts_skip_robots: BTreeSet<String>,
    pub allow_private_for_test: bool,
    pub circuit_open_duration: Duration,
    pub secrets: Vec<String>,
    /// `Authorization: Bearer` tokens of official APIs, sent over HTTPS to exactly the named host.
    pub bearer_tokens: BTreeMap<String, SecretString>,
}

impl PoliteHttpConfig {
    pub fn production(
        user_agent: String,
        delay_ms: u64,
        api_hosts_skip_robots: BTreeSet<String>,
        secrets: Vec<String>,
    ) -> Self {
        Self {
            user_agent,
            delay_ms,
            max_attempts: 3,
            timeout: Duration::from_secs(25),
            respect_robots_txt: true,
            api_hosts_skip_robots,
            allow_private_for_test: false,
            circuit_open_duration: CIRCUIT_OPEN_DURATION,
            secrets,
            bearer_tokens: BTreeMap::new(),
        }
    }
}

#[derive(Clone)]
pub struct PoliteHttpClient {
    http: Client,
    cfg: Arc<PoliteHttpConfig>,
    cancel: CancellationToken,
    last_req: Arc<Mutex<HashMap<String, Instant>>>,
    robots_cache: Arc<Mutex<HashMap<String, (Instant, RobotsPolicy)>>>,
    circuits: Arc<Mutex<HashMap<String, CircuitState>>>,
    traffic: Arc<Mutex<HashMap<String, HostTraffic>>>,
}

/// Requests sent to one host and how many of them failed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HostTraffic {
    pub requests: u64,
    pub failed: u64,
}

impl std::fmt::Debug for PoliteHttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PoliteHttpClient")
            .field("user_agent", &self.cfg.user_agent)
            .field("delay_ms", &self.cfg.delay_ms)
            .field("max_attempts", &self.cfg.max_attempts)
            .field("respect_robots_txt", &self.cfg.respect_robots_txt)
            .field("api_hosts_skip_robots", &self.cfg.api_hosts_skip_robots)
            .finish()
    }
}

impl PoliteHttpClient {
    pub fn new(cfg: PoliteHttpConfig, cancel: CancellationToken) -> Result<Self, CrawlerError> {
        let http = Client::builder()
            .user_agent(cfg.user_agent.clone())
            .timeout(cfg.timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| CrawlerError::Config(format!("gagal init reqwest client: {e}")))?;

        Ok(Self {
            http,
            cfg: Arc::new(cfg),
            cancel,
            last_req: Arc::new(Mutex::new(HashMap::new())),
            robots_cache: Arc::new(Mutex::new(HashMap::new())),
            circuits: Arc::new(Mutex::new(HashMap::new())),
            traffic: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Count `host` as just visited: another process may have used it until now, so the first request waits its turn.
    pub async fn assume_just_visited(&self, host: &str) {
        self.last_req.lock().await.insert(host.to_string(), Instant::now());
    }

    pub async fn traffic(&self, host: &str) -> HostTraffic {
        self.traffic.lock().await.get(host).copied().unwrap_or_default()
    }

    async fn count_request(&self, host: &str) {
        self.traffic.lock().await.entry(host.to_string()).or_default().requests += 1;
        metrics::counter!("crawler_http_requests_total", "host" => host.to_string()).increment(1);
    }

    async fn count_failure(&self, host: &str) {
        self.traffic.lock().await.entry(host.to_string()).or_default().failed += 1;
        metrics::counter!("crawler_http_failures_total", "host" => host.to_string()).increment(1);
    }

    async fn throttle_host(&self, host: &str) -> Result<(), CrawlerError> {
        let delay_ms = self.cfg.delay_ms.max(min_host_delay_ms(host));
        if delay_ms == 0 {
            return Ok(());
        }
        let wait = {
            let mut map = self.last_req.lock().await;
            let now = Instant::now();
            let wait = map
                .get(host)
                .and_then(|last| Duration::from_millis(delay_ms).checked_sub(now.saturating_duration_since(*last)));
            map.insert(host.to_string(), now + wait.unwrap_or(Duration::ZERO));
            wait
        };
        if let Some(d) = wait {
            tokio::select! {
                _ = self.cancel.cancelled() => return Err(CrawlerError::Cancelled),
                _ = tokio::time::sleep(d) => {}
            }
        }
        Ok(())
    }

    async fn get_robots_policy(&self, url: &Url) -> Result<RobotsPolicy, CrawlerError> {
        if !self.cfg.respect_robots_txt {
            return Ok(RobotsPolicy::default());
        }
        let origin = url.origin().ascii_serialization();
        {
            let cache = self.robots_cache.lock().await;
            if let Some((fetched_at, policy)) = cache.get(&origin)
                && fetched_at.elapsed() < ROBOTS_CACHE_TTL
            {
                return Ok(policy.clone());
            }
        }
        let robots_url = format!("{origin}/robots.txt");
        let parsed_robots = validate_outbound_url(&robots_url, self.cfg.allow_private_for_test)?;
        let host = parsed_robots.host_str().unwrap_or("").to_string();
        self.throttle_host(&host).await?;
        self.count_request(&host).await;
        let resp = self
            .http
            .get(parsed_robots)
            .send()
            .await
            .map_err(|e| CrawlerError::TransientFetch(self.redact_secrets(&format!("robots.txt {origin}: {e}"))))?;
        let status = resp.status().as_u16();
        if status >= 500 || status == 429 {
            return Err(CrawlerError::TransientFetch(format!(
                "robots.txt {origin} HTTP {status}"
            )));
        }
        let policy = if status == 200 {
            let body = resp.text().await.unwrap_or_default();
            parse_robots(&body, &self.cfg.user_agent)
        } else {
            RobotsPolicy::default()
        };
        self.robots_cache
            .lock()
            .await
            .insert(origin, (Instant::now(), policy.clone()));
        Ok(policy)
    }

    /// `GET` with query `params`, or `POST` of `form` when there is one. A form is only used for read-only query
    /// endpoints, so it is retried like a `GET`.
    async fn send(
        &self,
        raw_url: &str,
        params: &[(&str, String)],
        form: Option<&[(&str, String)]>,
        kind: RequestKind,
        options: SendOptions<'_>,
    ) -> Result<reqwest::Response, CrawlerError> {
        let mut url = validate_outbound_url(raw_url, self.cfg.allow_private_for_test)?;
        if !params.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (k, v) in params {
                pairs.append_pair(k, v);
            }
        }
        let host = url.host_str().unwrap_or("").to_string();
        if options.session.is_some_and(|s| s.host != host) {
            return Err(CrawlerError::Config(format!("sesi milik host lain tidak dikirim ke {host}")));
        }

        {
            let mut circuits = self.circuits.lock().await;
            circuits
                .entry(host.clone())
                .or_insert_with(CircuitState::new)
                .check(&host)?;
        }

        let policy = if kind == RequestKind::JsonApi && self.cfg.api_hosts_skip_robots.contains(&host) {
            RobotsPolicy::default()
        } else {
            self.get_robots_policy(&url).await?
        };
        let path_and_query = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        };
        if !policy.is_allowed(&path_and_query) {
            return Err(CrawlerError::RobotsDisallowed(
                self.redact_secrets(url.as_str()),
            ));
        }

        let attempts = if options.exchange { 1 } else { self.cfg.max_attempts.max(1) };
        for attempt in 1..=attempts {
            if self.cancel.is_cancelled() {
                return Err(CrawlerError::Cancelled);
            }
            self.throttle_host(&host).await?;
            self.count_request(&host).await;
            let mut request = match form {
                Some(form) => self.http.post(url.clone()).form(form),
                None => self.http.get(url.clone()),
            };
            if let Some(token) = self.cfg.bearer_tokens.get(&host).filter(|_| url.scheme() == "https") {
                request = request.bearer_auth(token.expose());
            }
            if let Some(timeout) = options.timeout {
                request = request.timeout(timeout);
            }
            if let Some(session) = options.session {
                let mut value = reqwest::header::HeaderValue::from_str(&session.cookies)
                    .map_err(|_| CrawlerError::SessionRejected("cookie sesi tidak sah".into()))?;
                value.set_sensitive(true);
                request = request.header(reqwest::header::COOKIE, value);
            }
            match request.send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    if status >= 400 || is_antibot_challenge(&resp) {
                        self.count_failure(&host).await;
                    }
                    if is_antibot_challenge(&resp) {
                        return Err(CrawlerError::AntiBotChallenge(format!(
                            "HTTP {status} dari {}",
                            self.redact_secrets(url.as_str())
                        )));
                    }
                    if options.exchange {
                        return Ok(resp);
                    }
                    if status == 429 || status >= 500 {
                        let retry_after = resp
                            .headers()
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok())
                            .and_then(|s| s.trim().parse::<u64>().ok())
                            .map(|s| Duration::from_secs(s.min(60)));
                        self.circuits
                            .lock()
                            .await
                            .entry(host.clone())
                            .or_insert_with(CircuitState::new)
                            .record_failure(self.cfg.circuit_open_duration);
                        let msg = format!(
                            "HTTP {status} dari {}",
                            self.redact_secrets(url.as_str())
                        );
                        if attempt >= attempts {
                            return Err(CrawlerError::TransientFetch(msg));
                        }
                        let jitter_ms = rand::rng().random_range(50..=350);
                        let backoff = retry_after.unwrap_or_else(|| {
                            Duration::from_secs((1u64 << (attempt - 1).min(5)).min(30))
                                + Duration::from_millis(jitter_ms)
                        });
                        tokio::select! {
                            _ = self.cancel.cancelled() => return Err(CrawlerError::Cancelled),
                            _ = tokio::time::sleep(backoff) => {}
                        }
                        continue;
                    }
                    self.circuits
                        .lock()
                        .await
                        .entry(host.clone())
                        .or_insert_with(CircuitState::new)
                        .record_success();
                    if resp.status().is_redirection() || status >= 400 {
                        if options.session.is_some() && (resp.status().is_redirection() || status == 401) {
                            return Err(CrawlerError::SessionRejected(format!(
                                "HTTP {status} dari {}",
                                self.redact_secrets(url.as_str())
                            )));
                        }
                        // Redirects are not followed (SSRF guard), so name the new address instead.
                        let moved_to = resp
                            .headers()
                            .get("location")
                            .and_then(|v| v.to_str().ok())
                            .map(|l| format!(" (dialihkan ke {})", self.redact_secrets(l)))
                            .unwrap_or_default();
                        let refused = matches!(status, 400 | 401 | 403 | 422);
                        if refused && asks_for_captcha(&resp.text().await.unwrap_or_default()) {
                            return Err(CrawlerError::AntiBotChallenge(format!(
                                "{BLOCKED_CAPTCHA}: HTTP {status} dari {} meminta CAPTCHA",
                                self.redact_secrets(url.as_str())
                            )));
                        }
                        return Err(CrawlerError::HttpFetch(format!(
                            "HTTP {status} dari {}{moved_to}",
                            self.redact_secrets(url.as_str())
                        )));
                    }
                    return Ok(resp);
                }
                Err(e) => {
                    self.count_failure(&host).await;
                    self.circuits
                        .lock()
                        .await
                        .entry(host.clone())
                        .or_insert_with(CircuitState::new)
                        .record_failure(self.cfg.circuit_open_duration);
                    let safe_err = self.redact_secrets(&e.to_string());
                    if attempt >= attempts {
                        return Err(CrawlerError::TransientFetch(format!(
                            "gagal HTTP ke {}: {safe_err}",
                            self.redact_secrets(raw_url)
                        )));
                    }
                    let jitter_ms = rand::rng().random_range(50..=350);
                    let backoff = Duration::from_secs((1u64 << (attempt - 1).min(5)).min(30))
                        + Duration::from_millis(jitter_ms);
                    tokio::select! {
                        _ = self.cancel.cancelled() => return Err(CrawlerError::Cancelled),
                        _ = tokio::time::sleep(backoff) => {}
                    }
                }
            }
        }
        Err(CrawlerError::TransientFetch(format!(
            "retry habis untuk {}",
            self.redact_secrets(raw_url)
        )))
    }
}

impl PoliteHttpClient {
    async fn read_json(&self, url: &str, resp: reqwest::Response) -> Result<Value, CrawlerError> {
        let content_type =
            resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("tanpa tipe").to_string();
        let text = resp
            .text()
            .await
            .map_err(|e| CrawlerError::HttpFetch(self.redact_secrets(&e.to_string())))?;
        let captcha = || {
            CrawlerError::AntiBotChallenge(
                self.redact_secrets(&format!("{BLOCKED_CAPTCHA}: {url} meminta CAPTCHA, bukan mengirim data")),
            )
        };
        let parsed: Result<Value, _> = serde_json::from_str(&text);
        match &parsed {
            Ok(value) if json_asks_for_captcha(value) => return Err(captcha()),
            Err(_) if asks_for_captcha(&text) => return Err(captcha()),
            _ => {}
        }
        parsed.map_err(|_| {
            // The start of the body tells a changed page from a maintenance notice or a login form.
            let start: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
            CrawlerError::SchemaValidation(self.redact_secrets(&format!(
                "respons bukan JSON sah dari {url} ({content_type}), awal isi: {start}"
            )))
        })
    }
}

#[async_trait]
impl HttpTransport for PoliteHttpClient {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError> {
        let resp = self.send(url, params, None, RequestKind::JsonApi, SendOptions::default()).await?;
        self.read_json(url, resp).await
    }

    async fn post_form_json(&self, url: &str, form: &[(&str, String)]) -> Result<Value, CrawlerError> {
        let resp = self.send(url, &[], Some(form), RequestKind::JsonApi, SendOptions::default()).await?;
        self.read_json(url, resp).await
    }

    async fn get_text(&self, url: &str, params: &[(&str, String)]) -> Result<String, CrawlerError> {
        let resp = self.send(url, params, None, RequestKind::Page, SendOptions::default()).await?;
        resp.text()
            .await
            .map_err(|e| CrawlerError::HttpFetch(self.redact_secrets(&e.to_string())))
    }

    async fn open_session(&self, url: &str) -> Result<HttpSession, CrawlerError> {
        let options = SendOptions { exchange: true, ..SendOptions::default() };
        let resp = self.send(url, &[], None, RequestKind::Page, options).await?;
        let status = resp.status();
        let to_login = resp
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|l| l.to_ascii_lowercase().contains("signin"));
        let host = resp.url().host_str().unwrap_or_default().to_string();
        let cookies = cookies_of(&resp);
        if (status.is_success() || status.is_redirection()) && !to_login && !cookies.is_empty() {
            return Ok(HttpSession { host, cookies });
        }
        if asks_for_captcha(&resp.text().await.unwrap_or_default()) {
            return Err(CrawlerError::AntiBotChallenge(format!("{BLOCKED_CAPTCHA}: {host} meminta CAPTCHA")));
        }
        Err(CrawlerError::SessionRejected(format!("{host} tidak memberi sesi (HTTP {})", status.as_u16())))
    }

    async fn get_text_in_session(
        &self,
        session: &HttpSession,
        url: &str,
        params: &[(&str, String)],
        timeout: Duration,
    ) -> Result<String, CrawlerError> {
        let options = SendOptions { session: Some(session), timeout: Some(timeout), exchange: false };
        let resp = self.send(url, params, None, RequestKind::Page, options).await?;
        let is_page = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|t| t.to_ascii_lowercase().contains("html"));
        let text =
            resp.text().await.map_err(|e| CrawlerError::TransientFetch(self.redact_secrets(&e.to_string())))?;
        if is_page && asks_for_captcha(&text) {
            return Err(CrawlerError::AntiBotChallenge(
                self.redact_secrets(&format!("{BLOCKED_CAPTCHA}: {url} meminta CAPTCHA, bukan mengirim data")),
            ));
        }
        Ok(text)
    }

    fn redact_secrets(&self, text: &str) -> String {
        redact_secrets(text, &self.cfg.secrets)
    }
}

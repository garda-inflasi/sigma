//! Internal HTTP client for `mlv2` (`ML_SERVICE_URL` `:8000` & `ML_CONTROL_URL` `:8092/run`)
//! with `RequestDeadline` propagation and an isolated circuit breaker (`503` when ML is down),
//! plus the crawler control plane (`CRAWLER_CONTROL_URL` `:8091`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use serde_json::Value;
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
struct Breaker {
    failures: u32,
    opened_at: Option<Instant>,
}

/// Why a worker control plane did not start a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkerRunError {
    /// `409`: a run is already in progress.
    Busy,
    /// `422`: the worker refused this request and says why.
    Rejected(String),
    Unavailable(String),
}

/// Why a call to the ML service gave no result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MlCallError {
    /// Unreachable, too slow, failing, or paused by the circuit breaker.
    #[error("layanan ML tidak terjangkau: {0}")]
    Unavailable(String),
    /// The service is healthy but refused this request (4xx).
    #[error("layanan ML menolak permintaan: {0}")]
    Rejected(String),
}

const DEFAULT_CRAWLER_URL: &str = "http://crawler:8091";

#[derive(Debug, Clone)]
pub struct MlServiceClient {
    pub service_url: String,
    pub control_url: String,
    pub crawler_url: String,
    http: reqwest::Client,
    breaker: Arc<Mutex<Breaker>>,
    failure_threshold: u32,
    reset_after: Duration,
}

impl MlServiceClient {
    pub fn from_env() -> Option<Self> {
        let service_url = std::env::var("ML_SERVICE_URL")
            .ok()
            .map(|s| s.trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())?;
        let control_url = std::env::var("ML_CONTROL_URL")
            .ok()
            .map(|s| s.trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "http://mlv2:8092".into());
        let client = Self::new(service_url, control_url);
        Some(match std::env::var("CRAWLER_CONTROL_URL") {
            Ok(url) if !url.trim().is_empty() => client.with_crawler_url(&url),
            _ => client,
        })
    }

    #[must_use]
    pub fn with_crawler_url(mut self, url: &str) -> Self {
        self.crawler_url = url.trim().trim_end_matches('/').to_string();
        self
    }

    pub fn new(service_url: String, control_url: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest ml client");
        Self {
            service_url,
            control_url,
            crawler_url: DEFAULT_CRAWLER_URL.into(),
            http,
            breaker: Arc::new(Mutex::new(Breaker {
                failures: 0,
                opened_at: None,
            })),
            failure_threshold: 5,
            reset_after: Duration::from_secs(30),
        }
    }

    pub async fn is_open(&self) -> bool {
        let b = self.breaker.lock().await;
        b.failures >= self.failure_threshold
            && b.opened_at.is_some_and(|t| t.elapsed() < self.reset_after)
    }

    async fn record_ok(&self) {
        let mut b = self.breaker.lock().await;
        b.failures = 0;
        b.opened_at = None;
    }

    async fn record_err(&self) {
        let mut b = self.breaker.lock().await;
        b.failures += 1;
        if b.failures >= self.failure_threshold {
            b.opened_at = Some(Instant::now());
        }
    }

    /// Version reported by `GET /health` of the inference service; `None` when it does not answer.
    pub async fn health(&self) -> Option<String> {
        let resp = self
            .http
            .get(format!("{}/health", self.service_url))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let body = resp.json::<Value>().await.ok()?;
        Some(body["versi"].as_str().unwrap_or_default().to_string())
    }

    /// `GET {base}/status` of a worker control plane; `None` when it is unreachable.
    pub async fn worker_status(&self, base: &str) -> Option<Value> {
        let resp = self
            .http
            .get(format!("{base}/status"))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        resp.json::<Value>().await.ok().filter(Value::is_object)
    }

    /// `POST {base}/run` of a worker control plane. Deliberately outside the inference circuit breaker: a busy
    /// or stopped worker says nothing about the health of the inference service.
    pub async fn worker_run(&self, base: &str, body: &Value) -> Result<Value, WorkerRunError> {
        let resp = self
            .http
            .post(format!("{base}/run"))
            .json(body)
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .map_err(|e| WorkerRunError::Unavailable(e.to_string()))?;
        match resp.status() {
            http::StatusCode::CONFLICT => Err(WorkerRunError::Busy),
            http::StatusCode::UNPROCESSABLE_ENTITY => {
                let body: Value = resp.json().await.unwrap_or(Value::Null);
                let pesan = body.get("pesan").and_then(Value::as_str).unwrap_or("permintaan ditolak worker");
                Err(WorkerRunError::Rejected(pesan.chars().take(300).collect()))
            }
            st if st.is_success() => Ok(resp.json().await.unwrap_or(Value::Null)),
            st => Err(WorkerRunError::Unavailable(format!("HTTP {st}"))),
        }
    }

    /// Forward POST request to `mlv2` with absolute `x-deadline-unix-ms` propagation
    /// and isolated circuit-breaker protection. A refused request does not trip the breaker.
    pub async fn trigger_post(
        &self,
        use_control: bool,
        path: &str,
        body: &Value,
        budget: Duration,
    ) -> Result<Value, MlCallError> {
        if self.is_open().await {
            return Err(MlCallError::Unavailable("circuit breaker terbuka (degraded 503)".into()));
        }
        let base = if use_control {
            &self.control_url
        } else {
            &self.service_url
        };
        let deadline_ms = Utc::now().timestamp_millis() + budget.as_millis() as i64;
        let timeout = budget.clamp(Duration::from_millis(500), Duration::from_secs(15));
        let sent = self
            .http
            .post(format!("{base}{path}"))
            .header("x-deadline-unix-ms", deadline_ms.to_string())
            .timeout(timeout)
            .json(body)
            .send()
            .await;

        match sent {
            Ok(resp) if resp.status().is_success() => {
                self.record_ok().await;
                Ok(resp
                    .json::<Value>()
                    .await
                    .unwrap_or_else(|_| serde_json::json!({ "status": "accepted" })))
            }
            Ok(resp) if resp.status().is_client_error() => {
                self.record_ok().await;
                let status = resp.status();
                let reason = resp.json::<Value>().await.ok().and_then(|v| v["error"].as_str().map(str::to_string));
                Err(MlCallError::Rejected(reason.unwrap_or_else(|| format!("HTTP {status}"))))
            }
            Ok(resp) => {
                self.record_err().await;
                Err(MlCallError::Unavailable(format!("HTTP {}", resp.status())))
            }
            Err(e) => {
                self.record_err().await;
                Err(MlCallError::Unavailable(e.to_string()))
            }
        }
    }
}

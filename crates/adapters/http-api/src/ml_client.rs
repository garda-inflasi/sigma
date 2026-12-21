//! Internal HTTP client for `mlv2` (`ML_SERVICE_URL` `:8000` & `ML_CONTROL_URL` `:8092/run`)
//! with `RequestDeadline` propagation and an isolated circuit breaker (`503` when ML is down).

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use kernel::KernelError;
use serde_json::Value;
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
struct Breaker {
    failures: u32,
    opened_at: Option<Instant>,
}

#[derive(Debug, Clone)]
pub struct MlServiceClient {
    pub service_url: String,
    pub control_url: String,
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
        Some(Self::new(service_url, control_url))
    }

    pub fn new(service_url: String, control_url: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest ml client");
        Self {
            service_url,
            control_url,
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

    /// Forward POST request to `mlv2` with absolute `x-deadline-unix-ms` propagation
    /// and isolated circuit-breaker protection.
    pub async fn trigger_post(
        &self,
        use_control: bool,
        path: &str,
        body: &Value,
        budget: Duration,
    ) -> Result<Value, KernelError> {
        if self.is_open().await {
            return Err(KernelError::Internal(
                "circuit breaker layanan ML terbuka (degraded 503)".into(),
            ));
        }
        let base = if use_control {
            &self.control_url
        } else {
            &self.service_url
        };
        let url = format!("{base}{path}");
        let deadline_ms = Utc::now().timestamp_millis() + budget.as_millis() as i64;
        let timeout = budget.clamp(Duration::from_millis(500), Duration::from_secs(15));

        match self
            .http
            .post(&url)
            .header("x-deadline-unix-ms", deadline_ms.to_string())
            .timeout(timeout)
            .json(body)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                self.record_ok().await;
                Ok(resp
                    .json::<Value>()
                    .await
                    .unwrap_or_else(|_| serde_json::json!({ "status": "accepted" })))
            }
            Ok(resp) => {
                self.record_err().await;
                Err(KernelError::Internal(format!(
                    "layanan ML mengembalikan HTTP {}",
                    resp.status()
                )))
            }
            Err(e) => {
                self.record_err().await;
                Err(KernelError::Internal(format!(
                    "layanan ML tidak terjangkau: {e}"
                )))
            }
        }
    }
}

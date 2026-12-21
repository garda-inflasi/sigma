//! Dedicated internal ops HTTP server (`:9093`) serving `/healthz`, `/readyz`, and `/metrics`.
//!
//! Kept separate from application ports (`:8000` inference, `:8092` control plane) so Prometheus
//! metrics and probes are never exposed to public traffic.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use chrono::Utc;
use metrics_exporter_prometheus::PrometheusHandle;
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Component readiness snapshot shared between runtime tasks and ops probes.
#[derive(Debug, Clone)]
pub struct ReadinessState {
    pub mode: String,
    pub shutting_down: Arc<AtomicBool>,
    pub postgres_ok: Arc<AtomicBool>,
    pub redis_ok: Arc<AtomicBool>,
    pub s3_ok: Arc<AtomicBool>,
    /// When `false` (e.g. stateless `inference` mode or M0 skeleton), infra checks report `skipped`.
    pub require_infra: bool,
}

impl ReadinessState {
    pub fn new(mode: impl Into<String>, require_infra: bool) -> Self {
        Self {
            mode: mode.into(),
            shutting_down: Arc::new(AtomicBool::new(false)),
            postgres_ok: Arc::new(AtomicBool::new(true)),
            redis_ok: Arc::new(AtomicBool::new(true)),
            s3_ok: Arc::new(AtomicBool::new(true)),
            require_infra,
        }
    }

    pub fn evaluate(&self) -> (StatusCode, ReadyPayload) {
        if self.shutting_down.load(Ordering::Acquire) {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                ReadyPayload {
                    status: "not_ready".into(),
                    mode: self.mode.clone(),
                    version: ml_domain::VERSION.into(),
                    time: Utc::now().to_rfc3339(),
                    checks: BTreeMap::from([("lifecycle".into(), "shutting_down".into())]),
                },
            );
        }

        if !self.require_infra {
            return (
                StatusCode::OK,
                ReadyPayload {
                    status: "ok".into(),
                    mode: self.mode.clone(),
                    version: ml_domain::VERSION.into(),
                    time: Utc::now().to_rfc3339(),
                    checks: BTreeMap::new(),
                },
            );
        }

        let pg = self.postgres_ok.load(Ordering::Acquire);
        let redis = self.redis_ok.load(Ordering::Acquire);
        let s3 = self.s3_ok.load(Ordering::Acquire);

        let checks = BTreeMap::from([
            ("postgres".into(), if pg { "ok" } else { "down" }.into()),
            ("redis".into(), if redis { "ok" } else { "degraded" }.into()),
            ("s3".into(), if s3 { "ok" } else { "down" }.into()),
        ]);

        // Redis outage degrades gracefully; PostgreSQL or S3 outage blocks readiness.
        let (code, status) = if !pg || !s3 {
            (StatusCode::SERVICE_UNAVAILABLE, "not_ready")
        } else if !redis {
            (StatusCode::OK, "degraded")
        } else {
            (StatusCode::OK, "ok")
        };

        (
            code,
            ReadyPayload {
                status: status.into(),
                mode: self.mode.clone(),
                version: ml_domain::VERSION.into(),
                time: Utc::now().to_rfc3339(),
                checks,
            },
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadyPayload {
    pub status: String,
    pub mode: String,
    pub version: String,
    pub time: String,
    pub checks: BTreeMap<String, String>,
}

#[derive(Clone)]
struct OpsAppState {
    readiness: ReadinessState,
    metrics: Option<PrometheusHandle>,
}

/// Build the Axum router for the internal ops server.
pub fn build_ops_router(readiness: ReadinessState, metrics: Option<PrometheusHandle>) -> Router {
    let state = OpsAppState { readiness, metrics };
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics_handler))
        .with_state(state)
}

async fn healthz(State(state): State<OpsAppState>) -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "mode": state.readiness.mode,
        "version": ml_domain::VERSION,
        "time": Utc::now().to_rfc3339(),
    }))
}

async fn readyz(State(state): State<OpsAppState>) -> impl IntoResponse {
    let (code, payload) = state.readiness.evaluate();
    (code, Json(payload))
}

async fn metrics_handler(State(state): State<OpsAppState>) -> impl IntoResponse {
    match state.metrics {
        Some(handle) => (
            StatusCode::OK,
            [(
                axum::http::header::CONTENT_TYPE,
                "text/plain; version=0.0.4; charset=utf-8",
            )],
            handle.render(),
        )
            .into_response(),
        None => (StatusCode::OK, "# metrics recorder not initialized\n").into_response(),
    }
}

/// Bind and serve the ops HTTP server until the shutdown future resolves.
pub async fn serve_ops(
    addr: SocketAddr,
    readiness: ReadinessState,
    metrics: Option<PrometheusHandle>,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), String> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("gagal bind ops port {addr}: {e}"))?;
    tracing::info!(%addr, "ops server aktif (/healthz, /readyz, /metrics)");
    axum::serve(listener, build_ops_router(readiness, metrics))
        .with_graceful_shutdown(shutdown)
        .await
        .map_err(|e| format!("ops server berhenti dengan galat: {e}"))
}

/// Perform a lightweight local HTTP/1.1 GET probe against `/readyz` for Docker/K8s `HEALTHCHECK`.
pub async fn run_healthcheck(addr: SocketAddr) -> Result<(), String> {
    let target = if addr.ip().is_unspecified() {
        SocketAddr::new(
            if addr.is_ipv6() {
                std::net::IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
            } else {
                std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
            },
            addr.port(),
        )
    } else {
        addr
    };

    let mut stream = tokio::time::timeout(std::time::Duration::from_secs(3), TcpStream::connect(target))
        .await
        .map_err(|_| format!("timeout terhubung ke {target}"))?
        .map_err(|e| format!("gagal terhubung ke {target}: {e}"))?;

    let req = format!(
        "GET /readyz HTTP/1.1\r\nHost: localhost:{}\r\nConnection: close\r\n\r\n",
        target.port()
    );
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| format!("gagal mengirim request probe: {e}"))?;

    let mut buf = vec![0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("gagal membaca respons probe: {e}"))?;
    let response = String::from_utf8_lossy(&buf[..n]);
    let status_line = response.lines().next().unwrap_or("");
    if status_line.contains(" 200 ") {
        Ok(())
    } else {
        Err(format!("probe /readyz gagal: {status_line}"))
    }
}

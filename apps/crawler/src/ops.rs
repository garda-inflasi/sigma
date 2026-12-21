//! Dedicated internal ops HTTP server (`:9094`) serving `/healthz`, `/readyz`, and `/metrics`.
//!
//! Replaces `/tmp/garda_crawler_detak` heartbeat file so container runs cleanly with `read_only: true`.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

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
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct ReadinessState {
    pub shutting_down: Arc<AtomicBool>,
    pub postgres_ok: Arc<AtomicBool>,
    pub storage_ok: Arc<AtomicBool>,
}

impl Default for ReadinessState {
    fn default() -> Self {
        Self::new()
    }
}

impl ReadinessState {
    pub fn new() -> Self {
        Self {
            shutting_down: Arc::new(AtomicBool::new(false)),
            postgres_ok: Arc::new(AtomicBool::new(true)),
            storage_ok: Arc::new(AtomicBool::new(true)),
        }
    }

    pub fn evaluate(&self) -> (StatusCode, ReadyPayload) {
        if self.shutting_down.load(Ordering::Acquire) {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                ReadyPayload {
                    status: "not_ready".into(),
                    service: "crawler".into(),
                    version: env!("CARGO_PKG_VERSION").into(),
                    time: Utc::now().to_rfc3339(),
                    checks: BTreeMap::from([("lifecycle".into(), "shutting_down".into())]),
                },
            );
        }
        let pg = self.postgres_ok.load(Ordering::Acquire);
        let st = self.storage_ok.load(Ordering::Acquire);
        let checks = BTreeMap::from([
            ("postgres".into(), if pg { "ok" } else { "degraded" }.into()),
            ("storage".into(), if st { "ok" } else { "down" }.into()),
        ]);
        let (code, status) = if !st {
            (StatusCode::SERVICE_UNAVAILABLE, "not_ready")
        } else if !pg {
            (StatusCode::OK, "degraded")
        } else {
            (StatusCode::OK, "ok")
        };
        (
            code,
            ReadyPayload {
                status: status.into(),
                service: "crawler".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                time: Utc::now().to_rfc3339(),
                checks,
            },
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadyPayload {
    pub status: String,
    pub service: String,
    pub version: String,
    pub time: String,
    pub checks: BTreeMap<String, String>,
}

#[derive(Clone)]
struct OpsAppState {
    readiness: ReadinessState,
    metrics: Option<PrometheusHandle>,
}

pub fn build_ops_router(readiness: ReadinessState, metrics: Option<PrometheusHandle>) -> Router {
    let state = OpsAppState { readiness, metrics };
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics_handler))
        .with_state(state)
}

async fn healthz() -> impl IntoResponse {
    Json(serde_json::json!({
        "status": "ok",
        "service": "crawler",
        "version": env!("CARGO_PKG_VERSION"),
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

pub async fn serve_ops(
    addr: SocketAddr,
    readiness: ReadinessState,
    metrics: Option<PrometheusHandle>,
    cancel: CancellationToken,
) -> Result<(), String> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("gagal bind ops port {addr}: {e}"))?;
    tracing::info!(%addr, "crawler ops server aktif (/healthz, /readyz, /metrics)");
    axum::serve(listener, build_ops_router(readiness, metrics))
        .with_graceful_shutdown(async move {
            cancel.cancelled().await;
        })
        .await
        .map_err(|e| format!("crawler ops server berhenti dengan galat: {e}"))
}

/// Lightweight TCP probe against local `/readyz` for Docker `HEALTHCHECK` (no `curl`/`wget`).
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
    let mut stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(target))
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
        .map_err(|e| format!("gagal kirim probe: {e}"))?;
    let mut buf = vec![0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("gagal baca respons probe: {e}"))?;
    let resp = String::from_utf8_lossy(&buf[..n]);
    let status = resp.lines().next().unwrap_or("");
    if status.contains(" 200 ") {
        Ok(())
    } else {
        Err(format!("probe /readyz gagal: {status}"))
    }
}

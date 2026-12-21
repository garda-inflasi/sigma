//! Stateless inference API server wiring (`:8000` — `/health`, `/train`, `/predict`).

use std::net::SocketAddr;

use ml_http::inference::build_inference_router;
use tokio::net::TcpListener;

use crate::config::MlConfig;

pub async fn run_inference_server(cfg: &MlConfig) -> Result<(), String> {
    let addr: SocketAddr = cfg.inference_addr;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("gagal bind inference port {addr}: {e}"))?;
    tracing::info!(
        %addr,
        version = ml_domain::VERSION,
        "mlv2 inference server aktif (/health, /train, /predict, /refresh, /evaluate)"
    );
    axum::serve(listener, build_inference_router())
        .with_graceful_shutdown(wait_for_shutdown_signal())
        .await
        .map_err(|e| format!("inference server berhenti dengan galat: {e}"))
}

pub async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

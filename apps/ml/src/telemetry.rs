//! Structured JSON logging and Prometheus metrics recorder initialization.

use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use tracing_subscriber::EnvFilter;

/// Initialize structured JSON tracing subscriber (idempotent across tests).
pub fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_current_span(true)
        .with_span_list(false)
        .try_init();
}

/// Install the global Prometheus metrics recorder and return a render handle for `/metrics`.
pub fn init_metrics() -> Result<PrometheusHandle, String> {
    let handle = PrometheusBuilder::new()
        .install_recorder()
        .map_err(|e| format!("gagal memasang Prometheus recorder: {e}"))?;
    metrics::gauge!("mlv2_build_info", "version" => ml_domain::VERSION).set(1.0);
    Ok(handle)
}

//! Internal control plane server wiring (`:8092` — `/health`, `/status`, `/run`).
//! Directly invokes the live zero-MongoDB `mlv2 worker` cycle runner (`run_cycle_once`).

use std::net::SocketAddr;
use std::sync::Arc;

use ml_http::control::{CycleExecutor, PipelineControlState, build_control_router};
use serde_json::json;
use tokio::net::TcpListener;

use crate::config::MlConfig;
use crate::inference::wait_for_shutdown_signal;
use crate::worker::{WorkerOptions, run_cycle_once};

pub fn build_control_state(cfg: MlConfig, opts: WorkerOptions) -> PipelineControlState {
    let executor: CycleExecutor = Arc::new(move |progress| {
        let cfg = cfg.clone();
        let opts = opts.clone();
        Box::pin(async move {
            progress("MEMULAI", 10, "Menjalankan siklus mlv2 (PG + Redis + S3/R2, tanpa MongoDB)...", None);
            match run_cycle_once(&cfg, &opts).await {
                Ok(outputs) => {
                    progress("SELESAI", 100, "Siklus mlv2 selesai & dipromosikan atomik.", Some(outputs.summary.cycle_id.as_str()));
                    Ok(json!({
                        "status": "BERHASIL",
                        "cycle_id": outputs.summary.cycle_id,
                        "jumlah_prediksi": outputs.forecasts.len(),
                        "jumlah_ews": outputs.ews_signals.len(),
                    }))
                }
                Err(err) => {
                    progress("GAGAL", 100, &format!("Siklus mlv2 gagal: {err}"), None);
                    Err(err)
                }
            }
        })
    });
    PipelineControlState::new(executor)
}

pub async fn run_control_server(cfg: &MlConfig) -> Result<(), String> {
    let addr: SocketAddr = cfg.control_addr;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("gagal bind control port {addr}: {e}"))?;

    let state = build_control_state(
        cfg.clone(),
        WorkerOptions {
            mode: crate::worker::RunMode::Live,
            once: true,
            seed_shadow: false,
            shadow_prefix: None,
            raw_key: None,
        },
    );
    tracing::info!(
        %addr,
        version = ml_domain::VERSION,
        "mlv2 control plane aktif (/health, /status, /run)"
    );
    axum::serve(listener, build_control_router(state))
        .with_graceful_shutdown(wait_for_shutdown_signal())
        .await
        .map_err(|e| format!("control plane berhenti dengan galat: {e}"))
}

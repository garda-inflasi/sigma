//! Internal control plane server wiring (`:8092` — `/health`, `/status`, `/run`).
//! The hourly scheduler, the crawler, and the admin button all start cycles through this executor.

use std::net::SocketAddr;
use std::sync::Arc;

use ml_http::control::{
    CycleExecutor, CycleRequest, PipelineControlState, STATUS_SKIPPED, build_control_router,
};
use serde_json::json;
use tokio::net::TcpListener;

use crate::config::MlConfig;
use crate::inference::wait_for_shutdown_signal;
use crate::riwayat::run_cycle_logged;
use crate::worker::{CycleRun, WorkerOptions};

fn describe_trigger(request: &CycleRequest) -> String {
    match (&request.sumber, &request.dataset) {
        (Some(sumber), Some(dataset)) => format!("dipicu data baru {sumber}/{dataset}"),
        (Some(sumber), None) => format!("dipicu data baru {sumber}"),
        _ => "mencari data raw terbaru di crawl_runs".into(),
    }
}

pub fn build_control_state(cfg: MlConfig, opts: WorkerOptions) -> PipelineControlState {
    let executor: CycleExecutor = Arc::new(move |progress, request| {
        let cfg = cfg.clone();
        let mut opts = opts.clone();
        Box::pin(async move {
            progress("MEMULAI", 10, &format!("Menjalankan siklus ML ({})...", describe_trigger(&request)), None);
            opts.only_new_prices = request.terjadwal || request.sumber.is_some();
            if request.raw_key.is_some() {
                opts.raw_key = request.raw_key.clone();
            }
            match run_cycle_logged(&cfg, &opts, &request).await {
                Ok(CycleRun::Completed(outputs)) => {
                    let cycle_id = outputs.summary.cycle_id.as_str();
                    progress("SELESAI", 100, &outputs.summary.message, Some(cycle_id));
                    Ok(json!({
                        "status": "BERHASIL",
                        "cycle_id": cycle_id,
                        "jumlah_prediksi": outputs.forecasts.len(),
                        "jumlah_ews": outputs.ews_signals.len(),
                        "pemicu": { "sumber": request.sumber, "dataset": request.dataset, "run_id": request.run_id },
                    }))
                }
                Ok(CycleRun::Skipped { reason }) => {
                    tracing::info!(%reason, "siklus ML dilewati");
                    Ok(json!({ "status": STATUS_SKIPPED, "pesan": reason }))
                }
                Err(err) => {
                    tracing::error!(error = %err, "siklus ML gagal");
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
            only_new_prices: false,
        },
    );
    tracing::info!(
        %addr,
        version = ml_domain::VERSION,
        "control plane ML aktif (/health, /status, /run)"
    );
    axum::serve(listener, build_control_router(state))
        .with_graceful_shutdown(wait_for_shutdown_signal())
        .await
        .map_err(|e| format!("control plane berhenti dengan galat: {e}"))
}

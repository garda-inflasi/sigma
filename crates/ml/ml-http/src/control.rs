//! Internal HTTP control plane (`:8092`) with thread-safe live progress & anti-double-run guard.
//!
//! Full contract parity with `apps/ml/src/garda_ml/orchestration/control_server.py`.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::Serialize;
use serde_json::{Value, json};

pub const MAX_LOG_ENTRIES: usize = 60;

/// Progress callback invoked by background cycle executors.
pub type ProgressFn = Arc<dyn Fn(&str, i32, &str, Option<&str>) + Send + Sync>;

/// Async executor launched by `POST /run`.
pub type CycleExecutor =
    Arc<dyn Fn(ProgressFn) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send>> + Send + Sync>;

/// JSON snapshot returned by `GET /status` and `POST /run`.
#[derive(Debug, Clone, Serialize)]
pub struct ControlSnapshot {
    pub berjalan: bool,
    pub job_id: Option<String>,
    pub cycle_id: Option<String>,
    pub tahap: String,
    pub progress_pct: i32,
    pub mulai: Option<String>,
    pub selesai: Option<String>,
    pub durasi_ms: Option<u64>,
    pub logs: Vec<String>,
    pub hasil: Option<Value>,
    pub error: Option<String>,
    pub jadwal: Value,
}

impl Default for ControlSnapshot {
    fn default() -> Self {
        Self {
            berjalan: false,
            job_id: None,
            cycle_id: None,
            tahap: "SIAGA".into(),
            progress_pct: 0,
            mulai: None,
            selesai: None,
            durasi_ms: None,
            logs: Vec::new(),
            hasil: None,
            error: None,
            jadwal: json!({ "interval_jam": 1 }),
        }
    }
}

/// Thread-safe execution state & anti-double-run guard exposed on `:8092`.
#[derive(Clone)]
pub struct PipelineControlState {
    inner: Arc<Mutex<ControlSnapshot>>,
    executor: CycleExecutor,
}

impl std::fmt::Debug for PipelineControlState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PipelineControlState")
            .field("snapshot", &self.snapshot())
            .finish()
    }
}

impl PipelineControlState {
    pub fn new(executor: CycleExecutor) -> Self {
        Self {
            inner: Arc::new(Mutex::new(ControlSnapshot::default())),
            executor,
        }
    }

    pub fn snapshot(&self) -> ControlSnapshot {
        self.inner.lock().expect("control lock poisoned").clone()
    }

    pub fn record_progress(&self, stage: &str, pct: i32, message: &str, cycle_id: Option<&str>) {
        let mut s = self.inner.lock().expect("control lock poisoned");
        s.tahap = stage.into();
        s.progress_pct = pct.clamp(0, 100);
        if let Some(cid) = cycle_id {
            s.cycle_id = Some(cid.into());
        }
        let line = format!("[{} UTC] {message}", Utc::now().format("%H:%M:%S"));
        s.logs.push(line);
        if s.logs.len() > MAX_LOG_ENTRIES {
            let drop_n = s.logs.len() - MAX_LOG_ENTRIES;
            s.logs.drain(0..drop_n);
        }
    }

    /// Claim exclusive manual slot and spawn background execution.
    /// Returns `(true, snapshot)` when launched or `(false, snapshot)` when a run is already active.
    pub fn start(&self, custom_job_id: Option<String>) -> (bool, ControlSnapshot) {
        let jid = {
            let mut s = self.inner.lock().expect("control lock poisoned");
            if s.berjalan {
                return (false, s.clone());
            }
            let id = custom_job_id
                .unwrap_or_else(|| format!("MLP-{}", Utc::now().timestamp_millis()));
            s.berjalan = true;
            s.job_id = Some(id.clone());
            s.cycle_id = None;
            s.tahap = "ANTRIAN".into();
            s.progress_pct = 5;
            s.mulai = Some(Utc::now().to_rfc3339());
            s.selesai = None;
            s.durasi_ms = None;
            s.logs = vec![format!(
                "[{} UTC] Menyiapkan siklus training ML (raw Parquet -> Silver -> Gold -> PG/Redis/S3)...",
                Utc::now().format("%H:%M:%S")
            )];
            s.hasil = None;
            s.error = None;
            id
        };

        let me = self.clone();
        let exec = self.executor.clone();
        let _ = jid;
        tokio::spawn(async move {
            let t0 = Instant::now();
            let progress_cb: ProgressFn = Arc::new({
                let me = me.clone();
                move |stage, pct, msg, cid| me.record_progress(stage, pct, msg, cid)
            });
            match exec(progress_cb).await {
                Ok(result) => {
                    let cid = result.get("cycle_id").and_then(Value::as_str);
                    me.record_progress("SELESAI", 100, "Siklus selesai.", cid);
                    let mut s = me.inner.lock().expect("control lock poisoned");
                    s.berjalan = false;
                    s.selesai = Some(Utc::now().to_rfc3339());
                    s.durasi_ms = Some(t0.elapsed().as_millis() as u64);
                    s.hasil = Some(result);
                }
                Err(err) => {
                    me.record_progress("GAGAL", 100, &format!("Training gagal: {err}"), None);
                    let mut s = me.inner.lock().expect("control lock poisoned");
                    s.berjalan = false;
                    s.selesai = Some(Utc::now().to_rfc3339());
                    s.durasi_ms = Some(t0.elapsed().as_millis() as u64);
                    s.error = Some(err);
                }
            }
        });

        (true, self.snapshot())
    }
}

/// Build the Axum router for the internal control plane (`:8092`).
pub fn build_control_router(state: PipelineControlState) -> Router {
    Router::new()
        .route("/health", get(health_handler))
        .route("/status", get(status_handler))
        .route("/run", post(run_handler))
        .with_state(state)
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({ "ok": true }))
}

async fn status_handler(State(state): State<PipelineControlState>) -> impl IntoResponse {
    Json(state.snapshot())
}

async fn run_handler(State(state): State<PipelineControlState>) -> impl IntoResponse {
    let (started, snap) = state.start(None);
    if started {
        (StatusCode::ACCEPTED, Json(snap))
    } else {
        (StatusCode::CONFLICT, Json(snap))
    }
}

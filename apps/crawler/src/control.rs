//! Internal HTTP control server (`:8091`) matching Python `control_server.py` 1:1:
//! - `GET /health` -> `200 {"ok": true}`
//! - `GET /status` -> `200 {berjalan, job_id, sumber, gagal_saja, tahap, progress_pct, ...}`
//! - `POST /run`   -> `202 {"accepted": true, "state": ...}` | `409 {"error": "SEDANG_BERJALAN", "state": ...}`

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, Utc};
use crawler_core::domain::{RunSummary, TriggerType};
use pg_shared::find_failed_sources;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::adapters::{active_sources, supports_backfill};
use crate::orchestrator::{CrawlOrchestrator, notify_ml_pipeline};

const MAX_LOG_ENTRIES: usize = 120;

/// Options of one manual run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RunOptions {
    /// Only the sources whose newest run failed.
    pub failed_only: bool,
    /// Store every dataset again as `FRESH`, also when the source sent the same data as before.
    pub force: bool,
    /// Fetch this history instead of the rolling window.
    pub backfill: Option<BackfillRange>,
}

/// Requested history; an open start means the first day the source publishes, an open end means today.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackfillRange {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

pub type ControlRunExecutor = Arc<
    dyn Fn(CrawlerControlState, Vec<String>, RunOptions, String) + Send + Sync + 'static,
>;

#[derive(Debug, Clone, Serialize)]
pub struct ControlResultItem {
    pub sumber: String,
    pub dataset: String,
    pub status: String,
    pub jumlah_baru: usize,
    pub jumlah_diteruskan: usize,
    pub jumlah_dilewati_duplikat: usize,
    pub pesan: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ControlSnapshot {
    pub berjalan: bool,
    pub job_id: Option<String>,
    pub sumber: Vec<String>,
    pub gagal_saja: bool,
    pub tahap: String,
    pub progress_pct: u8,
    pub dataset_aktif: Option<String>,
    pub selesai_dataset: usize,
    pub total_dataset: usize,
    pub mulai: Option<String>,
    pub selesai: Option<String>,
    pub durasi_ms: u64,
    pub logs: Vec<String>,
    pub hasil: Vec<ControlResultItem>,
    pub error: Option<String>,
    pub jadwal: BTreeMap<String, String>,
    pub slot_terakhir: BTreeMap<String, Option<String>>,
}

#[derive(Debug)]
struct InnerState {
    running: bool,
    job_id: Option<String>,
    sources: Vec<String>,
    failed_only: bool,
    stage: String,
    progress_pct: u8,
    /// Datasets being crawled right now, one per host.
    active_datasets: Vec<String>,
    completed_datasets: usize,
    total_datasets: usize,
    started_at: Option<DateTime<Utc>>,
    finished_at: Option<DateTime<Utc>>,
    duration_ms: u64,
    logs: Vec<String>,
    results: Vec<ControlResultItem>,
    error: Option<String>,
    slots: BTreeMap<String, Option<String>>,
}

impl Default for InnerState {
    fn default() -> Self {
        let mut slots = BTreeMap::new();
        slots.insert("harian".into(), None);
        slots.insert("lapangan".into(), None);
        slots.insert("resmi".into(), None);
        Self {
            running: false,
            job_id: None,
            sources: Vec::new(),
            failed_only: false,
            stage: "idle".into(),
            progress_pct: 0,
            active_datasets: Vec::new(),
            completed_datasets: 0,
            total_datasets: 0,
            started_at: None,
            finished_at: None,
            duration_ms: 0,
            logs: Vec::new(),
            results: Vec::new(),
            error: None,
            slots,
        }
    }
}

/// The first active dataset and how many run next to it.
fn active_label(active: &[String]) -> Option<String> {
    let first = active.first()?;
    Some(match active.len() {
        1 => first.clone(),
        n => format!("{first} (+{} lainnya)", n - 1),
    })
}

fn trim_logs(logs: &mut Vec<String>) {
    if logs.len() > MAX_LOG_ENTRIES {
        let drop_n = logs.len() - MAX_LOG_ENTRIES;
        logs.drain(..drop_n);
    }
}

#[derive(Debug, Clone)]
pub struct CrawlerControlState {
    inner: Arc<Mutex<InnerState>>,
}

impl Default for CrawlerControlState {
    fn default() -> Self {
        Self::new()
    }
}

impl CrawlerControlState {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(InnerState::default())),
        }
    }

    pub fn set_slot(&self, slot: &str, value: String) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.slots.insert(slot.to_string(), Some(value));
        }
    }

    pub fn snapshot(&self) -> ControlSnapshot {
        let mut jadwal = BTreeMap::new();
        jadwal.insert("harian".into(), "Setiap hari 06:00 WIB, harga dan cuaca lagi 07:00–10:00 tiap jam".into());
        jadwal.insert("sore".into(), "SP2KP lagi 16:00 dan 18:00 WIB, saat harga hari itu terbit".into());
        jadwal.insert("bulanan".into(), "Tanggal 1–5 pukul 12:00, 15:00, 18:00 WIB sampai rilis BPS tersimpan; selebihnya 06:00".into());
        jadwal.insert("tahunan".into(), "06:00 dan 14:00 WIB sejak 1 Januari sampai rilis tahun itu tersimpan; selebihnya 06:00".into());
        jadwal.insert("resmi".into(), "Senin–Sabtu 08:00 WIB (DJPK)".into());
        jadwal.insert("lapangan".into(), "Tiap 1 jam (xx:00 WIB)".into());

        let Ok(guard) = self.inner.lock() else {
            return ControlSnapshot {
                berjalan: false,
                job_id: None,
                sumber: Vec::new(),
                gagal_saja: false,
                tahap: "idle".into(),
                progress_pct: 0,
                dataset_aktif: None,
                selesai_dataset: 0,
                total_dataset: 0,
                mulai: None,
                selesai: None,
                durasi_ms: 0,
                logs: Vec::new(),
                hasil: Vec::new(),
                error: Some("control state mutex poisoned".into()),
                jadwal,
                slot_terakhir: BTreeMap::new(),
            };
        };
        ControlSnapshot {
            berjalan: guard.running,
            job_id: guard.job_id.clone(),
            sumber: guard.sources.clone(),
            gagal_saja: guard.failed_only,
            tahap: guard.stage.clone(),
            progress_pct: guard.progress_pct,
            dataset_aktif: active_label(&guard.active_datasets),
            selesai_dataset: guard.completed_datasets,
            total_dataset: guard.total_datasets,
            mulai: guard.started_at.map(|d| d.to_rfc3339()),
            selesai: guard.finished_at.map(|d| d.to_rfc3339()),
            durasi_ms: guard.duration_ms,
            logs: guard.logs.clone(),
            hasil: guard.results.clone(),
            error: guard.error.clone(),
            jadwal,
            slot_terakhir: guard.slots.clone(),
        }
    }

    pub fn try_start(&self, job_id: String, sources: Vec<String>, failed_only: bool) -> bool {
        let Ok(mut guard) = self.inner.lock() else {
            return false;
        };
        if guard.running {
            return false;
        }
        guard.running = true;
        guard.job_id = Some(job_id.clone());
        guard.sources = sources.clone();
        guard.failed_only = failed_only;
        guard.stage = "menyiapkan".into();
        guard.progress_pct = 0;
        guard.active_datasets.clear();
        guard.completed_datasets = 0;
        guard.total_datasets = 0;
        guard.started_at = Some(Utc::now());
        guard.finished_at = None;
        guard.duration_ms = 0;
        guard.logs = vec![format!(
            "Memulai crawl job_id={job_id} sumber={}",
            sources.join(",")
        )];
        guard.results.clear();
        guard.error = None;
        true
    }

    pub fn record_progress(
        &self,
        source_code: &str,
        dataset_name: &str,
        completed: usize,
        total: usize,
        summary: Option<&RunSummary>,
    ) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        guard.total_datasets = total;
        guard.completed_datasets = completed;
        guard.stage = "mengambil".into();
        let dataset = format!("{source_code}:{dataset_name}");
        guard.active_datasets.retain(|d| *d != dataset);
        if summary.is_none() {
            guard.active_datasets.push(dataset);
        }
        if total > 0 {
            guard.progress_pct = ((completed as f64 / total as f64) * 100.0).round() as u8;
        }
        if let Some(s) = summary {
            guard.results.push(ControlResultItem {
                sumber: s.source_code.clone(),
                dataset: s.dataset_name.clone(),
                status: s.status.as_str().into(),
                jumlah_baru: s.new_count,
                jumlah_diteruskan: s.carried_forward_count,
                jumlah_dilewati_duplikat: s.duplicate_count,
                pesan: s.message.clone(),
            });
            // A backfill has hundreds of pieces; the newest ones are what an operator looks at.
            if guard.results.len() > MAX_LOG_ENTRIES {
                guard.results.remove(0);
            }
            guard.logs.push(format!(
                "[{}] {}/{}: {}",
                s.status.log_label(),
                s.source_code,
                s.dataset_name,
                s.message
            ));
            trim_logs(&mut guard.logs);
        }
    }

    pub fn push_log(&self, line: String) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.logs.push(line);
            trim_logs(&mut guard.logs);
        }
    }

    pub fn finish(&self, error: Option<String>) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let now = Utc::now();
        guard.finished_at = Some(now);
        if let Some(started) = guard.started_at {
            guard.duration_ms = now
                .signed_duration_since(started)
                .num_milliseconds()
                .max(0) as u64;
        }
        guard.active_datasets.clear();
        if let Some(err) = &error {
            guard.stage = "gagal".into();
            guard.logs.push(format!("[ERROR] {err}"));
        } else {
            guard.stage = "selesai".into();
            guard.progress_pct = 100;
        }
        guard.error = error;
        guard.running = false;
    }
}

#[derive(Clone)]
struct ControlAppState {
    control: CrawlerControlState,
    /// Backfills run for hours; with a state of their own they never block a daily or manual crawl.
    backfill: CrawlerControlState,
    pool: Option<PgPool>,
    executor: ControlRunExecutor,
}

#[derive(Debug, Deserialize, Default)]
struct RunRequestBody {
    #[serde(default)]
    sumber: Option<Vec<String>>,
    #[serde(default)]
    gagal_saja: Option<bool>,
    #[serde(default)]
    force: Option<bool>,
    #[serde(default)]
    job_id: Option<String>,
    /// `harian` (default) or `full_backfill`.
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    from: Option<NaiveDate>,
    #[serde(default)]
    to: Option<NaiveDate>,
}

/// Backfill range of a request; `Err` explains what is wrong with it.
fn backfill_range(req: &RunRequestBody) -> Result<Option<BackfillRange>, String> {
    match req.mode.as_deref().map(str::trim) {
        None | Some("" | "harian") if req.from.is_none() && req.to.is_none() => Ok(None),
        None | Some("" | "harian") => Err("`from` dan `to` hanya berlaku untuk mode full_backfill".into()),
        Some("full_backfill") => {
            let named = req.sumber.as_deref().unwrap_or_default();
            if named.is_empty() {
                return Err("mode full_backfill wajib menyebut `sumber`".into());
            }
            if let Some(bad) = named.iter().find(|s| !supports_backfill(s)) {
                return Err(format!("sumber {bad} tidak mendukung backfill"));
            }
            if req.from.zip(req.to).is_some_and(|(from, to)| from > to) {
                return Err("`from` harus sebelum `to`".into());
            }
            Ok(Some(BackfillRange { from: req.from, to: req.to }))
        }
        Some(other) => Err(format!("mode '{other}' tidak dikenal (harian, full_backfill)")),
    }
}

pub fn build_control_router(
    control: CrawlerControlState,
    pool: Option<PgPool>,
    executor: ControlRunExecutor,
) -> Router {
    let state = ControlAppState {
        control,
        backfill: CrawlerControlState::new(),
        pool,
        executor,
    };
    Router::new()
        .route("/health", get(health_handler))
        .route("/status", get(status_handler))
        .route("/run", post(run_handler))
        .with_state(state)
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({ "ok": true }))
}

async fn status_handler(State(state): State<ControlAppState>) -> impl IntoResponse {
    Json(status_body(&state))
}

/// State of the crawl, with the state of the long-running backfill next to it.
fn status_body(state: &ControlAppState) -> Value {
    let mut body = json!(state.control.snapshot());
    body["backfill"] = json!(state.backfill.snapshot());
    body
}

async fn run_handler(
    State(state): State<ControlAppState>,
    body: Option<Json<RunRequestBody>>,
) -> impl IntoResponse {
    let req = body.map(|b| b.0).unwrap_or_default();
    let failed_only = req.gagal_saja.unwrap_or(false);
    let backfill = match backfill_range(&req) {
        Ok(range) => range,
        Err(pesan) => {
            return (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": "PERMINTAAN_TIDAK_VALID", "pesan": pesan })))
                .into_response();
        }
    };
    let control = if backfill.is_some() { &state.backfill } else { &state.control };

    let sources: Vec<String> = match req.sumber {
        Some(list) if !list.is_empty() => list
            .into_iter()
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect(),
        _ if failed_only => {
            if let Some(pool) = &state.pool {
                find_failed_sources(pool, &active_sources(Some(pool)).await.iter().map(String::as_str).collect::<Vec<_>>())
                    .await
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        }
        _ => active_sources(state.pool.as_ref()).await,
    };

    let job_id = req
        .job_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("manual-{}", Utc::now().timestamp()));

    if !control.try_start(job_id.clone(), sources.clone(), failed_only) {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "SEDANG_BERJALAN",
                "state": status_body(&state),
            })),
        )
            .into_response();
    }

    if sources.is_empty() {
        control.finish(None);
        return (
            StatusCode::ACCEPTED,
            Json(json!({
                "accepted": true,
                "state": status_body(&state),
            })),
        )
            .into_response();
    }

    let force = req.force.unwrap_or(false);
    if force {
        control.push_log("[INFO] Mode paksa: data yang identik tetap disimpan ulang sebagai FRESH.".into());
    }
    (state.executor)(control.clone(), sources, RunOptions { failed_only, force, backfill }, job_id);
    (
        StatusCode::ACCEPTED,
        Json(json!({
            "accepted": true,
            "state": status_body(&state),
        })),
    )
        .into_response()
}

pub fn default_control_executor(
    orch: CrawlOrchestrator,
    ml_pipeline_url: String,
    cancel: CancellationToken,
) -> ControlRunExecutor {
    Arc::new(move |state, sources, options: RunOptions, _job_id| {
        let orch = orch.clone().with_force(options.force);
        let ml_pipeline_url = ml_pipeline_url.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            let cb_state = state.clone();
            let cb = move |src: &str, ds: &str, done: usize, total: usize, summary: Option<&RunSummary>| {
                cb_state.record_progress(src, ds, done, total, summary);
            };
            let (trigger, range) = match options.backfill {
                Some(range) => (TriggerType::Backfill, range),
                None => (TriggerType::Manual, BackfillRange::default()),
            };
            let result = orch.run_sources(&sources, trigger, None, range.from, range.to, cancel, Some(&cb)).await;
            match result {
                Ok(report) => {
                    state.push_log(notify_ml_pipeline(&ml_pipeline_url, &report.summaries).await);
                    state.finish(None);
                }
                Err(e) => {
                    state.finish(Some(e.to_string()));
                }
            }
        });
    })
}

pub async fn serve_control(
    addr: SocketAddr,
    router: Router,
    cancel: CancellationToken,
) -> Result<(), String> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("gagal bind control port {addr}: {e}"))?;
    tracing::info!(%addr, "crawler control plane aktif (/health, /status, /run)");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            cancel.cancelled().await;
        })
        .await
        .map_err(|e| format!("control server berhenti dengan galat: {e}"))
}

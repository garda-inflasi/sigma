//! Job registry, PostgreSQL advisory-lock execution, per-job health tracking,
//! background scheduler loop, and ops router (`:9092`) for `apps/worker`.

pub mod jobs;
pub mod notifikasi;
pub mod foto;
pub mod push;
pub mod state;

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use postgres_primary::PgWorkerOps;
use redis_adapter::{EWS_REDIS_CHANNEL, ML_JOBS_REDIS_CHANNEL, RedisAdapter};
use serde::Serialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct JobSpec {
    pub name: &'static str,
    pub default_interval: &'static str,
    pub default_interval_secs: u64,
    pub description: &'static str,
}

/// All background jobs: the transactional outbox relay and the periodic jobs,
/// mirrored from `docs/tasks-rust/21-worker-cli-migrasi.md`.
pub const JOB_REGISTRY: &[JobSpec] = &[
    JobSpec { name: "outbox_relay", default_interval: "5s", default_interval_secs: 5, description: "Transactional outbox relay (EwsAlertTriggered -> intervensi/siklus)" },
    JobSpec { name: "dashboard_refresh", default_interval: "5m", default_interval_secs: 300, description: "REFRESH MV CONCURRENTLY + naikkan epoch Redis" },
    JobSpec { name: "kpi_hitung", default_interval: "1h", default_interval_secs: 3600, description: "Hitung ulang indikator KPI" },
    JobSpec { name: "siklus_evaluasi", default_interval: "5m", default_interval_secs: 300, description: "Evaluasi aturan siklus ekonomi otomatis" },
    JobSpec { name: "auth_pembersihan", default_interval: "1h", default_interval_secs: 3600, description: "Bersihkan log login/reset token/sesi lama" },
    JobSpec { name: "audit_partisi", default_interval: "24h", default_interval_secs: 86400, description: "Buat partisi bulanan audit & retensi arsip" },
    JobSpec { name: "audit_verifikasi", default_interval: "24h", default_interval_secs: 86400, description: "Verifikasi rantai hash SHA-256 garda-audit-v1" },
    JobSpec { name: "ews", default_interval: "5m", default_interval_secs: 300, description: "Evaluasi berkala rule engine EWS -> outbox" },
    JobSpec { name: "ews_notifikasi", default_interval: "30s", default_interval_secs: 30, description: "Kirim notifikasi EWS (Web Push dan email) dari antrean" },
    JobSpec { name: "ingestion", default_interval: "cron", default_interval_secs: 300, description: "Daemon penjadwal ingestion per sumber (WIB)" },
    JobSpec { name: "ml", default_interval: "10m", default_interval_secs: 600, description: "Sinkronisasi status job ML & freshness" },
    JobSpec { name: "prediksi", default_interval: "15m", default_interval_secs: 900, description: "Pantau freshness model & prediksi harga" },
    JobSpec { name: "inflasi_prediksi", default_interval: "1h", default_interval_secs: 3600, description: "Prediksi inflasi kota inflasi untuk bulan yang belum dirilis BPS" },
    JobSpec { name: "push_perangkat", default_interval: "10s", default_interval_secs: 10, description: "Antrekan pengingat tugas dan kode etik, lalu kirim push ke HP petugas" },
    JobSpec { name: "foto_retensi", default_interval: "24h", default_interval_secs: 86400, description: "Hapus foto bukti yang lebih lama dari FOTO_RETENSI_HARI (bawaan: tidak ada)" },
];

/// Derive deterministic signed 64-bit advisory-lock key per job name using the canonical
/// Go<->Rust key prefix (`garda.job.<name>`). Production PostgreSQL locking uses
/// `hashtextextended('garda.job.' || name, 0)` to match Go bit-for-bit.
pub fn advisory_lock_key(job_name: &str) -> i64 {
    kernel::LockKey::from_job_name_local(job_name).as_i64()
}

/// Check single-owner env flag `JOB_<NAMA>_OWNER` (`go` | `rust`).
pub fn is_rust_job_owner(job_name: &str) -> bool {
    let key = kernel::job_owner_env_key(job_name);
    let val = std::env::var(&key).ok();
    kernel::is_job_owned_by(job_name, "rust", "rust", val.as_deref())
}

pub fn find_job(name: &str) -> Option<&'static JobSpec> {
    JOB_REGISTRY.iter().find(|j| j.name == name)
}

/// Parse `JOB_<NAME>_INTERVAL` supporting `off`/`false`/`disabled`, `Xs`, `Xm`, `Xh`.
pub fn parse_interval_env(job_name: &str, default_secs: u64) -> Option<Duration> {
    let key = format!("JOB_{}_INTERVAL", job_name.to_ascii_uppercase());
    let Ok(raw) = std::env::var(&key) else {
        return Some(Duration::from_secs(default_secs));
    };
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return Some(Duration::from_secs(default_secs));
    }
    if matches!(s.as_str(), "off" | "false" | "disabled" | "0") {
        return None;
    }
    if let Some(n) = s.strip_suffix('s').and_then(|v| v.parse::<u64>().ok()) {
        return Some(Duration::from_secs(n.max(1)));
    }
    if let Some(n) = s.strip_suffix('m').and_then(|v| v.parse::<u64>().ok()) {
        return Some(Duration::from_secs((n * 60).max(1)));
    }
    if let Some(n) = s.strip_suffix('h').and_then(|v| v.parse::<u64>().ok()) {
        return Some(Duration::from_secs((n * 3600).max(1)));
    }
    Some(Duration::from_secs(default_secs))
}

#[derive(Debug, Clone, Serialize)]
pub struct JobHealth {
    pub interval: String,
    pub last_status: String,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_duration_ms: Option<u64>,
    pub last_error: Option<String>,
    pub run_count: u64,
    pub last_detail: Option<Value>,
}

#[derive(Debug, Clone)]
pub struct WorkerState {
    pub pg_connected: bool,
    pub redis_connected: bool,
    jobs: Arc<RwLock<BTreeMap<String, JobHealth>>>,
    /// Notifications to phones by outcome, since the worker started.
    push: Arc<RwLock<BTreeMap<String, u64>>>,
}

impl Default for WorkerState {
    fn default() -> Self {
        Self::new(false, false)
    }
}

impl WorkerState {
    pub fn new(pg_connected: bool, redis_connected: bool) -> Self {
        let mut map = BTreeMap::new();
        for spec in JOB_REGISTRY {
            let eff = match parse_interval_env(spec.name, spec.default_interval_secs) {
                Some(_) => spec.default_interval.to_string(),
                None => "off".to_string(),
            };
            map.insert(
                spec.name.to_string(),
                JobHealth {
                    interval: eff,
                    last_status: "pending".into(),
                    last_run_at: None,
                    last_duration_ms: None,
                    last_error: None,
                    run_count: 0,
                    last_detail: None,
                },
            );
        }
        Self {
            pg_connected,
            redis_connected,
            jobs: Arc::new(RwLock::new(map)),
            push: Arc::default(),
        }
    }

    pub fn record(&self, job: &str, status: &str, dur_ms: u64, detail: Option<Value>, err: Option<String>) {
        if job == "push_perangkat"
            && let (Some(Value::Object(hasil)), Ok(mut push)) = (&detail, self.push.write())
        {
            for (nama, n) in hasil {
                *push.entry(nama.clone()).or_default() += n.as_u64().unwrap_or_default();
            }
        }
        if let Ok(mut guard) = self.jobs.write()
            && let Some(entry) = guard.get_mut(job)
        {
            entry.last_status = status.to_string();
            entry.last_run_at = Some(Utc::now());
            entry.last_duration_ms = Some(dur_ms);
            entry.last_error = err;
            entry.run_count += 1;
            entry.last_detail = detail;
        }
    }

    pub fn snapshot(&self) -> BTreeMap<String, JobHealth> {
        self.jobs.read().map(|g| g.clone()).unwrap_or_default()
    }
}

/// Execute a single advisory-locked iteration of any registered job.
pub async fn execute_job_once(
    ops: &PgWorkerOps,
    redis: Option<&RedisAdapter>,
    job_name: &str,
    manual: bool,
) -> Result<Value, String> {
    if !manual && !is_rust_job_owner(job_name) {
        return Ok(json!({ "status": "skipped", "reason": "owned_by_go" }));
    }
    let canonical = kernel::canonical_job_lock_string(job_name);
    let lock_key = ops
        .resolve_canonical_lock_key(&canonical)
        .await
        .unwrap_or_else(|_| advisory_lock_key(job_name));
    let outcome: Result<Option<Value>, kernel::KernelError> = match job_name {
        "outbox_relay" => ops
            .run_outbox_relay_once(lock_key, 50)
            .await
            .map(|o| o.map(|r| serde_json::to_value(r).unwrap_or_default())),
        "dashboard_refresh" => {
            let res = ops.run_dashboard_refresh(lock_key).await.map_err(|e| e.to_string())?;
            if res.is_some()
                && let Some(r) = redis
            {
                let _ = r.incr_epoch("apiv2:dash:epoch").await;
            }
            Ok(res)
        }
        "kpi_hitung" => {
            let months = std::env::var("JOB_KPI_HITUNG_BULAN")
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(2);
            ops.run_kpi_hitung(lock_key, months).await
        }
        "siklus_evaluasi" => ops.run_siklus_evaluasi(lock_key).await,
        "auth_pembersihan" => {
            let login_days = std::env::var("JOB_AUTH_PEMBERSIHAN_LOGIN_HARI")
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(90);
            let reset_days = std::env::var("JOB_AUTH_PEMBERSIHAN_RESET_HARI")
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(7);
            let batch = std::env::var("JOB_AUTH_PEMBERSIHAN_BATCH")
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(1000);
            ops.run_auth_pembersihan(lock_key, login_days, reset_days, batch)
                .await
        }
        "audit_partisi" => {
            let ahead = std::env::var("AUDIT_PARTISI_KE_DEPAN")
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(3);
            ops.run_audit_partisi(ahead).await
        }
        "audit_verifikasi" => {
            let pemicu = if manual { "MANUAL" } else { "JADWAL" };
            ops.run_audit_verifikasi(pemicu).await
        }
        "ews" => {
            let hasil = ops.run_ews_job(lock_key).await.map_err(|e| e.to_string())?;
            // Clients follow the stream: every changed alert is published once, after its transaction.
            if let (Some(h), Some(r)) = (&hasil, redis) {
                for p in &h.peristiwa {
                    if let Err(err) = r.publish_event(EWS_REDIS_CHANNEL, &p.to_string()).await {
                        tracing::warn!(error = %err, "gagal menerbitkan peristiwa EWS ke Redis");
                    }
                }
            }
            Ok(hasil.map(|h| h.ringkasan()))
        }
        "ews_notifikasi" => notifikasi::kirim_antrean(&ops.ops_05_10()).await.map(Some),
        "foto_retensi" => foto::putaran(ops.pool()).await.map(Some),
        "push_perangkat" => push::putaran(ops.pool()).await.map(Some),
        "ingestion" => {
            let sched_on = std::env::var("INGEST_SCHEDULER")
                .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "on" | "true" | "1"))
                .unwrap_or(false);
            ops.run_ingestion_job(lock_key, sched_on).await
        }
        "ml" => {
            let res = ops.run_ml_job(lock_key).await.map_err(|e| e.to_string())?;
            if let Some(ref detail) = res
                && let Some(r) = redis
            {
                let now_str = Utc::now().to_rfc3339();
                r.set_string_ex("apiv2:ml:freshness_ts", &now_str, 900).await;
                if let Ok(raw) = serde_json::to_string(&json!({ "status": "SYNCED", "detail": detail })) {
                    let _ = r.publish_event(ML_JOBS_REDIS_CHANNEL, &raw).await;
                }
            }
            Ok(res)
        }
        "prediksi" => ops.run_prediksi_job(lock_key).await,
        "inflasi_prediksi" => ops.run_inflasi_prediksi(lock_key).await,
        other => return Err(format!("job tidak dikenal: {other}")),
    };

    match outcome {
        Ok(Some(detail)) => Ok(json!({ "status": "ok", "job": job_name, "detail": detail })),
        Ok(None) => Ok(json!({ "status": "skipped_locked", "job": job_name })),
        Err(e) => Err(e.to_string()),
    }
}

/// Spawn one Tokio scheduler task per enabled job, cleanly bound to `cancel`.
pub fn spawn_scheduler(
    ops: Arc<PgWorkerOps>,
    redis: Option<Arc<RedisAdapter>>,
    state: WorkerState,
    cancel: CancellationToken,
) -> Vec<tokio::task::JoinHandle<()>> {
    let mut handles = Vec::new();
    for spec in JOB_REGISTRY {
        let Some(interval) = parse_interval_env(spec.name, spec.default_interval_secs) else {
            state.record(spec.name, "disabled", 0, None, None);
            continue;
        };
        let ops = Arc::clone(&ops);
        let redis = redis.clone();
        let state = state.clone();
        let cancel = cancel.clone();
        let name = spec.name;

        handles.push(tokio::spawn(async move {
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = ticker.tick() => {
                        let t0 = Instant::now();
                        match execute_job_once(&ops, redis.as_deref(), name, false).await {
                            Ok(val) => {
                                let status = val["status"].as_str().unwrap_or("ok");
                                state.record(name, status, t0.elapsed().as_millis() as u64, val.get("detail").cloned(), None);
                            }
                            Err(err) => {
                                tracing::warn!(job = name, error = %err, "worker job execution failed");
                                state.record(name, "error", t0.elapsed().as_millis() as u64, None, Some(err));
                            }
                        }
                    }
                }
            }
        }));
    }
    handles
}

pub fn ops_router() -> Router {
    ops_router_with_state(WorkerState::default())
}

pub fn ops_router_with_state(state: WorkerState) -> Router {
    Router::new()
        .route(
            "/healthz",
            get(|State(s): State<WorkerState>| async move {
                let jobs = s.snapshot();
                Json(json!({
                    "status": "ok",
                    "pg_connected": s.pg_connected,
                    "redis_connected": s.redis_connected,
                    "job_count": jobs.len(),
                    "jobs": jobs,
                }))
            }),
        )
        .route(
            "/readyz",
            get(|State(s): State<WorkerState>| async move {
                Json(json!({
                    "status": if s.pg_connected { "ok" } else { "degraded" },
                    "pg_connected": s.pg_connected,
                    "redis_connected": s.redis_connected,
                }))
            }),
        )
        .route(
            "/metrics",
            get(|State(s): State<WorkerState>| async move {
                let mut out = String::from(
                    "# HELP worker_up Worker liveness gauge\n# TYPE worker_up gauge\nworker_up 1\n",
                );
                out.push_str("# HELP worker_job_runs_total Total executions per job\n# TYPE worker_job_runs_total counter\n");
                for (name, h) in s.snapshot() {
                    out.push_str(&format!("worker_job_runs_total{{job=\"{name}\",status=\"{}\"}} {}\n", h.last_status, h.run_count));
                }
                out.push_str("# HELP push_notifications_total Notifications to phones by outcome\n# TYPE push_notifications_total counter\n");
                for (hasil, n) in s.push.read().map(|p| p.clone()).unwrap_or_default() {
                    out.push_str(&format!("push_notifications_total{{hasil=\"{hasil}\"}} {n}\n"));
                }
                out
            }),
        )
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn job_registry_has_15_unique_jobs_and_collision_free_advisory_keys() {
        assert_eq!(JOB_REGISTRY.len(), 15);
        let keys: HashSet<i64> = JOB_REGISTRY.iter().map(|j| advisory_lock_key(j.name)).collect();
        assert_eq!(keys.len(), JOB_REGISTRY.len());
        for expected in [
            "outbox_relay",
            "ews_notifikasi",
            "push_perangkat",
            "foto_retensi",
            "dashboard_refresh",
            "kpi_hitung",
            "siklus_evaluasi",
            "auth_pembersihan",
            "audit_partisi",
            "audit_verifikasi",
            "ews",
            "ingestion",
            "ml",
            "prediksi",
            "inflasi_prediksi",
        ] {
            assert!(find_job(expected).is_some(), "missing job {expected}");
        }
        assert!(find_job("nonexistent").is_none());
    }
}

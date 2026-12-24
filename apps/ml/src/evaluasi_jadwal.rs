//! Runs `ml evaluasi --terbit --simpan` twice a day and on request, next to the training scheduler.
//!
//! The evaluation is a child process: its memory returns to the system when it ends, and running out of memory ends
//! the evaluation, not the worker. It never blocks training. A failed run leaves the earlier results alone.

use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, NaiveTime, TimeDelta, Utc};
use ml_data::time_utils::wib_offset;
use ml_http::control::{CycleExecutor, CycleRequest, PipelineControlState};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use crate::config::MlConfig;

/// Start times (hour, minute, WIB): after the last morning crawl and after the last evening one.
const SLOTS: [(u32, u32); 2] = [(11, 30), (19, 30)];
/// How often the scheduler looks whether a slot has passed; also its delay after a start.
const CHECK_EVERY: Duration = Duration::from_secs(300);
const TIME_LIMIT: Duration = Duration::from_secs(3_600);
/// Days of the leakage audit; the command line can ask for more.
const AUDIT_DAYS: &str = "2";

/// The newest start time that is not after `now`.
fn last_slot(now: DateTime<Utc>) -> DateTime<Utc> {
    let today = now.with_timezone(&wib_offset()).date_naive();
    [today, today - TimeDelta::days(1)]
        .into_iter()
        .flat_map(|day| SLOTS.iter().rev().map(move |&(h, m)| (day, h, m)))
        .filter_map(|(day, h, m)| {
            let local = day
                .and_time(NaiveTime::from_hms_opt(h, m, 0)?)
                .and_local_timezone(wib_offset());
            Some(local.single()?.with_timezone(&Utc))
        })
        .find(|slot| *slot <= now)
        .unwrap_or(now)
}

/// Whether the evaluation of the last slot is missing: neither stored nor tried since then.
fn is_due(now: DateTime<Utc>, stored: Option<DateTime<Utc>>, tried: Option<DateTime<Utc>>) -> bool {
    let slot = last_slot(now);
    stored.max(tried).is_none_or(|t| t < slot)
}

async fn newest_stored(cfg: &MlConfig) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    let mut conn = PgConnection::connect(cfg.database_url.expose()).await?;
    let newest = sqlx::query_scalar("SELECT MAX(dibuat_pada) FROM ml_evaluasi_model")
        .fetch_one(&mut conn)
        .await?;
    conn.close().await?;
    Ok(newest)
}

async fn run_child() -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| format!("program evaluasi tidak ditemukan: {e}"))?;
    let child = tokio::process::Command::new("nice")
        .args(["-n", "19"])
        .arg(exe)
        .args(["evaluasi", "--terbit", "--simpan", "--audit", AUDIT_DAYS])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("evaluasi tidak bisa dijalankan: {e}"))?;
    if let Some(pid) = child.id() {
        // Linux only: when the container runs out of memory, the kernel ends this process first.
        let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "1000");
    }
    let out = tokio::time::timeout(TIME_LIMIT, child.wait_with_output())
        .await
        .map_err(|_| "evaluasi melewati batas waktu 1 jam".to_string())?
        .map_err(|e| format!("evaluasi berhenti tidak wajar: {e}"))?;
    if !out.status.success() {
        let log = String::from_utf8_lossy(&out.stderr);
        let last = log.lines().rfind(|l| !l.trim().is_empty()).unwrap_or_default();
        return Err(format!("{}: {last}", out.status));
    }
    let result: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("hasil tidak terbaca: {e}"))?;
    Ok(json!({ "status": "BERHASIL", "id": result["id"], "jumlah_titik": result["jumlah_titik"] }))
}

/// Control plane of the evaluation; separate from training, so both can run and report on their own.
pub fn build_evaluation_state() -> PipelineControlState {
    let executor: CycleExecutor = Arc::new(|progress, _| {
        Box::pin(async move {
            progress("MENGHITUNG", 10, "Menghitung akurasi prediksi terbit...", None);
            let result = run_child().await;
            match &result {
                Ok(v) => tracing::info!(id = %v["id"], "evaluasi prediksi tersimpan"),
                Err(e) => tracing::error!(error = %e, "evaluasi prediksi gagal; hasil lama tetap dipakai"),
            }
            result
        })
    });
    let slots: Vec<String> = SLOTS.iter().map(|(h, m)| format!("{h:02}:{m:02}")).collect();
    PipelineControlState::new(executor).with_schedule(json!({ "jam_wib": slots }))
}

/// Start an evaluation whenever the last slot has none. A slot missed while the service was down is caught up.
pub async fn run_schedule(cfg: MlConfig, state: PipelineControlState) {
    let mut tried = None;
    loop {
        tokio::time::sleep(CHECK_EVERY).await;
        let now = Utc::now();
        if !is_due(now, None, tried) {
            continue;
        }
        match newest_stored(&cfg).await {
            Ok(stored) if is_due(now, stored, tried) => {}
            Ok(_) => continue,
            Err(e) => {
                tracing::warn!(error = %e, "waktu evaluasi terakhir tidak terbaca; dicoba lagi");
                continue;
            }
        }
        // `None`: a manual run is going on; the next check sees its result.
        if let (Some(task), _) = state.start(
            None,
            CycleRequest {
                terjadwal: true,
                ..CycleRequest::default()
            },
        ) {
            tried = Some(now);
            let _ = task.await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn the_last_slot_is_found_in_wib_and_across_midnight() {
        for (now, slot) in [
            ("2026-12-24T11:30:00+07:00", "2026-12-24T11:30:00+07:00"),
            ("2026-12-24T19:29:59+07:00", "2026-12-24T11:30:00+07:00"),
            ("2026-12-24T23:59:00+07:00", "2026-12-24T19:30:00+07:00"),
            ("2026-12-25T06:00:00+07:00", "2026-12-24T19:30:00+07:00"),
        ] {
            assert_eq!(last_slot(at(now)), at(slot), "{now}");
        }
    }

    #[test]
    fn a_slot_runs_once_even_when_it_fails() {
        let now = at("2026-12-24T12:00:00+07:00");
        let before = Some(at("2026-12-24T11:00:00+07:00"));
        let after = Some(at("2026-12-24T11:40:00+07:00"));
        assert!(is_due(now, None, None), "belum pernah ada hasil");
        assert!(is_due(now, before, None));
        assert!(!is_due(now, after, None), "sudah dihitung, juga bila manual");
        assert!(!is_due(now, before, after), "gagal: tunggu jadwal berikutnya");
        assert!(is_due(at("2026-12-24T19:30:00+07:00"), after, after));
    }
}

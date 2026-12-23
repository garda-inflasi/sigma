//! Background scheduler: every source at 06:00 WIB except the official ones, those (`DJPK`, `SP2KP`) at 08:00 WIB
//! from Monday to Saturday, and the hourly field entries (`LAPANGAN` via `ml.v_raw_harga`).

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, Timelike, Utc};
use crawler_core::domain::{CrawlerError, TriggerType};
use crawler_core::incremental::{OFFICIAL_SLOT_SOURCES, official_slot_due, to_wib};
use pg_shared::{sources_without_scheduled_run, try_lock_crawler_job};
use tokio_util::sync::CancellationToken;

use crate::adapters::active_sources;
use crate::adapters::field_entries::sync_field_entries;
use crate::orchestrator::{CrawlOrchestrator, notify_ml_pipeline};
use crate::state::CrawlerState;

pub const DAILY_RUN_HOUR_WIB: u32 = 6;
pub const SCHEDULER_TICK_SECONDS: u64 = 30;

/// A daily slot of the scheduler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// 06:00 WIB, every day: all sources but the official ones.
    Harian,
    /// 08:00 WIB, Monday to Saturday: [`OFFICIAL_SLOT_SOURCES`].
    Resmi,
}

impl Slot {
    pub const ALL: [Self; 2] = [Self::Harian, Self::Resmi];

    /// Name in `/status` and in the slot lock.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Harian => "harian",
            Self::Resmi => "resmi",
        }
    }

    /// Day (WIB) of the slot that is due at `now`.
    pub fn due(self, now: DateTime<Utc>) -> Option<NaiveDate> {
        match self {
            Self::Harian => {
                let local = to_wib(now);
                (local.hour() >= DAILY_RUN_HOUR_WIB).then(|| local.date_naive())
            }
            Self::Resmi => official_slot_due(now),
        }
    }

    pub fn runs(self, source: &str) -> bool {
        OFFICIAL_SLOT_SOURCES.contains(&source) == (self == Self::Resmi)
    }
}

/// Run the sources of `slot` that have no scheduled run on `day` yet; returns whether the slot is finished.
///
/// The slot lock is held for the whole run and `crawl_runs` is read under it, so neither a second instance nor a
/// restart can run a slot twice.
async fn run_slot(state: &CrawlerState, slot: Slot, day: NaiveDate, cancel: &CancellationToken) -> Result<bool, CrawlerError> {
    let failed = |e: String| CrawlerError::Config(e);
    let mut sources = active_sources(state.pool.as_ref()).await;
    sources.retain(|s| slot.runs(s));

    let mut lock = None;
    if let Some(pool) = &state.pool {
        let mut tx = pool.begin().await.map_err(|e| failed(format!("mulai kunci slot gagal: {e}")))?;
        if !try_lock_crawler_job(&mut tx, &format!("slot.{}", slot.name())).await.map_err(|e| failed(e.to_string()))? {
            return Ok(false);
        }
        sources = sources_without_scheduled_run(pool, &sources, day).await.map_err(|e| failed(e.to_string()))?;
        lock = Some(tx);
    }
    if !sources.is_empty() {
        tracing::info!(slot = slot.name(), ?sources, "crawl terjadwal dimulai");
        let orch = CrawlOrchestrator::new(state.config.clone(), state.writer.clone(), state.pool.clone());
        let summaries =
            orch.run_sources(&sources, TriggerType::Scheduled, None, None, None, cancel.clone(), None).await?;
        notify_ml_pipeline(&state.config.ml_pipeline_url, &summaries).await;
    }
    if let Some(tx) = lock
        && let Err(e) = tx.commit().await
    {
        tracing::warn!(error = %e, slot = slot.name(), "kunci slot tidak dilepas dengan rapi");
    }
    Ok(true)
}

pub async fn run_scheduler_loop(state: CrawlerState, cancel: CancellationToken) {
    let mut finished: [Option<NaiveDate>; Slot::ALL.len()] = [None; Slot::ALL.len()];
    let mut last_hourly_slot: Option<String> = None;

    let mut interval = tokio::time::interval(Duration::from_secs(SCHEDULER_TICK_SECONDS));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                state.readiness.shutting_down.store(true, Ordering::Release);
                tracing::info!("crawler scheduler berhenti dengan rapi");
                break;
            }
            _ = interval.tick() => {
                let hourly_slot = to_wib(Utc::now()).format("%Y-%m-%dT%H").to_string();
                if let Some(pool) = &state.pool
                    && last_hourly_slot.as_deref() != Some(hourly_slot.as_str())
                {
                    match sync_field_entries(pool, &state.writer, TriggerType::Scheduled).await {
                        Ok(outcome) => {
                            tracing::info!(
                                run_id = %outcome.run_id,
                                written = outcome.written_count,
                                rejected = outcome.rejected_count,
                                "sinkronisasi lapangan selesai"
                            );
                            state.control.set_slot("lapangan", hourly_slot.clone());
                            last_hourly_slot = Some(hourly_slot);
                            state.readiness.postgres_ok.store(true, Ordering::Release);
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "sinkronisasi lapangan gagal");
                            state.readiness.postgres_ok.store(false, Ordering::Release);
                        }
                    }
                }

                for (slot, done) in Slot::ALL.into_iter().zip(finished.iter_mut()) {
                    let Some(day) = slot.due(Utc::now()).filter(|day| *done != Some(*day)) else {
                        continue;
                    };
                    match run_slot(&state, slot, day, &cancel).await {
                        Ok(true) => {
                            state.control.set_slot(slot.name(), day.to_string());
                            *done = Some(day);
                        }
                        Ok(false) => tracing::info!(slot = slot.name(), "slot sedang dijalankan instans lain"),
                        Err(e) => tracing::warn!(error = %e, slot = slot.name(), "crawl terjadwal gagal"),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawler_core::domain::DAILY_SOURCE_ORDER;

    #[test]
    fn every_source_belongs_to_exactly_one_slot() {
        for source in DAILY_SOURCE_ORDER {
            assert_eq!(Slot::ALL.iter().filter(|s| s.runs(source)).count(), 1, "{source}");
        }
        assert!(Slot::Resmi.runs("DJPK") && Slot::Resmi.runs("SP2KP") && Slot::Harian.runs("PIHPS"));
    }

    #[test]
    fn official_slot_skips_sunday_and_the_daily_slot_does_not() {
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap_or_default();
        // 2026-12-27 is a Sunday; 02:00 UTC is 09:00 WIB.
        assert_eq!(Slot::Resmi.due(at("2026-12-27T02:00:00Z")), None);
        assert_eq!(Slot::Harian.due(at("2026-12-27T02:00:00Z")), NaiveDate::from_ymd_opt(2026, 12, 27));
        // Saturday 07:30 WIB: only the 06:00 slot. Half an hour later both.
        assert_eq!(Slot::Resmi.due(at("2026-12-26T00:30:00Z")), None);
        assert_eq!(Slot::Resmi.due(at("2026-12-26T01:00:00Z")), NaiveDate::from_ymd_opt(2026, 12, 26));
    }
}

//! Background scheduler: every source at 06:00 WIB except `DJPK`, that one at 08:00 WIB
//! from Monday to Saturday, extra checks for the BPS inflation release on the first five days of a month (they stop as
//! soon as the release is stored), and the hourly field entries (`LAPANGAN` via `ml.v_raw_harga`).

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, Timelike, Utc};
use crawler_core::config::source_specs::{BPS_ACEH_INFLATION_CITIES, BPS_CITY_INFLATION_DATASET, BPS_RELEASE_DATASETS};
use crawler_core::domain::{CrawlerError, RunSummary, TriggerType};
use crawler_core::incremental::{
    OFFICIAL_SLOT_SOURCES, official_slot_due, previous_month, release_check_due, to_wib,
};
use pg_shared::inflation_release_stored;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;

use crate::adapters::active_sources;
use crate::adapters::field_entries::sync_field_entries;
use crate::orchestrator::notify_ml_pipeline;
use crate::state::CrawlerState;

pub const DAILY_RUN_HOUR_WIB: u32 = 6;
pub const SCHEDULER_TICK_SECONDS: u64 = 30;
/// Dataset with the daily prices of every regency.
const SP2KP_DAILY_PRICES: &str = "sp2kp_kemendag_harian";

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

    /// Name in `/status` and in the log.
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

/// Whether last month's inflation is stored completely. Unknown counts as not stored: one check too many is harmless.
async fn release_is_stored(state: &CrawlerState, today: NaiveDate) -> bool {
    let Some(pool) = &state.pool else {
        return false;
    };
    inflation_release_stored(pool, previous_month(today), &BPS_ACEH_INFLATION_CITIES).await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "status rilis inflasi tidak terbaca; rilis tetap dicek");
        false
    })
}

/// Look for last month's inflation once; returns whether this check is finished (a busy host is tried again).
async fn run_release_check(
    state: &CrawlerState,
    (day, hour): (NaiveDate, u32),
    cancel: &CancellationToken,
) -> Result<bool, CrawlerError> {
    let month = previous_month(day);
    if release_is_stored(state, day).await {
        tracing::info!(%month, "rilis inflasi BPS sudah tersimpan; pengecekan berhenti sampai bulan depan");
        return Ok(true);
    }
    let sources: Vec<String> =
        active_sources(state.pool.as_ref()).await.into_iter().filter(|s| s == "BPS").collect();
    if sources.is_empty() {
        return Ok(true);
    }
    tracing::info!(%month, jam = hour, "mengecek rilis inflasi BPS");
    let report = state
        .orchestrator
        .clone()
        .for_check(&format!("rilis{hour:02}"), &BPS_RELEASE_DATASETS)
        .run_sources(&sources, TriggerType::Scheduled, None, None, None, cancel.clone(), None)
        .await?;
    notify_ml_pipeline(&state.config.ml_pipeline_url, &report.summaries).await;
    let stored = release_is_stored(state, day).await;
    tracing::info!(%month, tersimpan = stored, "pengecekan rilis inflasi BPS selesai");
    Ok(report.postponed_hosts.is_empty() && !cancel.is_cancelled())
}

/// Run what is still due of `slot`; returns whether the slot is finished.
///
/// Which pieces are due is read from `crawl_runs` under the lock of each host, so neither a second instance nor a
/// restart runs a piece twice. A host that another run kept busy leaves the slot unfinished and is tried again.
async fn run_slot(state: &CrawlerState, slot: Slot, cancel: &CancellationToken) -> Result<bool, CrawlerError> {
    let mut sources = active_sources(state.pool.as_ref()).await;
    sources.retain(|s| slot.runs(s));
    if sources.is_empty() {
        return Ok(true);
    }
    tracing::info!(slot = slot.name(), ?sources, "crawl terjadwal dimulai");
    // Training starts when the daily prices are in, not minutes later when the last statistic is.
    let on_progress = |_: &str, dataset: &str, _: usize, _: usize, summary: Option<&RunSummary>| {
        if let Some(s) = summary.filter(|s| dataset == SP2KP_DAILY_PRICES && s.has_new_data()) {
            let (url, summary) = (state.config.ml_pipeline_url.clone(), s.clone());
            tokio::spawn(async move { notify_ml_pipeline(&url, std::slice::from_ref(&summary)).await });
        }
    };
    // The city table changes once a month: with last month's release stored there is nothing to ask for.
    let settled: &[&str] = if release_is_stored(state, to_wib(Utc::now()).date_naive()).await {
        &[BPS_CITY_INFLATION_DATASET]
    } else {
        &[]
    };
    let report = state
        .orchestrator
        .clone()
        .without_datasets(settled)
        .run_sources(&sources, TriggerType::Scheduled, None, None, None, cancel.clone(), Some(&on_progress))
        .await?;
    notify_ml_pipeline(&state.config.ml_pipeline_url, &report.summaries).await;
    if !report.postponed_hosts.is_empty() {
        tracing::warn!(slot = slot.name(), host = ?report.postponed_hosts, "slot belum selesai; host ini dicoba lagi");
    }
    Ok(report.postponed_hosts.is_empty() && !cancel.is_cancelled())
}

/// A running release check with the day and WIB hour it belongs to.
type ReleaseCheck = ((NaiveDate, u32), JoinHandle<Result<bool, CrawlerError>>);

pub async fn run_scheduler_loop(state: CrawlerState, cancel: CancellationToken) {
    let mut finished: [Option<NaiveDate>; Slot::ALL.len()] = [None; Slot::ALL.len()];
    let mut last_hourly_slot: Option<String> = None;
    // Slots run next to this loop: a slot waiting for a busy host holds up neither the other slot nor the field entries.
    let mut slots: JoinSet<(Slot, NaiveDate, Result<bool, CrawlerError>)> = JoinSet::new();
    let mut active: Vec<Slot> = Vec::new();
    let mut last_release_check: Option<(NaiveDate, u32)> = None;
    let mut release_check: Option<ReleaseCheck> = None;

    let mut interval = tokio::time::interval(Duration::from_secs(SCHEDULER_TICK_SECONDS));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                state.readiness.shutting_down.store(true, Ordering::Release);
                while slots.join_next().await.is_some() {}
                if let Some((_, task)) = release_check.take() {
                    let _ = task.await;
                }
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

                while let Some(ended) = slots.try_join_next() {
                    match ended {
                        Ok((slot, day, result)) => {
                            active.retain(|s| *s != slot);
                            match result {
                                Ok(true) => {
                                    state.control.set_slot(slot.name(), day.to_string());
                                    for (s, done) in Slot::ALL.into_iter().zip(finished.iter_mut()) {
                                        if s == slot {
                                            *done = Some(day);
                                        }
                                    }
                                }
                                Ok(false) => {}
                                Err(e) => tracing::warn!(error = %e, slot = slot.name(), "crawl terjadwal gagal"),
                            }
                        }
                        Err(e) => {
                            tracing::error!(error = %e, "slot berhenti tak terduga");
                            // Which slot it was is unknown; the host locks keep a slot that still runs from doubling.
                            active.clear();
                        }
                    }
                }
                if release_check.as_ref().is_some_and(|(_, task)| task.is_finished())
                    && let Some((check, task)) = release_check.take()
                {
                    match task.await {
                        Ok(Ok(true)) => {
                            last_release_check = Some(check);
                            state.control.set_slot("rilis_inflasi", format!("{}T{:02}", check.0, check.1));
                        }
                        Ok(Ok(false)) => {}
                        Ok(Err(e)) => tracing::warn!(error = %e, "pengecekan rilis inflasi gagal"),
                        Err(e) => tracing::error!(error = %e, "pengecekan rilis inflasi berhenti tak terduga"),
                    }
                }
                if release_check.is_none()
                    && let Some(check) = release_check_due(Utc::now()).filter(|c| last_release_check != Some(*c))
                {
                    let (state, cancel) = (state.clone(), cancel.clone());
                    let task = tokio::spawn(async move { run_release_check(&state, check, &cancel).await });
                    release_check = Some((check, task));
                }
                for (slot, done) in Slot::ALL.into_iter().zip(finished) {
                    let Some(day) = slot.due(Utc::now()).filter(|day| done != Some(*day)) else {
                        continue;
                    };
                    if active.contains(&slot) {
                        continue;
                    }
                    active.push(slot);
                    let (state, cancel) = (state.clone(), cancel.clone());
                    slots.spawn(async move { (slot, day, run_slot(&state, slot, &cancel).await) });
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
        assert!(Slot::Resmi.runs("DJPK"));
        // Prices and the monthly BPS figures are fetched before the morning training.
        for source in ["PIHPS", "SP2KP", "BPS"] {
            assert!(DAILY_SOURCE_ORDER.contains(&source) && Slot::Harian.runs(source), "{source}");
        }
    }

    #[test]
    fn inflation_release_is_checked_on_the_first_five_days_only() {
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap_or_default();
        let day = |m, d| NaiveDate::from_ymd_opt(2027, m, d).unwrap_or_default();
        // 04:59 UTC is 11:59 WIB, one minute later the first check is due.
        assert_eq!(release_check_due(at("2027-01-01T04:59:00Z")), None);
        assert_eq!(release_check_due(at("2027-01-01T05:00:00Z")), Some((day(1, 1), 12)));
        assert_eq!(release_check_due(at("2027-01-05T16:59:00Z")), Some((day(1, 5), 18)));
        // 17:00 UTC on the 31st is the 1st in WIB, but before the first check; the 6th is out of the window.
        assert_eq!(release_check_due(at("2027-01-31T17:00:00Z")), None);
        assert_eq!(release_check_due(at("2027-01-06T06:00:00Z")), None);
        assert_eq!(previous_month(day(1, 3)), NaiveDate::from_ymd_opt(2026, 12, 1).unwrap_or_default());
        assert_eq!(previous_month(day(3, 31)), day(2, 1));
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

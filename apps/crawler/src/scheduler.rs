//! Background scheduler. It starts with the service and catches up on whatever is still due that day:
//!
//! - 06:00 WIB every source except `DJPK`, that one at 08:00 WIB from Monday to Saturday;
//! - 07:00, 08:00, 09:00 and 10:00 WIB the daily prices and the weather again;
//! - 16:00 and 18:00 WIB the daily prices of SP2KP, which publishes them on the afternoon of the day itself;
//! - 12:00, 15:00 and 18:00 WIB on the first five days of a month the monthly BPS releases, until they are stored (the
//!   06:00 run keeps looking after that);
//! - 14:00 WIB the annual BPS tables whose figures of this year's release are still missing, so twice a day with 06:00;
//! - every hour the field entries (`LAPANGAN` via `ml.v_raw_harga`).
//!
//! Every run that stores new consumer prices starts a training cycle; other data waits for the next one.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use crawler_core::config::source_specs::{
    AFTERNOON_RECHECK_DATASETS,
    BPS_ACEH_INFLATION_CITIES, BPS_CITY_INFLATION_DATASET, BPS_MONTHLY_DATASETS, BPS_TERMS_OF_TRADE_KEY,
    DAILY_RECHECK_DATASETS, DAILY_RECHECK_SOURCES, annual_datasets_pending,
};
use crawler_core::domain::{CrawlerError, RunSummary, TriggerType};
use crawler_core::incremental::{
    AFTERNOON_RECHECK_HOURS_WIB,
    ANNUAL_RECHECK_HOURS_WIB, DAILY_RECHECK_HOURS_WIB, OFFICIAL_SLOT_SOURCES, check_due, official_slot_due,
    previous_month, release_check_due, to_wib,
};
use pg_shared::{inflation_release_stored, newest_bps_periods};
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

/// Whether every monthly BPS release of last month is stored: inflation, the index and the terms of trade.
async fn monthly_is_stored(state: &CrawlerState, today: NaiveDate) -> bool {
    let Some(pool) = &state.pool else {
        return false;
    };
    let terms_of_trade = match newest_bps_periods(pool).await {
        Ok(newest) => newest.get(BPS_TERMS_OF_TRADE_KEY).is_some_and(|p| *p >= previous_month(today)),
        Err(e) => {
            tracing::warn!(error = %e, "status NTP tidak terbaca; rilis tetap dicek");
            false
        }
    };
    terms_of_trade && release_is_stored(state, today).await
}

/// An extra look at some datasets on a day whose daily run is already done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// Daily prices and weather, every hour of the morning.
    Harian,
    /// Prices SP2KP publishes in the afternoon.
    Sore,
    /// Monthly BPS releases, on the first days of a month until they are stored.
    Bulanan,
    /// Annual BPS tables, from January until this year's release is stored.
    Tahunan,
}

impl Check {
    pub const ALL: [Self; 4] = [Self::Harian, Self::Sore, Self::Bulanan, Self::Tahunan];

    /// Name in `/status`, in the log and at the start of the piece names in `crawl_runs`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Harian => "cek_harian",
            Self::Sore => "cek_sore",
            Self::Bulanan => "cek_bulanan",
            Self::Tahunan => "cek_tahunan",
        }
    }

    pub fn due(self, now: DateTime<Utc>) -> Option<(NaiveDate, u32)> {
        match self {
            Self::Harian => check_due(now, &DAILY_RECHECK_HOURS_WIB),
            Self::Sore => check_due(now, &AFTERNOON_RECHECK_HOURS_WIB),
            Self::Bulanan => release_check_due(now),
            Self::Tahunan => check_due(now, &ANNUAL_RECHECK_HOURS_WIB),
        }
    }

    /// Datasets still wanted on `day`; empty when there is nothing left to look for.
    async fn wanted(self, state: &CrawlerState, day: NaiveDate) -> Vec<&'static str> {
        match self {
            Self::Harian => DAILY_RECHECK_DATASETS.to_vec(),
            Self::Sore => AFTERNOON_RECHECK_DATASETS.to_vec(),
            Self::Bulanan if monthly_is_stored(state, day).await => Vec::new(),
            Self::Bulanan => BPS_MONTHLY_DATASETS.to_vec(),
            Self::Tahunan => match &state.pool {
                Some(pool) => match newest_bps_periods(pool).await {
                    Ok(newest) => annual_datasets_pending(&newest, day.year()),
                    Err(e) => {
                        tracing::warn!(error = %e, "status data tahunan tidak terbaca; dicek lagi besok");
                        Vec::new()
                    }
                },
                None => Vec::new(),
            },
        }
    }

    fn reads(self, source: &str) -> bool {
        match self {
            Self::Harian => DAILY_RECHECK_SOURCES.contains(&source),
            Self::Sore => source == "SP2KP",
            Self::Bulanan | Self::Tahunan => source == "BPS",
        }
    }
}

/// Carry out one check; returns whether it is finished (a busy host is tried again).
async fn run_check(
    state: &CrawlerState,
    check: Check,
    (day, hour): (NaiveDate, u32),
    cancel: &CancellationToken,
) -> Result<bool, CrawlerError> {
    let datasets = check.wanted(state, day).await;
    let mut sources = active_sources(state.pool.as_ref()).await;
    sources.retain(|s| check.reads(s));
    if datasets.is_empty() || sources.is_empty() {
        tracing::info!(cek = check.name(), jam = hour, "tidak ada data yang ditunggu; pengecekan dilewati");
        return Ok(true);
    }
    tracing::info!(cek = check.name(), jam = hour, ?datasets, "pengecekan terjadwal dimulai");
    let report = state
        .orchestrator
        .clone()
        .for_check(&format!("{}{hour:02}", check.name()), &datasets)
        .run_sources(&sources, TriggerType::Scheduled, None, None, None, cancel.clone(), None)
        .await?;
    let pesan = notify_ml_pipeline(&state.config.ml_pipeline_url, &report.summaries).await;
    let baru: usize = report.summaries.iter().map(|s| s.new_count).sum();
    tracing::info!(cek = check.name(), jam = hour, baru, pesan, "pengecekan terjadwal selesai");
    Ok(report.postponed_hosts.is_empty() && !cancel.is_cancelled())
}

/// How a slot ended.
struct SlotEnd {
    finished: bool,
    /// Something was crawled; `false` when every piece had already run that day.
    crawled: bool,
}

/// Run what is still due of `slot`.
///
/// Which pieces are due is read from `crawl_runs` under the lock of each host, so neither a second instance nor a
/// restart runs a piece twice. A host that another run kept busy leaves the slot unfinished and is tried again.
async fn run_slot(state: &CrawlerState, slot: Slot, cancel: &CancellationToken) -> Result<SlotEnd, CrawlerError> {
    let mut sources = active_sources(state.pool.as_ref()).await;
    sources.retain(|s| slot.runs(s));
    if sources.is_empty() {
        return Ok(SlotEnd { finished: true, crawled: false });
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
    Ok(SlotEnd {
        finished: report.postponed_hosts.is_empty() && !cancel.is_cancelled(),
        crawled: !report.summaries.is_empty(),
    })
}

/// Day and hour (WIB).
type DayHour = (NaiveDate, u32);
/// An ended slot, with the moment it was started.
type SlotRun = (Slot, DayHour, Result<SlotEnd, CrawlerError>);

/// The newest finished run of a check, and the one that is running, each with its day and WIB hour.
#[derive(Default)]
struct CheckState {
    last: Option<(NaiveDate, u32)>,
    running: Option<(DayHour, JoinHandle<Result<bool, CrawlerError>>)>,
}

pub async fn run_scheduler_loop(state: CrawlerState, cancel: CancellationToken) {
    let mut finished: [Option<NaiveDate>; Slot::ALL.len()] = [None; Slot::ALL.len()];
    let mut last_hourly_slot: Option<String> = None;
    // Slots run next to this loop: a slot waiting for a busy host holds up neither the other slot nor the field entries.
    let mut slots: JoinSet<SlotRun> = JoinSet::new();
    let mut active: Vec<Slot> = Vec::new();
    let mut checks: [(Check, CheckState); Check::ALL.len()] = Check::ALL.map(|c| (c, CheckState::default()));

    let mut interval = tokio::time::interval(Duration::from_secs(SCHEDULER_TICK_SECONDS));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                state.readiness.shutting_down.store(true, Ordering::Release);
                while slots.join_next().await.is_some() {}
                for (_, check) in &mut checks {
                    if let Some((_, task)) = check.running.take() {
                        let _ = task.await;
                    }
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
                        Ok((slot, (day, hour), result)) => {
                            active.retain(|s| *s != slot);
                            match result {
                                Ok(SlotEnd { finished: true, crawled }) => {
                                    state.control.set_slot(slot.name(), day.to_string());
                                    for (s, done) in Slot::ALL.into_iter().zip(finished.iter_mut()) {
                                        if s == slot {
                                            *done = Some(day);
                                        }
                                    }
                                    // A run that started at 09:20 has read what the check of 09:00 would.
                                    for (check, progress) in &mut checks {
                                        if crawled && slot == Slot::Harian && matches!(check, Check::Harian | Check::Sore) {
                                            progress.last = progress.last.max(Some((day, hour)));
                                        }
                                    }
                                }
                                Ok(SlotEnd { finished: false, .. }) => {}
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
                for (check, progress) in &mut checks {
                    if progress.running.as_ref().is_some_and(|(_, task)| task.is_finished())
                        && let Some((at, task)) = progress.running.take()
                    {
                        match task.await {
                            Ok(Ok(true)) => {
                                progress.last = progress.last.max(Some(at));
                                state.control.set_slot(check.name(), format!("{}T{:02}", at.0, at.1));
                            }
                            Ok(Ok(false)) => {}
                            Ok(Err(e)) => tracing::warn!(error = %e, cek = check.name(), "pengecekan terjadwal gagal"),
                            Err(e) => tracing::error!(error = %e, cek = check.name(), "pengecekan berhenti tak terduga"),
                        }
                    }
                    let now = Utc::now();
                    let Some(at) = check.due(now).filter(|at| progress.last < Some(*at)) else {
                        continue;
                    };
                    // The daily run of the day goes first: it reads the same tables.
                    let daily_done = Slot::ALL.into_iter().zip(finished).any(|(s, d)| s == Slot::Harian && d == Some(at.0));
                    if progress.running.is_some() || !daily_done {
                        continue;
                    }
                    let (check, task_state, cancel) = (*check, state.clone(), cancel.clone());
                    let task = tokio::spawn(async move { run_check(&task_state, check, at, &cancel).await });
                    progress.running = Some((at, task));
                }
                for (slot, done) in Slot::ALL.into_iter().zip(finished) {
                    let Some(day) = slot.due(Utc::now()).filter(|day| done != Some(*day)) else {
                        continue;
                    };
                    if active.contains(&slot) {
                        continue;
                    }
                    active.push(slot);
                    let hour = to_wib(Utc::now()).hour();
                    let (state, cancel) = (state.clone(), cancel.clone());
                    slots.spawn(async move { (slot, (day, hour), run_slot(&state, slot, &cancel).await) });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crawler_core::config::source_specs::BPS_ANNUAL_KEYS;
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
    fn daily_prices_are_asked_for_again_at_seven_to_ten() {
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap_or_default();
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap_or_default();
        // 23:00 UTC on the 24th is 06:00 WIB on the 25th.
        assert_eq!(Slot::Harian.due(at("2026-12-24T23:00:00Z")), Some(day));
        assert_eq!(Check::Harian.due(at("2026-12-24T23:59:00Z")), None);
        for (utc, hour) in [(0, 7), (1, 8), (2, 9), (3, 10), (9, 10)] {
            assert_eq!(Check::Harian.due(at(&format!("2026-12-25T{utc:02}:00:30Z"))), Some((day, hour)));
        }
        assert_eq!(Check::Tahunan.due(at("2026-12-25T06:59:00Z")), None);
        assert_eq!(Check::Tahunan.due(at("2026-12-25T07:00:00Z")), Some((day, 14)));
        for source in DAILY_SOURCE_ORDER {
            assert!(!Check::Harian.reads(source) || Slot::Harian.runs(source), "{source} has no daily run to follow");
        }
    }

    #[test]
    fn sp2kp_is_asked_again_when_it_publishes_in_the_afternoon() {
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap_or_default();
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap_or_default();
        assert_eq!(Check::Sore.due(at("2026-12-25T08:59:59Z")), None, "15:59 WIB");
        // A service that starts at 17:30 catches up on 16:00, one that starts at 23:00 only on 18:00.
        for (utc, hour) in [("09:00:00", 16), ("10:30:00", 16), ("11:00:00", 18), ("16:00:00", 18)] {
            assert_eq!(Check::Sore.due(at(&format!("2026-12-25T{utc}Z"))), Some((day, hour)), "{utc}");
        }
        assert_eq!(Check::Sore.due(at("2026-12-25T17:00:00Z")), None, "midnight WIB starts a new day");
        for source in DAILY_SOURCE_ORDER {
            assert_eq!(Check::Sore.reads(source), *source == "SP2KP", "{source}");
        }
        // The morning keeps its own hours: the afternoon must not hide a check that was missed.
        assert_eq!(Check::Harian.due(at("2026-12-25T11:00:00Z")), Some((day, 10)));
    }

    #[test]
    fn annual_tables_are_wanted_until_this_years_release_is_in() {
        let year = |y: i32| NaiveDate::from_ymd_opt(y, 1, 1).unwrap_or_default();
        let mut newest: BTreeMap<String, NaiveDate> =
            BPS_ANNUAL_KEYS.iter().map(|(_, key, lag)| ((*key).to_string(), year(2026 - lag))).collect();
        assert!(annual_datasets_pending(&newest, 2026).is_empty());
        // On 1 January everything is due again, each dataset once.
        let all = annual_datasets_pending(&newest, 2027);
        assert_eq!(
            all,
            ["bps_neraca", "bps_tenaga_kerja", "bps_konsumsi_pendapatan", "bps_pertanian", "bps_kehutanan", "bps_perikanan"]
        );
        for key in ["pdrb_adhb", "pdrb_adhk"] {
            newest.insert(key.into(), year(2026));
        }
        assert!(annual_datasets_pending(&newest, 2027).contains(&"bps_neraca"), "one of its tables is still missing");
        newest.insert("pertumbuhan_ekonomi".into(), year(2026));
        assert!(!annual_datasets_pending(&newest, 2027).contains(&"bps_neraca"));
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

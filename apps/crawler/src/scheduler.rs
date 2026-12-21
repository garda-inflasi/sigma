//! Daily (06:00 WIB) & hourly (`LAPANGAN` via `ml.v_raw_harga`) background scheduler.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::{FixedOffset, Timelike, Utc};
use crawler_core::domain::TriggerType;
use pg_shared::latest_successful_crawl_date;
use tokio_util::sync::CancellationToken;

use crate::adapters::active_sources;
use crate::adapters::field_entries::sync_field_entries;
use crate::orchestrator::{CrawlOrchestrator, notify_ml_pipeline};
use crate::state::CrawlerState;

pub const DAILY_RUN_HOUR_WIB: u32 = 6;
pub const SCHEDULER_TICK_SECONDS: u64 = 30;

pub async fn run_scheduler_loop(state: CrawlerState, cancel: CancellationToken) {
    let mut last_daily_slot: Option<String> = None;
    let mut last_hourly_slot: Option<String> = None;

    if let Some(pool) = &state.pool
        && let Ok(Some(dt)) = latest_successful_crawl_date(pool, "BPS_TABLES").await
    {
        let slot = dt.format("%Y-%m-%d").to_string();
        state.control.set_slot("harian", slot.clone());
        last_daily_slot = Some(slot);
    }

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
                let now = Utc::now();
                let local_wib = match FixedOffset::east_opt(7 * 3600) {
                    Some(tz) => now.with_timezone(&tz),
                    None => now.fixed_offset(),
                };
                let daily_slot = local_wib.date_naive().format("%Y-%m-%d").to_string();
                let hourly_slot = local_wib.format("%Y-%m-%dT%H").to_string();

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

                if local_wib.hour() >= DAILY_RUN_HOUR_WIB
                    && last_daily_slot.as_deref() != Some(daily_slot.as_str())
                {
                    let sources = active_sources(state.pool.as_ref()).await;
                    if sources.is_empty() {
                        tracing::info!("semua sumber dijeda; crawl harian dilewati");
                        last_daily_slot = Some(daily_slot);
                        continue;
                    }
                    let orch = CrawlOrchestrator::new(
                        state.config.clone(),
                        state.writer.clone(),
                        state.pool.clone(),
                    );
                    match orch
                        .run_sources(&sources, TriggerType::Scheduled, None, None, None, cancel.clone(), None)
                        .await
                    {
                        Ok(summaries) => {
                            state.control.set_slot("harian", daily_slot.clone());
                            last_daily_slot = Some(daily_slot);
                            notify_ml_pipeline(&state.config.ml_pipeline_url, &summaries).await;
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "crawl harian terjadwal gagal");
                        }
                    }
                }
            }
        }
    }
}

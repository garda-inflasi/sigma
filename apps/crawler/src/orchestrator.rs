//! Fault-isolated multi-source crawl orchestrator with canonical PG advisory lock,
//! SHA-256 deduplication, Zone 1 ZSTD Parquet writes, `public.crawl_runs` upsert,
//! and best-effort `ml-worker:8092/run` trigger.

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use crawler_core::domain::{
    CrawlerError, DatasetDefinition, FetchOutcome, HttpTransport, RunSummary, SourceStatus,
    TriggerType,
};
use crawler_core::schema::compute_captures_sha256;
use pg_shared::{CrawlDetails, CrawlRunUpsert, has_duplicate_source_sha, try_lock_crawler_job, upsert_crawl_run};
use serde::Serialize;
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

use crate::adapters::{DEFAULT_ACTIVE_SOURCES, create_adapter};
use crate::config::CrawlerConfig;
use crate::polite_http::{PoliteHttpClient, PoliteHttpConfig};
use crate::publish::{publish_indicators, publish_points, unmapped_of};
use crate::storage::Zone1ParquetWriter;

pub type ProgressFn<'a> = dyn Fn(&str, &str, usize, usize, Option<&RunSummary>) + Send + Sync + 'a;

fn wib_date(now_utc: DateTime<Utc>) -> NaiveDate {
    match FixedOffset::east_opt(7 * 3600) {
        Some(tz) => now_utc.with_timezone(&tz).date_naive(),
        None => now_utc.date_naive(),
    }
}

/// Body of `POST ml-worker:8092/run`: the crawl run that produced new raw data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MlTrigger {
    pub raw_key: String,
    pub sumber: String,
    pub dataset: String,
    pub run_id: String,
}

/// Sources the training cycle is built on, most important first.
const ML_TRIGGER_PRIORITY: &[&str] = &["PIHPS", "SP2KP", "BAPANAS", "LAPANGAN", "OPEN_METEO"];

/// Pick the run that justifies a training cycle, or `None` when the crawl stored nothing new.
pub fn select_ml_trigger(summaries: &[RunSummary]) -> Option<MlTrigger> {
    let rank = |s: &RunSummary| {
        ML_TRIGGER_PRIORITY
            .iter()
            .position(|src| *src == s.source_code)
            .unwrap_or(ML_TRIGGER_PRIORITY.len())
    };
    let best = summaries.iter().filter(|s| s.has_new_data()).min_by_key(|s| rank(s))?;
    Some(MlTrigger {
        raw_key: best.parquet_key.clone()?,
        sumber: best.source_code.clone(),
        dataset: best.dataset_name.clone(),
        run_id: best.run_id.clone(),
    })
}

/// Trigger `ml-worker` after a crawl, for manual and scheduled runs alike.
///
/// Best effort: the result is a log line for the operator, never a crawl failure.
pub async fn notify_ml_pipeline(base_url: &str, summaries: &[RunSummary]) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return "[INFO] ML tidak dipicu: ML_PIPELINE_SERVICE_URL kosong".into();
    }
    let Some(trigger) = select_ml_trigger(summaries) else {
        tracing::info!("ml-worker tidak dipicu: crawl tidak menghasilkan data baru");
        return "[INFO] ML tidak dipicu: tidak ada data baru dari crawl ini".into();
    };
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(5)).build() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "ml-worker tidak dipicu: gagal init HTTP client");
            return "[INFO] ML tidak dipicu: klien HTTP gagal dibuat".into();
        }
    };
    let url = format!("{base}/run");
    let origin = format!("{}/{}", trigger.sumber, trigger.dataset);
    match client.post(&url).json(&trigger).send().await {
        Ok(resp) if resp.status().is_success() => {
            tracing::info!(status = %resp.status(), %url, run_id = %trigger.run_id, "ml-worker pipeline triggered");
            format!("[INFO] ML dipicu oleh data baru {origin}")
        }
        Ok(resp) if resp.status() == reqwest::StatusCode::CONFLICT => {
            tracing::info!(%url, run_id = %trigger.run_id, "ml-worker sedang berjalan; pemicu dilewati");
            format!("[INFO] ML sedang berjalan; data baru {origin} dibaca pada siklus berikutnya")
        }
        Ok(resp) => {
            tracing::warn!(status = %resp.status(), %url, run_id = %trigger.run_id, "ml-worker menolak pemicu");
            format!("[INFO] ML menolak pemicu {origin} (HTTP {})", resp.status().as_u16())
        }
        Err(e) => {
            tracing::warn!(error = %e, %url, "ml-worker tidak terjangkau");
            format!("[INFO] ML tidak terjangkau; data baru {origin} dibaca pada siklus terjadwal")
        }
    }
}

/// Operator-facing run message: counts plus the first concrete failure reason.
fn build_run_message(outcome: &FetchOutcome) -> String {
    let mut parts = vec![format!("baru {}", outcome.points.len())];
    if !outcome.rejected_counts.is_empty() {
        let rej: Vec<String> = outcome.rejected_counts.iter().map(|(k, v)| format!("{k}={v}")).collect();
        parts.push(format!("ditolak {}", rej.join(", ")));
    }
    if outcome.failed_count > 0 {
        parts.push(format!(
            "gagal {}/{}",
            outcome.failed_count,
            outcome.request_count.max(outcome.failed_count)
        ));
    }
    if let Some(first) = outcome.warnings.first() {
        let label = if outcome.warnings.len() > 1 { "contoh" } else { "catatan" };
        parts.push(format!("{label}: {first}"));
    }
    parts.join("; ")
}

/// Where a run's Parquet landed; empty when the run stored nothing.
#[derive(Debug, Default)]
struct StoredObject {
    s3_prefix: String,
    sha256: String,
}

#[derive(Debug, Clone)]
pub struct CrawlOrchestrator {
    cfg: CrawlerConfig,
    writer: Zone1ParquetWriter,
    pool: Option<PgPool>,
    force: bool,
}

/// What becomes of a crawl whose source payload an earlier run has already stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Duplicate {
    /// New data, or a payload stored nowhere yet in this bucket.
    No,
    /// Recorded as `SKIPPED_DUPLICATE`, nothing written.
    Skip,
    /// Forced: written again and recorded as `FRESH`, without counting as new data for training.
    Rewrite,
}

fn duplicate_verdict(already_stored: bool, force: bool) -> Duplicate {
    match (already_stored, force) {
        (false, _) => Duplicate::No,
        (true, false) => Duplicate::Skip,
        (true, true) => Duplicate::Rewrite,
    }
}

const FORCED_IDENTICAL: &str = "dipaksa ulang: data sumber identik dengan yang sudah tersimpan";

impl CrawlOrchestrator {
    pub fn new(cfg: CrawlerConfig, writer: Zone1ParquetWriter, pool: Option<PgPool>) -> Self {
        Self { cfg, writer, pool, force: false }
    }

    /// Store every dataset as a new `FRESH` run even when its source payload is unchanged.
    #[must_use]
    pub fn with_force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn run_sources(
        &self,
        sources: &[String],
        trigger: TriggerType,
        regions: Option<Vec<String>>,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
        cancel: CancellationToken,
        on_progress: Option<&ProgressFn<'_>>,
    ) -> Result<Vec<RunSummary>, CrawlerError> {
        let now_utc = Utc::now();
        let crawl_day = wib_date(now_utc);
        let crawl_date_str = crawl_day.format("%Y-%m-%d").to_string();

        let selected: Vec<String> = if sources.is_empty() {
            DEFAULT_ACTIVE_SOURCES.iter().map(|s| (*s).to_string()).collect()
        } else {
            let mut seen = BTreeSet::new();
            sources
                .iter()
                .map(|s| s.trim().to_ascii_uppercase())
                .filter(|s| !s.is_empty() && seen.insert(s.clone()))
                .collect()
        };

        // Optional PG advisory lock per run trigger (non-blocking).
        let mut _lock_tx = if let Some(pool) = &self.pool {
            let mut tx = pool
                .begin()
                .await
                .map_err(|e| CrawlerError::HttpFetch(format!("begin lock tx gagal: {e}")))?;
            let acquired = try_lock_crawler_job(&mut tx, trigger.as_str())
                .await
                .map_err(|e| CrawlerError::HttpFetch(format!("lock crawler gagal: {e}")))?;
            if !acquired {
                return Err(CrawlerError::HttpFetch(
                    "kunci crawler sedang dipakai proses lain".into(),
                ));
            }
            Some(tx)
        } else {
            None
        };

        let mut plan = Vec::new();
        for src in &selected {
            let adapter = create_adapter(src, &self.cfg, regions.clone())?;
            for ds in adapter.list_datasets() {
                plan.push((src.clone(), ds));
            }
        }
        let total = plan.len();

        let http_cfg = PoliteHttpConfig::production(
            self.cfg.user_agent.clone(),
            self.cfg.request_delay_ms,
            self.cfg.api_skip_robots_hosts.clone(),
            self.cfg.secrets(),
        );
        let client = PoliteHttpClient::new(http_cfg, cancel.clone())?;
        let mut summaries = Vec::with_capacity(total);

        for (idx, (src, ds)) in plan.into_iter().enumerate() {
            if cancel.is_cancelled() {
                break;
            }
            if let Some(cb) = on_progress {
                cb(&src, &ds.name, idx, total, None);
            }
            let adapter = match create_adapter(&src, &self.cfg, regions.clone()) {
                Ok(a) => a,
                Err(e) => {
                    let s = RunSummary {
                        run_id: format!("{crawl_date_str}:{src}:{}:{}", ds.name, trigger.as_str()),
                        source_code: src.clone(),
                        dataset_name: ds.name.clone(),
                        crawl_date: crawl_date_str.clone(),
                        status: SourceStatus::Error,
                        new_count: 0,
                        carried_forward_count: 0,
                        last_available_date: None,
                        message: client.redact_secrets(&e.to_string()),
                        parquet_key: None,
                        identical_to_stored: false,
                    };
                    if let Some(cb) = on_progress {
                        cb(&src, &ds.name, idx + 1, total, Some(&s));
                    }
                    summaries.push(s);
                    continue;
                }
            };
            let summary = self
                .run_one_dataset(
                    adapter.as_ref(),
                    &ds,
                    &client,
                    now_utc,
                    crawl_day,
                    &crawl_date_str,
                    trigger,
                    start_date,
                    end_date,
                )
                .await;
            if let Some(cb) = on_progress {
                cb(&src, &ds.name, idx + 1, total, Some(&summary));
            }
            summaries.push(summary);
        }

        if let Some(tx) = _lock_tx.take()
            && let Err(e) = tx.commit().await
        {
            tracing::warn!(error = %e, "gagal commit lock tx crawler");
        }

        Ok(summaries)
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_one_dataset(
        &self,
        adapter: &dyn crawler_core::domain::SourceAdapter,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        started_at: DateTime<Utc>,
        crawl_day: NaiveDate,
        crawl_date_str: &str,
        trigger: TriggerType,
        start_date: Option<NaiveDate>,
        end_date: Option<NaiveDate>,
    ) -> RunSummary {
        let src = adapter.source_code();
        let run_id = format!(
            "{}T{}:{src}:{}:{}",
            crawl_date_str,
            started_at.format("%H%M%S"),
            ds.name,
            trigger.as_str()
        );
        let is_backfill = matches!(trigger, TriggerType::Backfill);

        let outcomes_res = if is_backfill {
            let s = start_date.unwrap_or_else(|| crawl_day - chrono::Duration::days(30));
            let e = end_date.unwrap_or(crawl_day);
            adapter.fetch_backfill(ds, client, s, e).await
        } else {
            adapter.fetch_daily(ds, client, crawl_day).await
        };

        let outcomes = match outcomes_res {
            Ok(o) => o,
            Err(e) => {
                let msg = client.redact_secrets(&e.to_string());
                let summary = RunSummary {
                    run_id: run_id.clone(),
                    source_code: src.into(),
                    dataset_name: ds.name.clone(),
                    crawl_date: crawl_date_str.into(),
                    status: SourceStatus::Error,
                    new_count: 0,
                    carried_forward_count: 0,
                    last_available_date: None,
                    message: msg.clone(),
                    parquet_key: None,
                    identical_to_stored: false,
                };
                self.record_pg(&summary, crawl_day, started_at, trigger, StoredObject::default(), "", CrawlDetails::default()).await;
                return summary;
            }
        };

        let mut merged = FetchOutcome::default();
        for o in outcomes {
            merged.merge(o);
        }

        if let Some(reason) = merged.skipped_reason.clone() {
            let summary = RunSummary {
                run_id: run_id.clone(),
                source_code: src.into(),
                dataset_name: ds.name.clone(),
                crawl_date: crawl_date_str.into(),
                status: SourceStatus::Skipped,
                new_count: 0,
                carried_forward_count: 0,
                last_available_date: None,
                message: client.redact_secrets(&reason),
                parquet_key: None,
                identical_to_stored: false,
            };
            self.record_pg(&summary, crawl_day, started_at, trigger, StoredObject::default(), "", CrawlDetails::default()).await;
            return summary;
        }

        // Also for a duplicate crawl: the upsert is idempotent, and a new database has to be filled from it.
        let details = CrawlDetails {
            silver: self.publish(src, &run_id, &merged).await,
            unmapped: unmapped_of(src, &merged.points),
            rejected: merged.rejected_counts.iter().map(|(k, v)| (k.clone(), *v as u64)).collect(),
        };

        let source_sha = if merged.raw_captures.is_empty() {
            String::new()
        } else {
            compute_captures_sha256(&merged.raw_captures).unwrap_or_default()
        };

        // A partly failed run is never a duplicate: the missing regions still have to be fetched.
        let already_stored = !source_sha.is_empty()
            && !is_backfill
            && merged.failed_count == 0
            && match &self.pool {
                Some(pool) => matches!(
                    has_duplicate_source_sha(pool, src, &ds.name, &source_sha, &self.writer.storage_root()).await,
                    Ok(true)
                ),
                None => false,
            };
        let duplicate = duplicate_verdict(already_stored, self.force);
        if duplicate == Duplicate::Skip {
            let summary = RunSummary {
                run_id,
                source_code: src.into(),
                dataset_name: ds.name.clone(),
                crawl_date: crawl_date_str.into(),
                status: SourceStatus::SkippedDuplicate,
                new_count: 0,
                carried_forward_count: 0,
                last_available_date: merged.points.iter().map(|p| p.period).max(),
                message: "data sumber identik dengan yang sudah tersimpan".into(),
                parquet_key: None,
                identical_to_stored: false,
            };
            self.record_pg(&summary, crawl_day, started_at, trigger, StoredObject::default(), &source_sha, details)
                .await;
            return summary;
        }

        let mut stored = StoredObject::default();
        let mut parquet_key = None;
        let mut last_date = merged.points.iter().map(|p| p.period).max();

        if !merged.points.is_empty() && self.writer.has_backend() {
            match self
                .writer
                .write_run(
                    &run_id,
                    src,
                    &ds.name,
                    crawl_date_str,
                    Utc::now(),
                    &merged.points,
                    is_backfill,
                )
                .await
            {
                Ok(res) => {
                    stored = StoredObject { s3_prefix: res.s3_prefix, sha256: res.payload_sha256 };
                    parquet_key = Some(res.parquet_key);
                    last_date = res.last_available_date;
                    metrics::counter!("crawler_parquet_rows_total", "source" => src.to_string())
                        .increment(res.row_count as u64);
                }
                Err(e) => {
                    let msg = client.redact_secrets(&format!("tulis Parquet gagal: {e}"));
                    let summary = RunSummary {
                        run_id,
                        source_code: src.into(),
                        dataset_name: ds.name.clone(),
                        crawl_date: crawl_date_str.into(),
                        status: SourceStatus::Error,
                        new_count: 0,
                        carried_forward_count: 0,
                        // Nothing was stored, so this run vouches for no data date.
                        last_available_date: None,
                        message: msg,
                        parquet_key: None,
                        identical_to_stored: false,
                    };
                    self.record_pg(&summary, crawl_day, started_at, trigger, StoredObject::default(), "", CrawlDetails::default()).await;
                    return summary;
                }
            }
        }

        let status = if !merged.points.is_empty() {
            SourceStatus::Fresh
        } else if merged.failed_count > 0 {
            SourceStatus::Error
        } else {
            SourceStatus::StaleCarriedForward
        };
        let identical = duplicate == Duplicate::Rewrite;
        let message = build_run_message(&merged);
        let message = if identical { format!("{FORCED_IDENTICAL}. {message}") } else { message };
        let summary = RunSummary {
            run_id,
            source_code: src.into(),
            dataset_name: ds.name.clone(),
            crawl_date: crawl_date_str.into(),
            status,
            new_count: merged.points.len(),
            carried_forward_count: 0,
            last_available_date: last_date,
            message: client.redact_secrets(&message),
            parquet_key,
            identical_to_stored: identical,
        };
        self.record_pg(&summary, crawl_day, started_at, trigger, stored, &source_sha, details)
            .await;
        summary
    }

    /// Rows stored. Best effort: a failed publish is reported in the log and never loses the crawl itself.
    ///
    /// BPS indicators also go to `indikator_makro`; those rows are logged, not counted, so `silver` keeps meaning the
    /// price, weather and inflation tables.
    async fn publish(&self, src: &str, run_id: &str, merged: &FetchOutcome) -> u64 {
        let Some(pool) = &self.pool else {
            return 0;
        };
        match publish_indicators(pool, src, run_id, &merged.points).await {
            Ok(Some(rows)) => {
                metrics::counter!("crawler_indicator_rows_total", "source" => src.to_string()).increment(rows);
                tracing::info!(source = src, run_id, rows, "indikator diterbitkan ke indikator_makro");
            }
            Ok(None) => {}
            Err(e) => tracing::error!(source = src, run_id, error = %e, "gagal menerbitkan indikator_makro"),
        }
        match publish_points(pool, src, &merged.points).await {
            Ok(Some(rows)) => {
                metrics::counter!("crawler_published_rows_total", "source" => src.to_string()).increment(rows);
                tracing::info!(source = src, run_id, rows, "data resmi diterbitkan ke tabel aplikasi");
                rows
            }
            Ok(None) => 0,
            Err(e) => {
                tracing::error!(source = src, run_id, error = %e, "gagal menerbitkan data resmi");
                0
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_pg(
        &self,
        summary: &RunSummary,
        crawl_day: NaiveDate,
        started_at: DateTime<Utc>,
        trigger: TriggerType,
        stored: StoredObject,
        source_sha: &str,
        details: CrawlDetails,
    ) {
        let Some(pool) = &self.pool else {
            return;
        };
        let rec = CrawlRunUpsert {
            run_id: summary.run_id.clone(),
            crawler: crawler_core::CRAWLER_NAME.into(),
            source_code: summary.source_code.clone(),
            dataset_name: summary.dataset_name.clone(),
            crawl_date: crawl_day,
            started_at,
            finished_at: Some(Utc::now()),
            status: summary.status.as_pg_crawl_run_status().into(),
            new_count: summary.new_count as i32,
            carried_forward_count: summary.carried_forward_count as i32,
            last_available_date: summary.last_available_date,
            s3_prefix: stored.s3_prefix,
            schema_version: crawler_core::SCHEMA_VERSION.into(),
            payload_sha256: stored.sha256,
            source_sha256: source_sha.into(),
            message: summary.message.clone(),
            trigger: trigger.as_str().into(),
            details,
        };
        if let Err(e) = upsert_crawl_run(pool, &rec).await {
            tracing::warn!(error = %e, run_id = %summary.run_id, "gagal upsert public.crawl_runs");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str, status: SourceStatus, new_count: usize) -> RunSummary {
        RunSummary {
            run_id: format!("run-{source}"),
            source_code: source.into(),
            dataset_name: "ds".into(),
            crawl_date: "2026-12-21".into(),
            status,
            new_count,
            carried_forward_count: 0,
            last_available_date: None,
            message: String::new(),
            parquet_key: (new_count > 0).then(|| format!("raw/{source}.parquet")),
            identical_to_stored: false,
        }
    }

    #[test]
    fn a_stored_payload_is_skipped_unless_forced() {
        assert_eq!(duplicate_verdict(false, false), Duplicate::No);
        assert_eq!(duplicate_verdict(false, true), Duplicate::No);
        assert_eq!(duplicate_verdict(true, false), Duplicate::Skip);
        assert_eq!(duplicate_verdict(true, true), Duplicate::Rewrite);
    }

    #[test]
    fn a_forced_rewrite_of_identical_data_does_not_retrain() {
        let mut forced = run("PIHPS", SourceStatus::Fresh, 170);
        forced.identical_to_stored = true;
        assert!(!forced.has_new_data());
        assert_eq!(select_ml_trigger(std::slice::from_ref(&forced)), None);
        // Next to it, a source with changed data still triggers training.
        let changed = run("BMKG", SourceStatus::Fresh, 74);
        assert_eq!(select_ml_trigger(&[forced, changed]).map(|t| t.sumber), Some("BMKG".into()));
    }

    #[test]
    fn ml_is_triggered_only_by_new_data_and_prefers_prices() {
        let nothing_new = [
            run("PIHPS", SourceStatus::SkippedDuplicate, 0),
            run("BMKG", SourceStatus::Skipped, 0),
            run("OPEN_METEO", SourceStatus::Error, 0),
            run("LAPANGAN", SourceStatus::Fresh, 0),
        ];
        assert_eq!(select_ml_trigger(&nothing_new), None);

        let mixed = [run("OPEN_METEO", SourceStatus::Fresh, 9), run("PIHPS", SourceStatus::Fresh, 5)];
        let trigger = select_ml_trigger(&mixed).map(|t| (t.sumber, t.raw_key, t.run_id));
        assert_eq!(trigger, Some(("PIHPS".into(), "raw/PIHPS.parquet".into(), "run-PIHPS".into())));
    }

    #[test]
    fn failed_run_message_names_the_first_reason() {
        let outcome = FetchOutcome {
            request_count: 23,
            failed_count: 23,
            warnings: vec!["1101: HTTP 301 dari https://a (dialihkan ke https://b)".into(), "1102: x".into()],
            ..FetchOutcome::default()
        };
        assert_eq!(
            build_run_message(&outcome),
            "baru 0; gagal 23/23; contoh: 1101: HTTP 301 dari https://a (dialihkan ke https://b)"
        );
    }
}

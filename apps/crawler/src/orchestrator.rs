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
use crawler_core::schema::compute_payload_sha256;
use pg_shared::{CrawlRunUpsert, has_duplicate_payload_sha, try_lock_crawler_job, upsert_crawl_run};
use serde_json::json;
use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

use crate::adapters::{DEFAULT_ACTIVE_SOURCES, create_adapter};
use crate::config::CrawlerConfig;
use crate::polite_http::{PoliteHttpClient, PoliteHttpConfig};
use crate::storage::Zone1ParquetWriter;

pub type ProgressFn<'a> = dyn Fn(&str, &str, usize, usize, Option<&RunSummary>) + Send + Sync + 'a;

fn wib_date(now_utc: DateTime<Utc>) -> NaiveDate {
    match FixedOffset::east_opt(7 * 3600) {
        Some(tz) => now_utc.with_timezone(&tz).date_naive(),
        None => now_utc.date_naive(),
    }
}

/// Best-effort notification to `ml-worker` (`/run`) after crawl completes.
pub async fn notify_ml_pipeline(base_url: &str) {
    let base = base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return;
    }
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(5)).build() {
        Ok(c) => c,
        Err(e) => {
            tracing::debug!(error = %e, "skip notify ml-worker: gagal init HTTP client");
            return;
        }
    };
    let url = format!("{base}/run");
    match client.post(&url).json(&json!({})).send().await {
        Ok(resp) => tracing::info!(status = %resp.status(), %url, "ml-worker pipeline triggered"),
        Err(e) => tracing::info!(error = %e, %url, "ml-worker auto-trigger skipped"),
    }
}

#[derive(Debug, Clone)]
pub struct CrawlOrchestrator {
    cfg: CrawlerConfig,
    writer: Zone1ParquetWriter,
    pool: Option<PgPool>,
}

impl CrawlOrchestrator {
    pub fn new(cfg: CrawlerConfig, writer: Zone1ParquetWriter, pool: Option<PgPool>) -> Self {
        Self { cfg, writer, pool }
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
                };
                self.record_pg(&summary, crawl_day, started_at, trigger, "", "").await;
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
                status: SourceStatus::Error,
                new_count: 0,
                carried_forward_count: 0,
                last_available_date: None,
                message: client.redact_secrets(&reason),
            };
            self.record_pg(&summary, crawl_day, started_at, trigger, "", "").await;
            return summary;
        }

        // Compute deterministic payload hash for deduplication check.
        let payload_hash = merged
            .raw_captures
            .first()
            .and_then(|cap| compute_payload_sha256(&cap.payload).ok())
            .unwrap_or_default();

        if !payload_hash.is_empty()
            && !is_backfill
            && let Some(pool) = &self.pool
            && let Ok(true) = has_duplicate_payload_sha(pool, src, &ds.name, &payload_hash).await
        {
            let msg = "SKIPPED_DUPLICATE: payload identik sudah tersimpan";
            let summary = RunSummary {
                run_id,
                source_code: src.into(),
                dataset_name: ds.name.clone(),
                crawl_date: crawl_date_str.into(),
                status: SourceStatus::Fresh,
                new_count: 0,
                carried_forward_count: 0,
                last_available_date: merged.points.iter().map(|p| p.period).max(),
                message: msg.into(),
            };
            return summary;
        }

        let mut s3_prefix = String::new();
        let mut final_sha = payload_hash;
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
                    s3_prefix = res.s3_prefix;
                    final_sha = res.payload_sha256;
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
                        last_available_date: last_date,
                        message: msg,
                    };
                    self.record_pg(&summary, crawl_day, started_at, trigger, "", "").await;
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
        let mut message_parts = vec![format!("baru {}", merged.points.len())];
        if !merged.rejected_counts.is_empty() {
            let rej: Vec<String> = merged
                .rejected_counts
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            message_parts.push(format!("ditolak {}", rej.join(", ")));
        }
        if !merged.warnings.is_empty() {
            message_parts.push(format!("warn {}", merged.warnings.len()));
        }

        let summary = RunSummary {
            run_id,
            source_code: src.into(),
            dataset_name: ds.name.clone(),
            crawl_date: crawl_date_str.into(),
            status,
            new_count: merged.points.len(),
            carried_forward_count: 0,
            last_available_date: last_date,
            message: client.redact_secrets(&message_parts.join("; ")),
        };
        self.record_pg(&summary, crawl_day, started_at, trigger, &s3_prefix, &final_sha)
            .await;
        summary
    }

    async fn record_pg(
        &self,
        summary: &RunSummary,
        crawl_day: NaiveDate,
        started_at: DateTime<Utc>,
        trigger: TriggerType,
        s3_prefix: &str,
        sha256: &str,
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
            s3_prefix: s3_prefix.into(),
            schema_version: crawler_core::SCHEMA_VERSION.into(),
            payload_sha256: sha256.into(),
            message: summary.message.clone(),
            trigger: trigger.as_str().into(),
        };
        if let Err(e) = upsert_crawl_run(pool, &rec).await {
            tracing::warn!(error = %e, run_id = %summary.run_id, "gagal upsert public.crawl_runs");
        }
    }
}

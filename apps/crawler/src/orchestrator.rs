//! Fault-isolated multi-source crawl orchestrator with canonical PG advisory lock,
//! SHA-256 and row-level deduplication (`public.crawl_data_keys`), resumable backfills,
//! Zone 1 ZSTD Parquet writes, `public.crawl_runs` upsert, and best-effort `ml-worker:8092/run` trigger.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use crawler_core::domain::{
    BLOCKED_CAPTCHA, CrawlerError, DatasetDefinition, FetchOutcome, Frequency, HttpTransport, RunSummary, SourceAdapter,
    SourceStatus, TriggerType,
};
use crawler_core::incremental::{CrawlChunk, DedupSummary, RowKey, dedup_points, rolling_window};
use crawler_core::schema::compute_captures_sha256;
use pg_shared::{
    CrawlDetails, CrawlRunUpsert, DatasetScope, commit_run_with_keys, finish_backfill_chunk, finished_backfill_chunks,
    has_duplicate_source_sha, load_data_keys, try_lock_crawler_job, upsert_crawl_run,
};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use tokio_util::sync::CancellationToken;

use crate::adapters::{DEFAULT_ACTIVE_SOURCES, create_adapter, first_published_day};
use crate::config::CrawlerConfig;
use crate::polite_http::{PoliteHttpClient, PoliteHttpConfig};
use crate::publish::{publish_indicators, publish_points, publish_regional_prices, unmapped_of};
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

/// Changed values of a stored row are written again; the newest run wins when the data is read.
const ALLOW_REVISION: bool = true;
/// Longest wait for another run that is storing the same dataset.
const WRITE_LOCK_WAIT: Duration = Duration::from_secs(120);
/// Pieces of one source in a row that may fail before the rest is left for the next run.
const MAX_FAILED_CHUNKS: usize = 2;

/// Operator-facing run message: counts plus the first concrete failure reason.
fn build_run_message(outcome: &FetchOutcome, dedup: DedupSummary) -> String {
    let mut parts = vec![format!("baru {}", dedup.baru)];
    if dedup.revisi > 0 {
        parts.push(format!("revisi {}", dedup.revisi));
    }
    if dedup.duplikat > 0 {
        parts.push(format!("dilewati {} (sudah tersimpan)", dedup.duplikat));
    }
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

/// One piece of the plan of a run.
struct PlannedChunk {
    adapter: usize,
    dataset: DatasetDefinition,
    /// `None` for the only piece of a daily run, which keeps the plain run id.
    chunk: Option<CrawlChunk>,
}

/// What a run is, shared by all its pieces.
#[derive(Clone, Copy)]
struct RunContext {
    started_at: DateTime<Utc>,
    crawl_day: NaiveDate,
    trigger: TriggerType,
}

impl RunContext {
    fn crawl_date(&self) -> String {
        self.crawl_day.format("%Y-%m-%d").to_string()
    }

    fn is_backfill(&self) -> bool {
        matches!(self.trigger, TriggerType::Backfill)
    }

    fn run_id(&self, src: &str, dataset: &str, chunk: Option<&CrawlChunk>) -> String {
        let base = format!(
            "{}T{}:{src}:{dataset}:{}",
            self.crawl_date(),
            self.started_at.format("%H%M%S"),
            self.trigger.as_str()
        );
        match chunk {
            Some(c) => format!("{base}:{}", c.id_suffix()),
            None => base,
        }
    }

    /// A run that stored nothing yet, to be filled in.
    fn summary(&self, run_id: &str, src: &str, dataset: &str, status: SourceStatus, message: String) -> RunSummary {
        RunSummary {
            run_id: run_id.into(),
            source_code: src.into(),
            dataset_name: dataset.into(),
            crawl_date: self.crawl_date(),
            status,
            new_count: 0,
            carried_forward_count: 0,
            duplicate_count: 0,
            last_available_date: None,
            message,
            parquet_key: None,
            identical_to_stored: false,
        }
    }
}

/// Drop daily figures outside the rolling window; monthly and annual ones have no day to compare.
fn keep_window(outcome: &mut FetchOutcome, today: NaiveDate) {
    let (from, to) = rolling_window(today);
    outcome.points.retain(|p| p.series.frequency != Frequency::Daily || (from..=to).contains(&p.period));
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
        let ctx = RunContext { started_at: now_utc, crawl_day: wib_date(now_utc), trigger };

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

        let http_cfg = PoliteHttpConfig {
            bearer_tokens: self.cfg.bearer_tokens(),
            ..PoliteHttpConfig::production(
                self.cfg.user_agent.clone(),
                self.cfg.request_delay_ms,
                self.cfg.api_skip_robots_hosts.clone(),
                self.cfg.secrets(),
            )
        };
        let client = PoliteHttpClient::new(http_cfg, cancel.clone())?;

        // One adapter per source for the whole run, so its datasets share what they have already read.
        let mut adapters: Vec<Box<dyn SourceAdapter>> = Vec::with_capacity(selected.len());
        let mut plan = Vec::new();
        for src in &selected {
            let adapter = create_adapter(src, &self.cfg, regions.clone())?;
            let mut chunks = Vec::new();
            for dataset in adapter.list_datasets() {
                let index = adapters.len();
                if ctx.is_backfill() {
                    let start = start_date
                        .or_else(|| first_published_day(src))
                        .unwrap_or_else(|| ctx.crawl_day - chrono::Duration::days(30));
                    let end = end_date.unwrap_or(ctx.crawl_day).min(ctx.crawl_day);
                    let done = self.finished_chunks(src, &dataset.name).await?;
                    chunks.extend(
                        adapter
                            .backfill_chunks(&dataset, start, end)
                            .into_iter()
                            .filter(|c| !done.contains(&c.id_suffix()))
                            .map(|c| PlannedChunk { adapter: index, dataset: dataset.clone(), chunk: Some(c) }),
                    );
                } else {
                    let daily = adapter.daily_chunks(&dataset, ctx.crawl_day);
                    let single = daily.len() == 1;
                    chunks.extend(daily.into_iter().map(|c| PlannedChunk {
                        adapter: index,
                        dataset: dataset.clone(),
                        chunk: (!single).then_some(c),
                    }));
                }
            }
            if chunks.iter().all(|c| c.chunk.as_ref().is_some_and(|c| c.part.is_empty())) {
                // Newest months of every dataset first, so datasets that share answers follow each other.
                chunks.sort_by_key(|c| std::cmp::Reverse(c.chunk.as_ref().map(|c| c.end)));
            }
            plan.extend(chunks);
            adapters.push(adapter);
        }

        let total = plan.len();
        let mut summaries = Vec::with_capacity(total);
        let mut failed_in_a_row: HashMap<usize, usize> = HashMap::new();
        let mut blocked: BTreeSet<(usize, String)> = BTreeSet::new();
        for (idx, planned) in plan.into_iter().enumerate() {
            if cancel.is_cancelled() {
                break;
            }
            let adapter = adapters[planned.adapter].as_ref();
            let (src, ds) = (adapter.source_code(), &planned.dataset);
            let given_up = failed_in_a_row.get(&planned.adapter).is_some_and(|n| *n >= MAX_FAILED_CHUNKS);
            if planned.chunk.is_some() && (given_up || blocked.contains(&(planned.adapter, ds.name.clone()))) {
                continue;
            }
            if let Some(cb) = on_progress {
                cb(src, &ds.name, idx, total, None);
            }
            let (summary, complete) = self.run_one_dataset(adapter, ds, &client, ctx, planned.chunk.as_ref()).await;
            if cancel.is_cancelled() && summary.status == SourceStatus::Error {
                break;
            }
            match summary.status {
                SourceStatus::Error => *failed_in_a_row.entry(planned.adapter).or_default() += 1,
                SourceStatus::Skipped => {
                    blocked.insert((planned.adapter, ds.name.clone()));
                }
                _ => {
                    failed_in_a_row.remove(&planned.adapter);
                }
            }
            if let (true, true, Some(chunk)) = (ctx.is_backfill(), complete, &planned.chunk) {
                self.remember_chunk(src, &ds.name, chunk, &summary.run_id).await;
            }
            if let Some(cb) = on_progress {
                cb(src, &ds.name, idx + 1, total, Some(&summary));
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

    /// Backfill pieces that are already complete; none when forced, so everything is fetched again.
    async fn finished_chunks(&self, src: &str, dataset: &str) -> Result<BTreeSet<String>, CrawlerError> {
        let Some(pool) = self.pool.as_ref().filter(|_| !self.force) else {
            return Ok(BTreeSet::new());
        };
        let root = self.writer.storage_root();
        finished_backfill_chunks(pool, DatasetScope { source_code: src, dataset_name: dataset, storage_root: &root })
            .await
            .map(|v| v.into_iter().collect())
            .map_err(|e| CrawlerError::Config(e.to_string()))
    }

    async fn remember_chunk(&self, src: &str, dataset: &str, chunk: &CrawlChunk, run_id: &str) {
        let Some(pool) = &self.pool else {
            return;
        };
        let root = self.writer.storage_root();
        let scope = DatasetScope { source_code: src, dataset_name: dataset, storage_root: &root };
        if let Err(e) = finish_backfill_chunk(pool, scope, &chunk.id_suffix(), run_id).await {
            tracing::warn!(error = %e, run_id, "titik lanjut backfill tidak tersimpan; potongan ini akan diambil lagi");
        }
    }

    /// Fetch, compare and store one dataset (or one piece of it). The flag tells whether nothing is missing.
    async fn run_one_dataset(
        &self,
        adapter: &dyn SourceAdapter,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        ctx: RunContext,
        chunk: Option<&CrawlChunk>,
    ) -> (RunSummary, bool) {
        let src = adapter.source_code();
        let run_id = ctx.run_id(src, &ds.name, chunk);
        let fetched = match chunk {
            Some(chunk) if ctx.is_backfill() => adapter.fetch_backfill_chunk(ds, client, chunk).await,
            Some(chunk) => adapter.fetch_daily_chunk(ds, client, ctx.crawl_day, chunk).await,
            None => adapter.fetch_daily(ds, client, ctx.crawl_day).await,
        };
        let mut merged = FetchOutcome::default();
        match fetched {
            Ok(outcomes) => outcomes.into_iter().for_each(|o| merged.merge(o)),
            Err(e) => {
                let message = client.redact_secrets(&e.to_string());
                let summary = ctx.summary(&run_id, src, &ds.name, SourceStatus::Error, message);
                self.record_pg(&summary, ctx, StoredObject::default(), "", CrawlDetails::default()).await;
                return (summary, false);
            }
        }
        if let Some(reason) = merged.skipped_reason.clone() {
            let message = client.redact_secrets(&reason);
            let details = CrawlDetails {
                blocked: message.contains(BLOCKED_CAPTCHA).then(|| BLOCKED_CAPTCHA.to_string()),
                ..CrawlDetails::default()
            };
            let summary = ctx.summary(&run_id, src, &ds.name, SourceStatus::Skipped, message);
            self.record_pg(&summary, ctx, StoredObject::default(), "", details).await;
            return (summary, false);
        }
        if !ctx.is_backfill() {
            keep_window(&mut merged, ctx.crawl_day);
        }
        let complete = merged.failed_count == 0;

        // Also for a duplicate crawl: the upsert is idempotent, and a new database has to be filled from it.
        let details = CrawlDetails {
            silver: self.publish(src, &run_id, &merged).await,
            unmapped: unmapped_of(src, &merged.points),
            rejected: merged.rejected_counts.iter().map(|(k, v)| (k.clone(), *v as u64)).collect(),
            blocked: merged.warnings.iter().any(|w| w.contains(BLOCKED_CAPTCHA)).then(|| BLOCKED_CAPTCHA.to_string()),
            dedup: BTreeMap::new(),
        };
        let source_sha = if merged.raw_captures.is_empty() {
            String::new()
        } else {
            compute_captures_sha256(&merged.raw_captures).unwrap_or_default()
        };

        // A partly failed run is never a duplicate: the missing regions still have to be fetched.
        let already_stored = !source_sha.is_empty()
            && !ctx.is_backfill()
            && complete
            && match &self.pool {
                Some(pool) => matches!(
                    has_duplicate_source_sha(pool, src, &ds.name, &source_sha, &self.writer.storage_root()).await,
                    Ok(true)
                ),
                None => false,
            };
        let duplicate = duplicate_verdict(already_stored, self.force);
        if duplicate == Duplicate::Skip {
            let mut summary = ctx.summary(
                &run_id,
                src,
                &ds.name,
                SourceStatus::SkippedDuplicate,
                "data sumber identik dengan yang sudah tersimpan".into(),
            );
            summary.duplicate_count = merged.points.len();
            summary.last_available_date = merged.points.iter().map(|p| p.period).max();
            self.record_pg(&summary, ctx, StoredObject::default(), &source_sha, details).await;
            return (summary, complete);
        }

        let identical = duplicate == Duplicate::Rewrite;
        match self.store(ctx, &run_id, src, ds, merged, &source_sha, details, identical, client).await {
            Ok(summary) => {
                let complete = complete && summary.status != SourceStatus::Error;
                (summary, complete)
            }
            Err(message) => {
                // Nothing was stored, so this run vouches for no data date.
                let summary = ctx.summary(&run_id, src, &ds.name, SourceStatus::Error, client.redact_secrets(&message));
                self.record_pg(&summary, ctx, StoredObject::default(), "", CrawlDetails::default()).await;
                (summary, false)
            }
        }
    }

    /// Write the rows that are not stored yet and record the run with their keys.
    ///
    /// The lock spans comparison, file and keys, so two runs of one dataset can never both store a row. The keys are
    /// committed with the run after the file exists: a crash in between leaves a file no run points to, never a key
    /// without its row.
    #[allow(clippy::too_many_arguments)]
    async fn store(
        &self,
        ctx: RunContext,
        run_id: &str,
        src: &str,
        ds: &DatasetDefinition,
        mut merged: FetchOutcome,
        source_sha: &str,
        mut details: CrawlDetails,
        identical_payload: bool,
        client: &dyn HttpTransport,
    ) -> Result<RunSummary, String> {
        let points = std::mem::take(&mut merged.points);
        let newest = points.iter().map(|p| p.period).max();
        let root = self.writer.storage_root();
        let scope = DatasetScope { source_code: src, dataset_name: &ds.name, storage_root: &root };

        let mut tx = match &self.pool {
            Some(pool) if self.writer.has_backend() && !points.is_empty() => {
                Some(self.lock_dataset(pool, src, &ds.name).await?)
            }
            _ => None,
        };
        let known = match &mut tx {
            Some(tx) => {
                let keys: Vec<RowKey> = points
                    .iter()
                    .map(|p| (p.series.series_key.clone(), p.period))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                load_data_keys(tx, scope, &keys).await.map_err(|e| e.to_string())?
            }
            None => HashMap::new(),
        };
        // A forced run writes everything again, but only counts as new data when something really changed.
        let identical = self.force
            && (identical_payload
                || (!known.is_empty() && dedup_points(points.clone(), &known, ALLOW_REVISION).fresh.is_empty()));
        let result = if self.force {
            dedup_points(points, &HashMap::new(), ALLOW_REVISION)
        } else {
            dedup_points(points, &known, ALLOW_REVISION)
        };
        drop(known);

        let mut stored = StoredObject::default();
        let mut parquet_key = None;
        if !result.fresh.is_empty() && self.writer.has_backend() {
            let res = self
                .writer
                .write_run(run_id, src, &ds.name, &ctx.crawl_date(), Utc::now(), &result.fresh, ctx.is_backfill())
                .await
                .map_err(|e| format!("tulis Parquet gagal: {e}"))?;
            stored = StoredObject { s3_prefix: res.s3_prefix, sha256: res.payload_sha256 };
            parquet_key = Some(res.parquet_key);
            metrics::counter!("crawler_parquet_rows_total", "source" => src.to_string()).increment(res.row_count as u64);
        }
        metrics::counter!("crawler_duplicate_rows_total", "source" => src.to_string())
            .increment(result.summary.duplikat as u64);

        let status = if !result.fresh.is_empty() {
            SourceStatus::Fresh
        } else if result.summary.duplikat > 0 {
            SourceStatus::SkippedDuplicate
        } else if merged.failed_count > 0 {
            SourceStatus::Error
        } else {
            SourceStatus::StaleCarriedForward
        };
        let message = build_run_message(&merged, result.summary);
        let message = if identical { format!("{FORCED_IDENTICAL}. {message}") } else { message };
        let mut summary = ctx.summary(run_id, src, &ds.name, status, client.redact_secrets(&message));
        summary.new_count = result.fresh.len();
        summary.duplicate_count = result.summary.duplikat;
        summary.last_available_date = newest;
        summary.parquet_key = parquet_key;
        summary.identical_to_stored = identical;
        details.dedup = [
            ("baru", result.summary.baru),
            ("revisi", result.summary.revisi),
            ("duplikat", result.summary.duplikat),
            ("revisi_ditolak", result.summary.revisi_ditolak),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v as u64))
        .collect();

        match tx {
            Some(tx) => {
                let written: Vec<(String, NaiveDate, String)> =
                    result.fresh_keys.into_iter().map(|k| (k.series_key, k.period, k.hash)).collect();
                let record = crawl_run_row(&summary, ctx, stored, source_sha, details);
                commit_run_with_keys(tx, scope, &record, &written, &result.seen_keys)
                    .await
                    .map_err(|e| format!("berkas tertulis, tetapi metadata run gagal disimpan: {e}"))?;
            }
            None => self.record_pg(&summary, ctx, stored, source_sha, details).await,
        }
        Ok(summary)
    }

    /// Wait until no other run is storing this dataset.
    async fn lock_dataset(&self, pool: &PgPool, src: &str, dataset: &str) -> Result<Transaction<'static, Postgres>, String> {
        let deadline = tokio::time::Instant::now() + WRITE_LOCK_WAIT;
        loop {
            let mut tx = pool.begin().await.map_err(|e| format!("mulai transaksi simpan gagal: {e}"))?;
            let scope = format!("simpan.{src}.{dataset}");
            if try_lock_crawler_job(&mut tx, &scope).await.map_err(|e| e.to_string())? {
                return Ok(tx);
            }
            drop(tx);
            if tokio::time::Instant::now() >= deadline {
                return Err(format!("dataset {src}/{dataset} masih disimpan proses lain"));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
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
        match publish_regional_prices(pool, src, &merged.points).await {
            Ok(0) => {}
            Ok(rows) => tracing::info!(source = src, run_id, rows, "harga provinsi/nasional diterbitkan"),
            Err(e) => tracing::error!(source = src, run_id, error = %e, "gagal menerbitkan harga_rata_wilayah"),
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

    async fn record_pg(
        &self,
        summary: &RunSummary,
        ctx: RunContext,
        stored: StoredObject,
        source_sha: &str,
        details: CrawlDetails,
    ) {
        let Some(pool) = &self.pool else {
            return;
        };
        let rec = crawl_run_row(summary, ctx, stored, source_sha, details);
        if let Err(e) = upsert_crawl_run(pool, &rec).await {
            tracing::warn!(error = %e, run_id = %summary.run_id, "gagal upsert public.crawl_runs");
        }
    }
}

fn crawl_run_row(
    summary: &RunSummary,
    ctx: RunContext,
    stored: StoredObject,
    source_sha: &str,
    details: CrawlDetails,
) -> CrawlRunUpsert {
    let count = |n: usize| i32::try_from(n).unwrap_or(i32::MAX);
    CrawlRunUpsert {
        run_id: summary.run_id.clone(),
        crawler: crawler_core::CRAWLER_NAME.into(),
        source_code: summary.source_code.clone(),
        dataset_name: summary.dataset_name.clone(),
        crawl_date: ctx.crawl_day,
        started_at: ctx.started_at,
        finished_at: Some(Utc::now()),
        status: summary.status.as_pg_crawl_run_status().into(),
        new_count: count(summary.new_count),
        carried_forward_count: count(summary.carried_forward_count),
        duplicate_count: count(summary.duplicate_count),
        last_available_date: summary.last_available_date,
        s3_prefix: stored.s3_prefix,
        schema_version: crawler_core::SCHEMA_VERSION.into(),
        payload_sha256: stored.sha256,
        source_sha256: source_sha.into(),
        message: summary.message.clone(),
        trigger: ctx.trigger.as_str().into(),
        details,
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
            duplicate_count: 0,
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
            build_run_message(&outcome, DedupSummary::default()),
            "baru 0; gagal 23/23; contoh: 1101: HTTP 301 dari https://a (dialihkan ke https://b)"
        );
    }

    /// Source with one daily price per region, as SP2KP publishes it.
    struct DailyPrices {
        source: &'static str,
        regions: Vec<String>,
        price: fn(NaiveDate) -> f64,
    }

    #[async_trait::async_trait]
    impl SourceAdapter for DailyPrices {
        fn source_code(&self) -> &'static str {
            self.source
        }
        fn list_datasets(&self) -> Vec<DatasetDefinition> {
            vec![crawler_core::config::source_specs::to_dataset(("uji_dedup", "raw_pangan_harian", "daily", 2, 0))]
        }
        fn expected_series(&self, _: &DatasetDefinition) -> Vec<crawler_core::domain::TimeSeriesSpec> {
            Vec::new()
        }
        async fn fetch_daily(
            &self,
            ds: &DatasetDefinition,
            _: &dyn HttpTransport,
            today: NaiveDate,
        ) -> Result<Vec<FetchOutcome>, CrawlerError> {
            // Ten days, so the window also has to cut the oldest ones off.
            let mut out = FetchOutcome::default();
            for day in (0..10).filter_map(|i| today.checked_sub_days(chrono::Days::new(i))) {
                for region in &self.regions {
                    let spec = crawler_core::domain::TimeSeriesSpec {
                        source_code: self.source.into(),
                        dataset_name: ds.name.clone(),
                        collection: ds.collection.clone(),
                        series_key: format!("uji:{region}"),
                        indicator: "uji".into(),
                        unit: "Rp/kg".into(),
                        frequency: Frequency::Daily,
                        commodity_code: None,
                        regency_code: Some(region.clone()),
                        source_url: String::new(),
                        validation_status: String::new(),
                    };
                    let url = format!("https://uji/?sampai={today}");
                    out.points.push(crawler_core::domain::DataPoint::fresh(spec, day, (self.price)(day), url, BTreeMap::new()));
                }
            }
            Ok(vec![out])
        }
    }

    struct NoHttp;

    #[async_trait::async_trait]
    impl HttpTransport for NoHttp {
        async fn get_json(&self, _: &str, _: &[(&str, String)]) -> Result<serde_json::Value, CrawlerError> {
            Err(CrawlerError::Cancelled)
        }
        async fn get_text(&self, _: &str, _: &[(&str, String)]) -> Result<String, CrawlerError> {
            Err(CrawlerError::Cancelled)
        }
        fn redact_secrets(&self, text: &str) -> String {
            text.into()
        }
    }

    /// Overlapping daily runs, a revision, a forced run and two runs at once, against PostgreSQL and Parquet files.
    /// Skipped unless `TEST_DATABASE_URL` is set.
    #[tokio::test]
    async fn overlapping_runs_store_every_row_once_pg() -> Result<(), Box<dyn std::error::Error>> {
        const SOURCE: &str = "UJI_DEDUP";
        let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("lewati: TEST_DATABASE_URL belum diset");
            return Ok(());
        };
        let pool = PgPool::connect(&dsn).await?;
        for table in ["crawl_runs", "crawl_data_keys", "crawl_backfill_checkpoint"] {
            sqlx::query(&format!("DELETE FROM public.{table} WHERE sumber = $1")).bind(SOURCE).execute(&pool).await?;
        }
        let dir = std::env::temp_dir().join(format!("garda-uji-dedup-{}", std::process::id()));
        let writer = Zone1ParquetWriter::local_only(&dir, "uji", "raw");
        let orch = CrawlOrchestrator::new(CrawlerConfig::from_env()?, writer, Some(pool.clone()));
        let forced = orch.clone().with_force(true);
        let mut source =
            DailyPrices { source: SOURCE, regions: vec!["1101".into(), "1171".into()], price: |_| 10_000.0 };
        let ds = source.list_datasets().remove(0);
        let ctx = |day: u32, second: i64| -> Option<RunContext> {
            let started_at = DateTime::from_timestamp(1_766_000_000 + second, 0)?;
            Some(RunContext { started_at, crawl_day: NaiveDate::from_ymd_opt(2026, 12, day)?, trigger: TriggerType::Scheduled })
        };
        let at = |day, second| ctx(day, second).ok_or("tanggal uji");

        let (first, complete) = orch.run_one_dataset(&source, &ds, &NoHttp, at(21, 1)?, None).await;
        assert_eq!((first.status, first.new_count, first.duplicate_count), (SourceStatus::Fresh, 16, 0), "{}", first.message);
        assert!(complete && first.has_new_data());

        let (second, _) = orch.run_one_dataset(&source, &ds, &NoHttp, at(22, 2)?, None).await;
        assert_eq!((second.status, second.new_count, second.duplicate_count), (SourceStatus::Fresh, 2, 14));

        let (third, _) = orch.run_one_dataset(&source, &ds, &NoHttp, at(22, 3)?, None).await;
        assert_eq!((third.status, third.new_count, third.duplicate_count), (SourceStatus::SkippedDuplicate, 0, 16));
        assert_eq!(third.last_available_date, NaiveDate::from_ymd_opt(2026, 12, 22));
        assert_eq!(select_ml_trigger(std::slice::from_ref(&third)), None, "tanpa baris baru ML tidak dipicu");

        // The source corrects one day: only that day is written again, under the key it already has.
        source.price = |day| if NaiveDate::from_ymd_opt(2026, 12, 20) == Some(day) { 11_000.0 } else { 10_000.0 };
        let (revised, _) = orch.run_one_dataset(&source, &ds, &NoHttp, at(22, 4)?, None).await;
        assert_eq!((revised.new_count, revised.duplicate_count), (2, 14));

        let (rewritten, _) = forced.run_one_dataset(&source, &ds, &NoHttp, at(22, 5)?, None).await;
        assert_eq!((rewritten.new_count, rewritten.has_new_data()), (16, false), "paksa menulis semua, bukan data baru");

        // Two instances at the same moment: the rows of the new day are stored by exactly one of them.
        let (a, b) = tokio::join!(
            orch.run_one_dataset(&source, &ds, &NoHttp, at(23, 6)?, None),
            orch.run_one_dataset(&source, &ds, &NoHttp, at(23, 7)?, None),
        );
        assert_eq!(a.0.new_count + b.0.new_count, 2, "{} / {}", a.0.message, b.0.message);

        let (keys, rows, skipped): (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM crawl_data_keys WHERE sumber = $1),
                    (SELECT sum(jumlah_baru) FROM crawl_runs WHERE sumber = $1 AND run_id <> $2),
                    (SELECT sum(jumlah_dilewati_duplikat) FROM crawl_runs WHERE sumber = $1)",
        )
        .bind(SOURCE)
        .bind(&rewritten.run_id)
        .fetch_one(&pool)
        .await?;
        assert_eq!(keys, 20, "sepuluh hari x dua wilayah, satu kunci per baris");
        assert_eq!(rows, keys + 2, "setiap baris sekali, ditambah dua revisi");
        assert!(skipped >= 44, "{skipped}");

        // A finished piece of a backfill is remembered per storage, and ignored by a forced run.
        let chunk = CrawlChunk::new(NaiveDate::MIN, NaiveDate::MIN);
        orch.remember_chunk(SOURCE, &ds.name, &chunk, "r").await;
        assert!(orch.finished_chunks(SOURCE, &ds.name).await?.contains(&chunk.id_suffix()));
        assert!(forced.finished_chunks(SOURCE, &ds.name).await?.is_empty());

        // The slot check sees the scheduled runs of the day.
        let sources = [SOURCE.to_string(), "UJI_BELUM".to_string()];
        let missing =
            pg_shared::sources_without_scheduled_run(&pool, &sources, at(22, 0)?.crawl_day).await?;
        assert_eq!(missing, ["UJI_BELUM"]);

        for table in ["crawl_runs", "crawl_data_keys", "crawl_backfill_checkpoint"] {
            sqlx::query(&format!("DELETE FROM public.{table} WHERE sumber = $1")).bind(SOURCE).execute(&pool).await?;
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

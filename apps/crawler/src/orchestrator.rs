//! Fault-isolated multi-source crawl orchestrator: one worker per target host (see `host_worker`), PG host locks,
//! SHA-256 and row-level deduplication (`public.crawl_data_keys`), resumable backfills,
//! Zone 1 ZSTD Parquet writes, `public.crawl_runs` upsert, and best-effort `ml-worker:8092/run` trigger.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use crawler_core::config::source_specs::{feeds_training, is_archive_only};
use crawler_core::domain::{
    BLOCKED_CAPTCHA, CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport, RunSummary, SourceAdapter,
    SourceStatus, TriggerType,
};
use crawler_core::incremental::{CrawlChunk, DedupSummary, RowKey, dedup_points, rolling_window};
use crawler_core::schema::compute_captures_sha256;
use pg_shared::{
    CrawlDetails, CrawlRunUpsert, DatasetScope, HostLocks, commit_run_with_keys, finish_backfill_chunk,
    finished_backfill_chunks, has_duplicate_source_sha, load_data_keys, scheduled_pieces, try_lock_crawler_job,
    upsert_crawl_run,
};
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::adapters::{DEFAULT_ACTIVE_SOURCES, create_adapter, first_published_day};
use crate::config::CrawlerConfig;
use crate::host_worker::{CrawlLimits, HostEvent, HostReport, HostRun, PlannedChunk, host_of, piece_key};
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
const ML_TRIGGER_PRIORITY: &[&str] = &["PIHPS", "SP2KP", "BAPANAS", "LAPANGAN"];

/// Pick the run that justifies a training cycle, or `None` when the crawl stored no new consumer price.
pub fn select_ml_trigger(summaries: &[RunSummary]) -> Option<MlTrigger> {
    let rank = |s: &RunSummary| {
        ML_TRIGGER_PRIORITY
            .iter()
            .position(|src| *src == s.source_code)
            .unwrap_or(ML_TRIGGER_PRIORITY.len())
    };
    let best = summaries.iter().filter(|s| s.has_new_data() && feeds_training(&s.dataset_name)).min_by_key(|s| rank(s))?;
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
        tracing::info!("ml-worker tidak dipicu: crawl tidak menghasilkan harga konsumen baru");
        return "[INFO] ML tidak dipicu: tidak ada harga konsumen baru dari crawl ini".into();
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
            tracing::info!(%url, run_id = %trigger.run_id, "ml-worker sedang berjalan; pemicu diantrekan");
            format!("[INFO] ML sedang berjalan; data baru {origin} dilatih segera setelahnya")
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

/// New rows per source and dataset of one run, the sources with the most rows first. Datasets without new rows are
/// left out, so two environments that differ show at once where.
pub fn new_rows_by_source(summaries: &[RunSummary]) -> String {
    let mut sources: BTreeMap<&str, (usize, BTreeMap<&str, usize>)> = BTreeMap::new();
    for s in summaries {
        let (total, datasets) = sources.entry(&s.source_code).or_default();
        *total += s.new_count;
        if s.new_count > 0 {
            *datasets.entry(&s.dataset_name).or_default() += s.new_count;
        }
    }
    let total: usize = sources.values().map(|(n, _)| n).sum();
    let mut sources: Vec<_> = sources.into_iter().collect();
    sources.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    let parts: Vec<String> = sources
        .into_iter()
        .map(|(source, (n, datasets))| {
            let detail: Vec<String> = datasets.iter().map(|(d, n)| format!("{d} {n}")).collect();
            if detail.is_empty() { format!("{source} 0") } else { format!("{source} {n} ({})", detail.join(", ")) }
        })
        .collect();
    format!("{total} baris baru: {}", parts.join("; "))
}

/// Changed values of a stored row are written again; the newest run wins when the data is read.
const ALLOW_REVISION: bool = true;
/// Longest wait for another run that is storing the same dataset.
const WRITE_LOCK_WAIT: Duration = Duration::from_secs(120);
/// Messages of the workers waiting for the coordinator; a full queue makes the workers wait.
const EVENT_QUEUE: usize = 32;
/// End of the run id of a piece whose host was busy. It matches no piece, so the piece stays due.
const HOST_BUSY: &str = "host-sibuk";

/// The source answered, but has nothing for these days: normal on a holiday or before it publishes.
const NO_NEW_DATA: &str = "NO_NEW_DATA: sumber belum menerbitkan data baru (misalnya hari libur)";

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
    let nothing = outcome.points.is_empty() && dedup == DedupSummary::default();
    if nothing && outcome.failed_count == 0 && outcome.rejected_counts.is_empty() {
        parts.push(NO_NEW_DATA.into());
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
    pick: DatasetPick,
    pub(crate) limits: CrawlLimits,
}

/// Which datasets of the chosen sources a run crawls.
#[derive(Debug, Clone, Default)]
struct DatasetPick {
    only: Vec<String>,
    skip: Vec<String>,
    /// Name of an extra check on a day whose daily run is already done (see [`CrawlOrchestrator::for_check`]).
    check: Option<String>,
}

impl DatasetPick {
    fn takes(&self, dataset: &str) -> bool {
        (self.only.is_empty() || self.only.iter().any(|d| d == dataset)) && !self.skip.iter().any(|d| d == dataset)
    }
}

/// Result of one run.
#[derive(Debug, Default)]
pub struct RunReport {
    pub summaries: Vec<RunSummary>,
    /// Hosts that were not (completely) crawled because another run had them; their pieces are still due.
    pub postponed_hosts: Vec<String>,
}

/// History asked of a backfill.
#[derive(Debug, Clone, Copy, Default)]
pub struct RunRange {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

/// What a run is, shared by all its pieces.
#[derive(Clone, Copy)]
pub(crate) struct RunContext {
    started_at: DateTime<Utc>,
    crawl_day: NaiveDate,
    pub(crate) trigger: TriggerType,
}

impl RunContext {
    fn crawl_date(&self) -> String {
        self.crawl_day.format("%Y-%m-%d").to_string()
    }

    pub(crate) fn is_backfill(&self) -> bool {
        matches!(self.trigger, TriggerType::Backfill)
    }

    fn run_id(&self, src: &str, dataset: &str, chunk: Option<&CrawlChunk>) -> String {
        format!(
            "{}T{}:{}",
            self.crawl_date(),
            // Milliseconds: a run may wait for a host, so two runs of one source can start within a second.
            self.started_at.format("%H%M%S%3f"),
            piece_key(src, dataset, self.trigger, chunk)
        )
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

/// Newest day with a value: a row without one says that nobody reported, which is not data.
fn newest_day(points: &[DataPoint]) -> Option<NaiveDate> {
    points.iter().filter(|p| p.value.is_some()).map(|p| p.period).max()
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
        let limits = CrawlLimits::new(cfg.max_workers, cfg.db_max_connections);
        Self { cfg, writer, pool, force: false, pick: DatasetPick::default(), limits }
    }

    /// Longest wait for a host that another run is crawling.
    #[must_use]
    pub fn with_host_wait(mut self, wait: Duration) -> Self {
        self.limits.host_wait = wait;
        self
    }

    /// Wait for the workers of every clone of this orchestrator to end, at most `limit`; `false` when some still run.
    pub async fn wait_idle(&self, limit: Duration) -> bool {
        self.limits.wait_idle(limit).await
    }

    /// Leave `datasets` out of the run.
    #[must_use]
    pub fn without_datasets(mut self, datasets: &[&str]) -> Self {
        self.pick.skip = datasets.iter().map(|d| (*d).to_string()).collect();
        self
    }

    /// Crawl only `datasets`, as the extra scheduled check `name` of the day. The name is part of the run id, so the
    /// daily run of the same dataset does not count as this check, and a restart does not repeat a check that ran.
    #[must_use]
    pub fn for_check(mut self, name: &str, datasets: &[&str]) -> Self {
        self.pick.only = datasets.iter().map(|d| (*d).to_string()).collect();
        self.pick.check = Some(name.to_string());
        self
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
    ) -> Result<RunReport, CrawlerError> {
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
        // One adapter per source for the whole run, so its datasets share what they have already read.
        let adapters = selected
            .iter()
            .map(|src| create_adapter(src, &self.cfg, regions.clone()).map(Arc::from))
            .collect::<Result<Vec<Arc<dyn SourceAdapter>>, _>>()?;
        self.run_adapters(adapters, trigger, RunRange { from: start_date, to: end_date }, cancel, on_progress).await
    }

    /// Pieces of `adapters`, in the order they are crawled within a host.
    fn plan(&self, adapters: &[Arc<dyn SourceAdapter>], ctx: RunContext, range: RunRange) -> Vec<PlannedChunk> {
        let mut plan = Vec::new();
        for adapter in adapters {
            let mut chunks = Vec::new();
            for dataset in adapter.list_datasets().into_iter().filter(|d| self.pick.takes(&d.name)) {
                let pieces: Vec<Option<CrawlChunk>> = if ctx.is_backfill() {
                    let start = range
                        .from
                        .or_else(|| adapter.first_day(&dataset))
                        .or_else(|| first_published_day(adapter.source_code()))
                        .unwrap_or_else(|| ctx.crawl_day - chrono::Duration::days(30));
                    let end = range.to.unwrap_or(ctx.crawl_day).min(ctx.crawl_day);
                    adapter.backfill_chunks(&dataset, start, end).into_iter().map(Some).collect()
                } else {
                    let daily = adapter.daily_chunks(&dataset, ctx.crawl_day);
                    let single = daily.len() == 1;
                    match &self.pick.check {
                        Some(check) if single => daily
                            .into_iter()
                            .map(|c| Some(CrawlChunk { part: check.clone(), ..c }))
                            .collect(),
                        _ => daily.into_iter().map(|c| (!single).then_some(c)).collect(),
                    }
                };
                chunks.extend(pieces.into_iter().map(|chunk| PlannedChunk {
                    index: 0,
                    adapter: adapter.clone(),
                    dataset: dataset.clone(),
                    chunk,
                }));
            }
            if chunks.iter().all(|c| c.chunk.as_ref().is_some_and(|c| c.part.is_empty())) {
                // Newest months of every dataset first, so datasets that share answers follow each other.
                chunks.sort_by_key(|c| std::cmp::Reverse(c.chunk.as_ref().map(|c| c.end)));
            }
            plan.extend(chunks);
        }
        plan
    }

    /// Crawl `adapters`: one worker per host, at most `CRAWLER_MAX_WORKERS` at once in this process.
    pub async fn run_adapters(
        &self,
        adapters: Vec<Arc<dyn SourceAdapter>>,
        trigger: TriggerType,
        range: RunRange,
        cancel: CancellationToken,
        on_progress: Option<&ProgressFn<'_>>,
    ) -> Result<RunReport, CrawlerError> {
        let now_utc = Utc::now();
        let ctx = RunContext { started_at: now_utc, crawl_day: wib_date(now_utc), trigger };

        let mut plan: VecDeque<PlannedChunk> = self.plan(&adapters, ctx, range).into();
        let done = self.finished_pieces(ctx, &plan).await?;
        plan.retain(|p| !done.contains(&p.key(trigger)));
        let total = plan.len();
        let mut hosts: Vec<(String, Vec<PlannedChunk>)> = Vec::new();
        for (index, mut piece) in plan.into_iter().enumerate() {
            piece.index = index;
            let host = host_of(&piece.adapter.target_url(&piece.dataset)).ok_or_else(|| {
                let (src, ds) = (piece.adapter.source_code(), &piece.dataset.name);
                CrawlerError::Config(format!("alamat sumber {src}/{ds} tidak punya host"))
            })?;
            match hosts.iter_mut().find(|(h, _)| *h == host) {
                Some((_, pieces)) => pieces.push(piece),
                None => hosts.push((host, vec![piece])),
            }
        }
        if hosts.is_empty() {
            return Ok(RunReport::default());
        }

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
        let locks = match &self.pool {
            // The host locks keep one connection for the whole run, so storing needs a second one.
            Some(pool) if pool.options().get_max_connections() < 2 => {
                return Err(CrawlerError::Config("CRAWLER_DB_MAX_CONNS minimal 2: satu untuk kunci host, satu untuk menyimpan".into()));
            }
            Some(pool) => Some(Arc::new(HostLocks::open(pool).await.map_err(|e| CrawlerError::Config(e.to_string()))?)),
            None => None,
        };
        tracing::info!(pemicu = trigger.as_str(), host = hosts.len(), potongan = total, "crawl per host dimulai");

        let (events, mut inbox) = mpsc::channel(EVENT_QUEUE);
        let run = HostRun { ctx, client, locks: locks.clone(), cancel, events };
        let mut workers = JoinSet::new();
        let mut host_of_task = HashMap::new();
        for (host, pieces) in hosts {
            let task = workers.spawn(self.clone().crawl_host(run.clone(), host.clone(), pieces));
            host_of_task.insert(task.id(), host);
        }
        drop(run);

        let mut done = 0;
        let mut finished: Vec<(usize, RunSummary)> = Vec::with_capacity(total);
        let mut current: HashMap<String, PlannedChunk> = HashMap::new();
        let mut postponed_hosts = Vec::new();
        let report = |done: usize, src: &str, ds: &str, summary: Option<&RunSummary>| {
            if let Some(cb) = on_progress {
                cb(src, ds, done, total, summary);
            }
        };
        loop {
            // The inbox goes first, so everything a worker said is known before its end is handled.
            tokio::select! {
                biased;
                Some(event) = inbox.recv() => match event {
                    HostEvent::Started { host, piece } => {
                        report(done, piece.adapter.source_code(), &piece.dataset.name, None);
                        current.insert(host, piece);
                    }
                    HostEvent::Finished { host, index, summary } => {
                        done += 1;
                        current.remove(&host);
                        report(done, &summary.source_code, &summary.dataset_name, Some(&summary));
                        finished.push((index, summary));
                    }
                    HostEvent::Dropped(n) => done += n,
                },
                Some(ended) = workers.join_next_with_id() => match ended {
                    Ok((_, HostReport { postponed: None, .. })) => {}
                    Ok((_, HostReport { host, postponed: Some((reason, pieces)) })) => {
                        tracing::warn!(host, reason, sisa = pieces.len(), "host ditunda");
                        for summary in self.record_postponed(ctx, &reason, &pieces).await {
                            report(done, &summary.source_code, &summary.dataset_name, Some(&summary));
                            finished.push((total, summary));
                        }
                        postponed_hosts.push(host);
                    }
                    Err(e) => {
                        let host = host_of_task.get(&e.id()).cloned().unwrap_or_default();
                        tracing::error!(host, error = %e, "worker host berhenti tak terduga; host lain tetap jalan");
                        metrics::counter!("crawler_worker_panics_total", "host" => host.clone()).increment(1);
                        if let Some(piece) = current.remove(&host) {
                            let (src, ds) = (piece.adapter.source_code(), &piece.dataset.name);
                            let run_id = ctx.run_id(src, ds, piece.chunk.as_ref());
                            let message = format!("worker host {host} berhenti tak terduga saat memproses potongan ini");
                            let summary = ctx.summary(&run_id, src, ds, SourceStatus::Error, message);
                            self.record_pg(&summary, ctx, StoredObject::default(), "", CrawlDetails::default()).await;
                            done += 1;
                            report(done, src, ds, Some(&summary));
                            finished.push((piece.index, summary));
                        }
                        if let Some(locks) = &locks
                            && let Err(e) = locks.unlock(&host).await
                        {
                            tracing::warn!(host, error = %e, "kunci host tidak dilepas; dilepas saat run berakhir");
                        }
                    }
                },
                else => break,
            }
        }
        if let Some(locks) = locks.and_then(Arc::into_inner) {
            locks.close().await;
        }
        finished.sort_by_key(|(index, _)| *index);
        let summaries: Vec<RunSummary> = finished.into_iter().map(|(_, s)| s).collect();
        tracing::info!(
            pemicu = trigger.as_str(),
            cek = self.pick.check.as_deref(),
            mulai = %ctx.started_at.to_rfc3339(),
            ringkasan = %new_rows_by_source(&summaries),
            "crawl selesai"
        );
        Ok(RunReport { summaries, postponed_hosts })
    }

    /// Record why the datasets of a busy host were not crawled, once per dataset and day.
    async fn record_postponed(&self, ctx: RunContext, reason: &str, pieces: &[PlannedChunk]) -> Vec<RunSummary> {
        let datasets: BTreeSet<(&str, &str)> =
            pieces.iter().map(|p| (p.adapter.source_code(), p.dataset.name.as_str())).collect();
        let mut out = Vec::with_capacity(datasets.len());
        for (src, ds) in datasets {
            let run_id = format!("{}:{}:{HOST_BUSY}", ctx.crawl_date(), piece_key(src, ds, ctx.trigger, None));
            let message = format!("DILEWATI: {reason}; dicoba lagi pada run berikutnya");
            let summary = ctx.summary(&run_id, src, ds, SourceStatus::Skipped, message);
            self.record_pg(&summary, ctx, StoredObject::default(), "", CrawlDetails::default()).await;
            out.push(summary);
        }
        out
    }

    /// Keys of those `pieces` that need no crawl: complete backfill pieces, or pieces with a scheduled run today.
    pub(crate) async fn finished_pieces(
        &self,
        ctx: RunContext,
        pieces: &VecDeque<PlannedChunk>,
    ) -> Result<BTreeSet<String>, CrawlerError> {
        let datasets: BTreeSet<(&str, &str)> =
            pieces.iter().map(|p| (p.adapter.source_code(), p.dataset.name.as_str())).collect();
        match (ctx.trigger, &self.pool) {
            (TriggerType::Backfill, _) => {
                let mut out = BTreeSet::new();
                for (src, ds) in datasets {
                    let base = piece_key(src, ds, ctx.trigger, None);
                    out.extend(self.finished_chunks(src, ds).await?.into_iter().map(|c| format!("{base}:{c}")));
                }
                Ok(out)
            }
            (TriggerType::Scheduled, Some(pool)) => {
                let sources: BTreeSet<String> = datasets.iter().map(|(src, _)| (*src).to_string()).collect();
                scheduled_pieces(pool, &sources.into_iter().collect::<Vec<_>>(), ctx.crawl_day)
                    .await
                    .map(|keys| keys.into_iter().collect())
                    .map_err(|e| CrawlerError::Config(e.to_string()))
            }
            _ => Ok(BTreeSet::new()),
        }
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

    pub(crate) async fn remember_chunk(&self, src: &str, dataset: &str, chunk: &CrawlChunk, run_id: &str) {
        let Some(pool) = &self.pool else {
            return;
        };
        let root = self.writer.storage_root();
        let scope = DatasetScope { source_code: src, dataset_name: dataset, storage_root: &root };
        if let Err(e) = finish_backfill_chunk(pool, scope, &chunk.id_suffix(), run_id).await {
            tracing::warn!(error = %e, run_id, "titik lanjut backfill tidak tersimpan; potongan ini akan diambil lagi");
        }
    }

    pub(crate) async fn fetch_piece(
        adapter: &dyn SourceAdapter,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        ctx: RunContext,
        chunk: Option<&CrawlChunk>,
    ) -> Result<FetchOutcome, CrawlerError> {
        let outcomes = match chunk {
            Some(chunk) if ctx.is_backfill() => adapter.fetch_backfill_chunk(ds, client, chunk).await,
            Some(chunk) => adapter.fetch_daily_chunk(ds, client, ctx.crawl_day, chunk).await,
            None => adapter.fetch_daily(ds, client, ctx.crawl_day).await,
        }?;
        let mut merged = FetchOutcome::default();
        outcomes.into_iter().for_each(|o| merged.merge(o));
        Ok(merged)
    }

    /// Compare and store what was read of one dataset (or one piece of it). The flag tells whether nothing is missing.
    ///
    /// Holds a storing permit throughout: it uses at most one connection at a time, so the permits bound the pool.
    pub(crate) async fn persist_piece(
        &self,
        src: &str,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        ctx: RunContext,
        chunk: Option<&CrawlChunk>,
        fetched: Result<FetchOutcome, CrawlerError>,
    ) -> (RunSummary, bool) {
        let _permit = self.limits.persists.acquire().await.ok();
        let run_id = ctx.run_id(src, &ds.name, chunk);
        let mut merged = match fetched {
            Ok(outcome) => outcome,
            Err(e) => {
                let message = client.redact_secrets(&e.to_string());
                let summary = ctx.summary(&run_id, src, &ds.name, SourceStatus::Error, message);
                self.record_pg(&summary, ctx, StoredObject::default(), "", CrawlDetails::default()).await;
                return (summary, false);
            }
        };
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
        let archive_only = is_archive_only(&ds.name);
        let details = CrawlDetails {
            silver: if archive_only { 0 } else { self.publish(src, &run_id, &merged).await },
            unmapped: if archive_only { BTreeMap::new() } else { unmapped_of(src, &merged.points) },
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
            summary.last_available_date = newest_day(&merged.points);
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
        let newest = newest_day(&points);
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
        } else if merged.failed_count > merged.tolerated_count {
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
        use crawler_core::config::source_specs::{PIHPS_DAILY_DATASET, SP2KP_DATASET};
        let dataset = match source {
            "PIHPS" => PIHPS_DAILY_DATASET.0,
            "SP2KP" => SP2KP_DATASET.0,
            _ => "ds",
        };
        RunSummary {
            run_id: format!("run-{source}"),
            source_code: source.into(),
            dataset_name: dataset.into(),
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
    fn a_release_check_is_a_piece_of_its_own_next_to_the_daily_run() -> Result<(), CrawlerError> {
        use crawler_core::config::source_specs::{BPS_CITY_INFLATION_DATASET, BPS_RELEASE_DATASETS};
        let writer = Zone1ParquetWriter::local_only(std::env::temp_dir(), "uji", "raw");
        let orch = CrawlOrchestrator::new(CrawlerConfig::from_env()?, writer, None);
        let bps: Arc<dyn SourceAdapter> =
            Arc::new(crate::adapters::bps::BpsWebApiAdapter::new(None, BTreeMap::new(), None));
        let ctx = RunContext {
            started_at: DateTime::default(),
            crawl_day: NaiveDate::from_ymd_opt(2027, 1, 2).unwrap_or_default(),
            trigger: TriggerType::Scheduled,
        };
        let keys = |orch: &CrawlOrchestrator, ctx: RunContext| -> Vec<String> {
            orch.plan(std::slice::from_ref(&bps), ctx, RunRange::default()).iter().map(|p| p.key(ctx.trigger)).collect()
        };
        let daily = format!("BPS:{BPS_CITY_INFLATION_DATASET}:JADWAL");
        let all = keys(&orch, ctx);
        assert!(all.contains(&daily), "{all:?}");
        let settled = keys(&orch.clone().without_datasets(&[BPS_CITY_INFLATION_DATASET]), ctx);
        assert_eq!(settled.len(), all.len() - 1);
        assert!(!settled.contains(&daily));

        let noon = keys(&orch.clone().for_check("rilis12", &BPS_RELEASE_DATASETS), ctx);
        assert_eq!(noon.len(), BPS_RELEASE_DATASETS.len());
        assert!(noon.iter().all(|k| k.ends_with("-rilis12") && !all.contains(k)), "{noon:?}");
        assert_ne!(noon, keys(&orch.clone().for_check("rilis15", &BPS_RELEASE_DATASETS), ctx));

        // Every dataset that is asked for again in the morning is one piece per hour of its own.
        use crawler_core::config::source_specs::{DAILY_RECHECK_DATASETS, DAILY_RECHECK_SOURCES};
        let daily: Vec<Arc<dyn SourceAdapter>> = DAILY_RECHECK_SOURCES
            .iter()
            .map(|s| create_adapter(s, &orch.cfg, None).map(Arc::from))
            .collect::<Result<_, _>>()?;
        let hour = |name: &str| -> Vec<String> {
            let plan = orch.clone().for_check(name, &DAILY_RECHECK_DATASETS).plan(&daily, ctx, RunRange::default());
            plan.iter().map(|p| p.key(ctx.trigger)).collect()
        };
        let (seven, eight) = (hour("cek_harian07"), hour("cek_harian08"));
        assert_eq!(seven.len(), DAILY_RECHECK_DATASETS.len(), "{seven:?}");
        assert!(seven.iter().all(|k| k.ends_with("-cek_harian07") && !eight.contains(k)), "{seven:?}");

        // The afternoon reads three SP2KP datasets, each hour a piece of its own.
        use crawler_core::config::source_specs::AFTERNOON_RECHECK_DATASETS;
        let sp2kp: Vec<Arc<dyn SourceAdapter>> = vec![create_adapter("SP2KP", &orch.cfg, None).map(Arc::from)?];
        let afternoon = |name: &str| -> Vec<String> {
            let plan = orch.clone().for_check(name, &AFTERNOON_RECHECK_DATASETS).plan(&sp2kp, ctx, RunRange::default());
            plan.iter().map(|p| p.key(ctx.trigger)).collect()
        };
        let (four, six) = (afternoon("cek_sore16"), afternoon("cek_sore18"));
        assert_eq!(four.len(), AFTERNOON_RECHECK_DATASETS.len(), "{four:?}");
        assert!(four.iter().all(|k| k.ends_with("-cek_sore16") && !six.contains(k) && !seven.contains(k)), "{four:?}");

        let backfill = keys(&orch, RunContext { trigger: TriggerType::Backfill, ..ctx });
        let years = |dataset: &str| backfill.iter().filter(|k| k.starts_with(&format!("BPS:{dataset}:"))).count();
        assert_eq!((years(BPS_CITY_INFLATION_DATASET), years("bps_inflasi")), (9, 4), "2019 and 2024 up to 2027");
        Ok(())
    }

    #[test]
    fn a_forced_rewrite_of_identical_data_does_not_retrain() {
        let mut forced = run("PIHPS", SourceStatus::Fresh, 170);
        forced.identical_to_stored = true;
        assert!(!forced.has_new_data());
        assert_eq!(select_ml_trigger(std::slice::from_ref(&forced)), None);
        // The SP2KP statistics repeat prices training already has.
        let mut archive = run("SP2KP", SourceStatus::Fresh, 500);
        archive.dataset_name = "sp2kp_harga_pasar_aceh".into();
        assert_eq!(select_ml_trigger(&[archive]), None);
        // Next to it, a price that changed still triggers training.
        let changed = run("SP2KP", SourceStatus::Fresh, 74);
        assert_eq!(select_ml_trigger(&[forced, changed]).map(|t| t.sumber), Some("SP2KP".into()));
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

    /// Weather, BPS, DJPK and the SP2KP statistics are read along with the next price, never on their own.
    #[test]
    fn only_consumer_prices_start_training() {
        use crawler_core::config::source_specs as specs;
        let trigger = |source: &str, dataset: &str| {
            let mut s = run(source, SourceStatus::Fresh, 40);
            s.dataset_name = dataset.into();
            select_ml_trigger(&[s]).is_some()
        };
        for (source, dataset) in [
            ("PIHPS", specs::PIHPS_DAILY_DATASET.0),
            ("SP2KP", specs::SP2KP_DATASET.0),
            ("BAPANAS", specs::BAPANAS_DATASET.0),
            ("LAPANGAN", specs::FIELD_ENTRIES_DATASET.0),
        ] {
            assert!(trigger(source, dataset), "{dataset}");
        }
        for (source, dataset) in [
            ("BMKG", specs::BMKG_FORECAST_DATASET.0),
            ("BMKG", specs::BMKG_WARNINGS_DATASET.0),
            ("OPEN_METEO", specs::OPEN_METEO_ARCHIVE_DATASET.0),
            ("SP2KP", specs::SP2KP_MARKET_DATASET.0),
            ("SP2KP", specs::SP2KP_VARIANT_DATASET.0),
            ("SP2KP", specs::SP2KP_TABULATION_DATASET.0),
            ("SP2KP", specs::SP2KP_PROVINCE_DATASET.0),
            ("SP2KP", specs::SP2KP_HET_DATASET.0),
            ("DJPK", specs::DJPK_APBD_DATASET.0),
            ("BPS", specs::BPS_CITY_INFLATION_DATASET),
        ] {
            assert!(!trigger(source, dataset), "{dataset}");
        }
    }

    #[test]
    fn new_rows_are_told_apart_by_source() {
        let mut map = run("SP2KP", SourceStatus::Fresh, 5);
        map.dataset_name = "sp2kp_peta_provinsi".into();
        let mut daily = run("SP2KP", SourceStatus::Fresh, 460);
        daily.dataset_name = "sp2kp_kemendag_harian".into();
        let text = new_rows_by_source(&[run("PIHPS", SourceStatus::SkippedDuplicate, 0), map, daily]);
        assert_eq!(text, "465 baris baru: SP2KP 465 (sp2kp_kemendag_harian 460, sp2kp_peta_provinsi 5); PIHPS 0");
    }

    #[test]
    fn an_empty_answer_is_no_new_data() {
        let message = build_run_message(&FetchOutcome { request_count: 23, ..FetchOutcome::default() }, DedupSummary::default());
        assert!(message.contains("NO_NEW_DATA"), "{message}");
        let failed = FetchOutcome { request_count: 1, failed_count: 1, ..FetchOutcome::default() };
        assert!(!build_run_message(&failed, DedupSummary::default()).contains("NO_NEW_DATA"));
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
        fn target_url(&self, _: &DatasetDefinition) -> String {
            "https://uji/".into()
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

    impl CrawlOrchestrator {
        async fn run_one_dataset(&self, source: &DailyPrices, ds: &DatasetDefinition, ctx: RunContext) -> (RunSummary, bool) {
            let fetched = Self::fetch_piece(source, ds, &NoHttp, ctx, None).await;
            self.persist_piece(source.source, ds, &NoHttp, ctx, None, fetched).await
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

        let (first, complete) = orch.run_one_dataset(&source, &ds, at(21, 1)?).await;
        assert_eq!((first.status, first.new_count, first.duplicate_count), (SourceStatus::Fresh, 16, 0), "{}", first.message);
        assert!(complete && first.has_new_data());

        let (second, _) = orch.run_one_dataset(&source, &ds, at(22, 2)?).await;
        assert_eq!((second.status, second.new_count, second.duplicate_count), (SourceStatus::Fresh, 2, 14));

        let (third, _) = orch.run_one_dataset(&source, &ds, at(22, 3)?).await;
        assert_eq!((third.status, third.new_count, third.duplicate_count), (SourceStatus::SkippedDuplicate, 0, 16));
        assert_eq!(third.last_available_date, NaiveDate::from_ymd_opt(2026, 12, 22));
        assert_eq!(select_ml_trigger(std::slice::from_ref(&third)), None, "tanpa baris baru ML tidak dipicu");

        // The source corrects one day: only that day is written again, under the key it already has.
        source.price = |day| if NaiveDate::from_ymd_opt(2026, 12, 20) == Some(day) { 11_000.0 } else { 10_000.0 };
        let (revised, _) = orch.run_one_dataset(&source, &ds, at(22, 4)?).await;
        assert_eq!((revised.new_count, revised.duplicate_count), (2, 14));

        let (rewritten, _) = forced.run_one_dataset(&source, &ds, at(22, 5)?).await;
        assert_eq!((rewritten.new_count, rewritten.has_new_data()), (16, false), "paksa menulis semua, bukan data baru");

        // Two instances at the same moment: the rows of the new day are stored by exactly one of them.
        let (a, b) = tokio::join!(
            orch.run_one_dataset(&source, &ds, at(23, 6)?),
            orch.run_one_dataset(&source, &ds, at(23, 7)?),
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

        // The slot check sees the scheduled runs of the day, piece by piece.
        let done = scheduled_pieces(&pool, &[SOURCE.to_string()], at(22, 0)?.crawl_day).await?;
        assert_eq!(done, [format!("{SOURCE}:uji_dedup:JADWAL")]);

        for table in ["crawl_runs", "crawl_data_keys", "crawl_backfill_checkpoint"] {
            sqlx::query(&format!("DELETE FROM public.{table} WHERE sumber = $1")).bind(SOURCE).execute(&pool).await?;
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

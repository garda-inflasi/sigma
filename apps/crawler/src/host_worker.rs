//! One worker per target host: its pieces run one after another under the lock of that host, next to the workers of
//! other hosts.
//!
//! A worker takes a slot first and the host lock second, and gives the slot back when the host is busy, so nobody
//! waits for a lock while holding what another worker needs.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crawler_core::domain::{
    CrawlerError, DatasetDefinition, HttpSession, HttpTransport, RunSummary, SourceAdapter, SourceStatus, TriggerType,
};
use crawler_core::incremental::CrawlChunk;
use pg_shared::HostLocks;
use serde_json::Value;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::orchestrator::{CrawlOrchestrator, RunContext};
use crate::polite_http::PoliteHttpClient;

/// Longest wait for a host that another run is crawling.
const HOST_WAIT: Duration = Duration::from_secs(30 * 60);
const HOST_POLL: Duration = Duration::from_secs(1);
/// Pieces of one source in a row that may fail before the rest is left for the next run.
const MAX_FAILED_CHUNKS: usize = 2;
/// Connections that are not for storing: one of host locks for each run that can be active at once (06:00 slot, 08:00
/// slot, manual, backfill) and one for the field entries and the control plane.
const RESERVED_CONNECTIONS: usize = 5;

/// Limits shared by every run of this process, so a backfill next to a daily run does not double them.
#[derive(Debug, Clone)]
pub(crate) struct CrawlLimits {
    workers: Arc<Semaphore>,
    max_workers: usize,
    /// Pieces being compared, written and recorded; each uses one connection at a time.
    pub(crate) persists: Arc<Semaphore>,
    pub(crate) host_wait: Duration,
}

impl CrawlLimits {
    pub(crate) fn new(max_workers: usize, db_max_connections: u32) -> Self {
        let connections = usize::try_from(db_max_connections).unwrap_or(usize::MAX);
        let persists = connections
            .saturating_sub(RESERVED_CONNECTIONS)
            .clamp(1, max_workers.max(1));
        Self {
            workers: Arc::new(Semaphore::new(max_workers)),
            max_workers,
            persists: Arc::new(Semaphore::new(persists)),
            host_wait: HOST_WAIT,
        }
    }

    /// Wait until no worker is active, at most `limit`; `false` when some still are.
    pub(crate) async fn wait_idle(&self, limit: Duration) -> bool {
        let all = u32::try_from(self.max_workers).unwrap_or(u32::MAX);
        tokio::time::timeout(limit, self.workers.acquire_many(all))
            .await
            .is_ok()
    }
}

/// Lower-case host name of an address, without the port: the unit of politeness.
pub(crate) fn host_of(url: &str) -> Option<String> {
    Url::parse(url).ok()?.host_str().map(str::to_ascii_lowercase)
}

/// The shared HTTP client as one worker sees it: requests to any host but its own are refused, because the worker
/// holds no lock for them.
#[derive(Debug, Clone)]
pub(crate) struct HostClient {
    inner: PoliteHttpClient,
    host: String,
    /// Hosts only the current dataset uses (`SourceAdapter::companion_hosts`).
    companions: Vec<String>,
}

impl HostClient {
    pub(crate) fn new(inner: PoliteHttpClient, host: String) -> Self {
        Self { inner, host, companions: Vec::new() }
    }

    /// The same client for a dataset that also reads `companions`.
    fn with_companions(&self, companions: Vec<String>) -> Self {
        Self { companions, ..self.clone() }
    }

    fn check(&self, url: &str) -> Result<(), CrawlerError> {
        match host_of(url) {
            Some(host) if host == self.host || self.companions.contains(&host) => Ok(()),
            other => Err(CrawlerError::Config(format!(
                "permintaan ke host '{}' ditolak: worker ini hanya untuk '{}'",
                other.unwrap_or_default(),
                self.host
            ))),
        }
    }
}

#[async_trait]
impl HttpTransport for HostClient {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError> {
        self.check(url)?;
        self.inner.get_json(url, params).await
    }
    async fn get_text(&self, url: &str, params: &[(&str, String)]) -> Result<String, CrawlerError> {
        self.check(url)?;
        self.inner.get_text(url, params).await
    }
    async fn post_form_json(&self, url: &str, form: &[(&str, String)]) -> Result<Value, CrawlerError> {
        self.check(url)?;
        self.inner.post_form_json(url, form).await
    }
    async fn open_session(&self, url: &str) -> Result<HttpSession, CrawlerError> {
        self.check(url)?;
        self.inner.open_session(url).await
    }
    async fn get_text_in_session(
        &self,
        session: &HttpSession,
        url: &str,
        params: &[(&str, String)],
        timeout: Duration,
    ) -> Result<String, CrawlerError> {
        self.check(url)?;
        self.inner.get_text_in_session(session, url, params, timeout).await
    }
    fn redact_secrets(&self, text: &str) -> String {
        self.inner.redact_secrets(text)
    }
}

/// One piece of the plan of a run.
#[derive(Clone)]
pub(crate) struct PlannedChunk {
    pub(crate) index: usize,
    pub(crate) adapter: Arc<dyn SourceAdapter>,
    pub(crate) dataset: DatasetDefinition,
    /// `None` for the only piece of a daily run, which keeps the plain run id.
    pub(crate) chunk: Option<CrawlChunk>,
}

impl PlannedChunk {
    pub(crate) fn key(&self, trigger: TriggerType) -> String {
        piece_key(
            self.adapter.source_code(),
            &self.dataset.name,
            trigger,
            self.chunk.as_ref(),
        )
    }
}

/// Run id without its time: the same piece has the same key in every run.
pub(crate) fn piece_key(
    src: &str,
    dataset: &str,
    trigger: TriggerType,
    chunk: Option<&CrawlChunk>,
) -> String {
    let base = format!("{src}:{dataset}:{}", trigger.as_str());
    match chunk {
        Some(c) => format!("{base}:{}", c.id_suffix()),
        None => base,
    }
}

/// What a worker tells the coordinator of its run.
pub(crate) enum HostEvent {
    Started {
        host: String,
        piece: PlannedChunk,
    },
    Finished {
        host: String,
        index: usize,
        summary: RunSummary,
    },
    /// Pieces that need no crawl: already done, or given up after repeated failures.
    Dropped(usize),
}

/// What is left when a worker ends.
pub(crate) struct HostReport {
    pub(crate) host: String,
    /// Why the host could not be crawled (to the end), with the pieces that are still due.
    pub(crate) postponed: Option<(String, Vec<PlannedChunk>)>,
}

/// Everything a worker needs besides the orchestrator.
#[derive(Clone)]
pub(crate) struct HostRun {
    pub(crate) ctx: RunContext,
    pub(crate) client: PoliteHttpClient,
    pub(crate) locks: Option<Arc<HostLocks>>,
    pub(crate) cancel: CancellationToken,
    pub(crate) events: mpsc::Sender<HostEvent>,
}

/// Keeps the gauges right also when the worker panics.
struct ActiveWorker {
    host: String,
    _slot: OwnedSemaphorePermit,
}

impl ActiveWorker {
    fn new(host: &str, slot: OwnedSemaphorePermit) -> Self {
        metrics::gauge!("crawler_workers_active").increment(1.0);
        metrics::gauge!("crawler_host_active", "host" => host.to_string()).set(1.0);
        Self {
            host: host.to_string(),
            _slot: slot,
        }
    }
}

impl Drop for ActiveWorker {
    fn drop(&mut self) {
        metrics::gauge!("crawler_workers_active").decrement(1.0);
        metrics::gauge!("crawler_host_active", "host" => self.host.clone()).set(0.0);
        metrics::gauge!("crawler_host_queue", "host" => self.host.clone()).set(0.0);
    }
}

enum Entry {
    Entered(ActiveWorker),
    Postponed(String),
    Cancelled,
}

/// `None` when cancelled first.
async fn or_cancelled<T>(cancel: &CancellationToken, work: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        out = work => Some(out),
    }
}

impl CrawlOrchestrator {
    /// Wait for a free slot and the lock of `host`.
    async fn enter_host(&self, run: &HostRun, host: &str) -> Entry {
        let is_backfill = run.ctx.is_backfill();
        let mut deadline = None;
        let mut announced = false;
        let entry = loop {
            let Some(Ok(slot)) = or_cancelled(&run.cancel, self.limits.workers.clone().acquire_owned()).await
            else {
                break Entry::Cancelled;
            };
            let Some(locks) = &run.locks else {
                break Entry::Entered(ActiveWorker::new(host, slot));
            };
            // A backfill never overtakes a run that waits for this host.
            let turn = match is_backfill {
                true => locks.is_awaited(host).await.map(|awaited| !awaited),
                false => Ok(true),
            };
            let locked = match turn {
                Ok(true) => locks.try_lock(host).await,
                other => other,
            };
            match locked {
                Ok(true) => break Entry::Entered(ActiveWorker::new(host, slot)),
                Ok(false) => {}
                Err(e) => break Entry::Postponed(e.to_string()),
            }
            drop(slot);
            if !is_backfill && !announced {
                announced = locks.announce(host).await.unwrap_or(false);
            }
            if deadline.is_none() {
                tracing::info!(host, "host sedang dipakai proses lain; menunggu giliran");
            }
            if Instant::now() >= *deadline.get_or_insert_with(|| Instant::now() + self.limits.host_wait) {
                break Entry::Postponed(format!(
                    "host {host} masih dipakai proses lain setelah {} menit",
                    self.limits.host_wait.as_secs() / 60
                ));
            }
            if or_cancelled(&run.cancel, tokio::time::sleep(HOST_POLL))
                .await
                .is_none()
            {
                break Entry::Cancelled;
            }
        };
        if let (true, Some(locks)) = (announced, &run.locks)
            && let Err(e) = locks.withdraw(host).await
        {
            tracing::warn!(host, error = %e, "antrean host tidak dilepas");
        }
        entry
    }

    /// Crawl every piece of one host, in order.
    pub(crate) async fn crawl_host(
        self,
        run: HostRun,
        host: String,
        pieces: Vec<PlannedChunk>,
    ) -> HostReport {
        let client = HostClient::new(run.client.clone(), host.clone());
        let mut queue: VecDeque<PlannedChunk> = pieces.into();
        let mut failed_in_a_row: HashMap<&'static str, usize> = HashMap::new();
        let mut blocked: BTreeSet<(&'static str, String)> = BTreeSet::new();
        let (mut fresh, mut duplicate, mut errors) = (0, 0, 0);
        let started = Instant::now();
        let mut postponed = None;

        while !queue.is_empty() && postponed.is_none() {
            let worker = match self.enter_host(&run, &host).await {
                Entry::Entered(worker) => worker,
                Entry::Postponed(reason) => {
                    postponed = Some(reason);
                    break;
                }
                Entry::Cancelled => break,
            };
            if run.locks.is_some() {
                let companions = queue.iter().flat_map(|p| p.adapter.companion_hosts(&p.dataset)).collect::<BTreeSet<_>>();
                for visited in std::iter::once(host.clone()).chain(companions) {
                    run.client.assume_just_visited(&visited).await;
                }
            }
            // Read again under the lock: whoever had the host until now may have done some of these pieces.
            match self.finished_pieces(run.ctx, &queue).await {
                Ok(done) => {
                    let before = queue.len();
                    queue.retain(|p| !done.contains(&p.key(run.ctx.trigger)));
                    let _ = run.events.send(HostEvent::Dropped(before - queue.len())).await;
                }
                Err(e) => postponed = Some(e.to_string()),
            }

            while postponed.is_none() && !run.cancel.is_cancelled() {
                if let Some(locks) = &run.locks {
                    if let Err(e) = locks.check().await {
                        postponed = Some(e.to_string());
                        break;
                    }
                    // Between two pieces a backfill lets a waiting daily or manual run go first.
                    if run.ctx.is_backfill()
                        && !queue.is_empty()
                        && locks.is_awaited(&host).await.unwrap_or(false)
                    {
                        tracing::info!(
                            host,
                            "backfill memberi giliran kepada crawl yang menunggu host ini"
                        );
                        break;
                    }
                }
                let Some(piece) = queue.pop_front() else {
                    break;
                };
                metrics::gauge!("crawler_host_queue", "host" => host.clone()).set(queue.len() as f64);
                let source = piece.adapter.source_code();
                let given_up = failed_in_a_row
                    .get(source)
                    .is_some_and(|n| *n >= MAX_FAILED_CHUNKS);
                if piece.chunk.is_some()
                    && (given_up || blocked.contains(&(source, piece.dataset.name.clone())))
                {
                    let _ = run.events.send(HostEvent::Dropped(1)).await;
                    continue;
                }
                let _ = run
                    .events
                    .send(HostEvent::Started {
                        host: host.clone(),
                        piece: piece.clone(),
                    })
                    .await;
                let Some(summary) = self.crawl_piece(&run, &client, &piece).await else {
                    break;
                };
                match summary.status {
                    SourceStatus::Error => {
                        errors += 1;
                        *failed_in_a_row.entry(source).or_default() += 1;
                    }
                    SourceStatus::Skipped => {
                        blocked.insert((source, piece.dataset.name.clone()));
                    }
                    _ => {
                        failed_in_a_row.remove(source);
                    }
                }
                fresh += summary.new_count;
                duplicate += summary.duplicate_count;
                let finished = HostEvent::Finished {
                    host: host.clone(),
                    index: piece.index,
                    summary,
                };
                let _ = run.events.send(finished).await;
            }

            if let Some(locks) = &run.locks
                && let Err(e) = locks.unlock(&host).await
            {
                tracing::warn!(host, error = %e, "kunci host tidak dilepas; dilepas saat run berakhir");
            }
            drop(worker);
            if run.cancel.is_cancelled() {
                break;
            }
        }

        let traffic = run.client.traffic(&host).await;
        let seconds = started.elapsed().as_secs_f64();
        metrics::histogram!("crawler_host_duration_seconds", "host" => host.clone()).record(seconds);
        for (kind, rows) in [("baru", fresh), ("duplikat", duplicate)] {
            metrics::counter!("crawler_host_rows_total", "host" => host.clone(), "jenis" => kind)
                .increment(rows as u64);
        }
        tracing::info!(
            host,
            pemicu = run.ctx.trigger.as_str(),
            durasi_detik = seconds,
            permintaan = traffic.requests,
            permintaan_gagal = traffic.failed,
            potongan_gagal = errors,
            baris_baru = fresh,
            baris_duplikat = duplicate,
            sisa = queue.len(),
            "worker host selesai"
        );
        HostReport {
            host,
            postponed: postponed.map(|reason| (reason, queue.into())),
        }
    }

    /// Fetch and store one piece; `None` when the run was cancelled before all of it was read. Such a piece leaves no
    /// trace, so the next run takes it again.
    async fn crawl_piece(
        &self,
        run: &HostRun,
        client: &HostClient,
        piece: &PlannedChunk,
    ) -> Option<RunSummary> {
        let (adapter, ds, chunk) = (piece.adapter.as_ref(), &piece.dataset, piece.chunk.as_ref());
        let client = &client.with_companions(adapter.companion_hosts(ds));
        let fetched = Self::fetch_piece(adapter, ds, client, run.ctx, chunk).await;
        if run.cancel.is_cancelled()
            && fetched
                .as_ref()
                .map_or(true, |o| o.failed_count > 0 || o.skipped_reason.is_some())
        {
            return None;
        }
        let (summary, complete) = self
            .persist_piece(adapter.source_code(), ds, client, run.ctx, chunk, fetched)
            .await;
        if let (true, true, Some(chunk)) = (run.ctx.is_backfill(), complete, chunk) {
            self.remember_chunk(adapter.source_code(), &ds.name, chunk, &summary.run_id)
                .await;
        }
        Some(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_named_without_case_scheme_or_port() {
        assert_eq!(
            host_of("https://WWW.bps.go.id/id/x").as_deref(),
            Some("www.bps.go.id")
        );
        assert_eq!(
            host_of("http://www.bps.go.id:8080/").as_deref(),
            Some("www.bps.go.id")
        );
        assert_eq!(host_of("bukan url"), None);
    }

    #[test]
    fn storing_never_uses_the_connections_of_the_locks() {
        let permits = |workers, connections| {
            CrawlLimits::new(workers, connections)
                .persists
                .available_permits()
        };
        assert_eq!(
            (permits(10, 2), permits(10, 6), permits(10, 8), permits(10, 40)),
            (1, 1, 3, 10)
        );
        assert_eq!(permits(2, 40), 2);
    }
}

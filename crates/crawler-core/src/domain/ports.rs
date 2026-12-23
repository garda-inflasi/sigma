//! Capability-based trait contracts for outbound HTTP and source adapters.

use std::time::Duration;

use async_trait::async_trait;
use chrono::NaiveDate;
use serde_json::Value;

use crate::domain::entities::{DatasetDefinition, FetchOutcome, TimeSeriesSpec};
use crate::domain::errors::CrawlerError;
use crate::incremental::{CrawlChunk, rolling_window, year_chunks};

/// Cookies of one anonymous session, sent to `host` only. A secret: it has no readable debug form.
#[derive(Clone)]
pub struct HttpSession {
    pub host: String,
    pub cookies: String,
}

impl std::fmt::Debug for HttpSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpSession").field("host", &self.host).finish_non_exhaustive()
    }
}

/// Minimal outbound HTTP interface required by online source adapters.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError>;
    async fn get_text(&self, url: &str, params: &[(&str, String)]) -> Result<String, CrawlerError>;
    /// `POST` a form to a read-only query endpoint and read its JSON answer.
    async fn post_form_json(&self, url: &str, _form: &[(&str, String)]) -> Result<Value, CrawlerError> {
        Err(CrawlerError::HttpFetch(format!("transport ini tidak mendukung POST ke {url}")))
    }
    /// Exchange a single-use address for a session; never retried, because the address is spent by the first try.
    async fn open_session(&self, _url: &str) -> Result<HttpSession, CrawlerError> {
        Err(CrawlerError::HttpFetch("transport ini tidak mendukung sesi".into()))
    }
    /// `GET` within `session`. [`CrawlerError::SessionRejected`] when the site asks for a new one.
    async fn get_text_in_session(
        &self,
        _session: &HttpSession,
        url: &str,
        _params: &[(&str, String)],
        _timeout: Duration,
    ) -> Result<String, CrawlerError> {
        Err(CrawlerError::HttpFetch(format!("transport ini tidak mendukung sesi ke {url}")))
    }
    fn redact_secrets(&self, text: &str) -> String;
}

/// Required contract for every source plugin.
#[async_trait]
pub trait SourceAdapter: Send + Sync {
    fn source_code(&self) -> &'static str;
    fn supports_backfill(&self) -> bool {
        false
    }
    fn list_datasets(&self) -> Vec<DatasetDefinition>;
    fn expected_series(&self, dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec>;
    /// Address this dataset is read from. Its host decides which worker runs the dataset, and requests to any other
    /// host are refused; a source spread over several hosts gives each of them its own dataset.
    fn target_url(&self, dataset: &DatasetDefinition) -> String;

    /// Further hosts this dataset reads. They get no lock of their own, so only name a host that nothing but this
    /// dataset uses: the lock on the host of `target_url` then covers it.
    fn companion_hosts(&self, _dataset: &DatasetDefinition) -> Vec<String> {
        Vec::new()
    }

    /// First day a backfill of this dataset asks for when the operator names none; `None` = the default of the source.
    fn first_day(&self, _dataset: &DatasetDefinition) -> Option<NaiveDate> {
        None
    }

    /// Pieces of a backfill of `[start, end]`, each stored and checkpointed on its own.
    fn backfill_chunks(&self, _dataset: &DatasetDefinition, start: NaiveDate, end: NaiveDate) -> Vec<CrawlChunk> {
        year_chunks(start, end)
    }

    /// Pieces of a daily run; more than one only for a source too large to hold in memory at once.
    fn daily_chunks(&self, _dataset: &DatasetDefinition, today: NaiveDate) -> Vec<CrawlChunk> {
        let (start, end) = rolling_window(today);
        vec![CrawlChunk::new(start, end)]
    }

    /// Read one piece of a daily run.
    async fn fetch_daily_chunk(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        today: NaiveDate,
        _chunk: &CrawlChunk,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        self.fetch_daily(dataset, client, today).await
    }

    /// Read one piece of a backfill.
    async fn fetch_backfill_chunk(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        chunk: &CrawlChunk,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        self.fetch_backfill(dataset, client, chunk.start, chunk.end).await
    }

    async fn fetch_daily(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError>;

    async fn fetch_backfill(
        &self,
        dataset: &DatasetDefinition,
        _client: &dyn HttpTransport,
        _start_date: NaiveDate,
        _end_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let _ = dataset;
        Ok(vec![FetchOutcome::skipped(
            format!("sumber {} tidak mendukung backfill historis", self.source_code()),
            "gunakan jadwal harian atau pilih sumber dengan backfill",
        )])
    }
}

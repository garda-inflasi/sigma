//! Capability-based trait contracts for outbound HTTP and source adapters.

use async_trait::async_trait;
use chrono::NaiveDate;
use serde_json::Value;

use crate::domain::entities::{DatasetDefinition, FetchOutcome, TimeSeriesSpec};
use crate::domain::errors::CrawlerError;
use crate::incremental::{CrawlChunk, rolling_window, year_chunks};

/// Minimal outbound HTTP interface required by online source adapters.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError>;
    async fn get_text(&self, url: &str, params: &[(&str, String)]) -> Result<String, CrawlerError>;
    /// `POST` a form to a read-only query endpoint and read its JSON answer.
    async fn post_form_json(&self, url: &str, _form: &[(&str, String)]) -> Result<Value, CrawlerError> {
        Err(CrawlerError::HttpFetch(format!("transport ini tidak mendukung POST ke {url}")))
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

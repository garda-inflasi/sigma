//! Capability-based trait contracts for outbound HTTP and source adapters.

use async_trait::async_trait;
use chrono::NaiveDate;
use serde_json::Value;

use crate::domain::entities::{DatasetDefinition, FetchOutcome, TimeSeriesSpec};
use crate::domain::errors::CrawlerError;

/// Minimal outbound HTTP interface required by online source adapters.
#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn get_json(&self, url: &str, params: &[(&str, String)]) -> Result<Value, CrawlerError>;
    async fn get_text(&self, url: &str, params: &[(&str, String)]) -> Result<String, CrawlerError>;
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

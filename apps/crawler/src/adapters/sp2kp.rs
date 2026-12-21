//! SP2KP Kemendag adapter plugin (explicitly skipped — gated by reCAPTCHA/no open API).

use async_trait::async_trait;
use chrono::NaiveDate;
use crawler_core::config::source_specs::{SP2KP_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DatasetDefinition, FetchOutcome, HttpTransport, SourceAdapter, TimeSeriesSpec,
};
use kernel::SecretString;

#[derive(Clone)]
pub struct Sp2kpKemendagAdapter {
    api_key: Option<SecretString>,
}

impl std::fmt::Debug for Sp2kpKemendagAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sp2kpKemendagAdapter")
            .field("has_api_key", &self.api_key.is_some())
            .finish()
    }
}

impl Sp2kpKemendagAdapter {
    pub fn new(api_key: Option<SecretString>) -> Self {
        Self { api_key }
    }
}

#[async_trait]
impl SourceAdapter for Sp2kpKemendagAdapter {
    fn source_code(&self) -> &'static str {
        "SP2KP"
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        vec![to_dataset(SP2KP_DATASET)]
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        Vec::new()
    }

    async fn fetch_daily(
        &self,
        _dataset: &DatasetDefinition,
        _client: &dyn HttpTransport,
        _target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![FetchOutcome::skipped(
            "endpoint publik SP2KP Kemendag mensyaratkan verifikasi reCAPTCHA dan tidak punya API terbuka",
            "ajukan akses resmi Kemendag bila tersedia",
        )])
    }
}

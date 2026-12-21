//! Active outbound ports for ingestion (#05).
//! The legacy duplicate `Fetcher` trait is intentionally removed and unified into `ConnectorPort`.

use async_trait::async_trait;
use kernel::KernelError;
use serde_json::Value;

use super::domain::{EksekusiStatus, RawPayloadItem, SumberData};

#[async_trait]
pub trait IngestionRepository: Send + Sync {
    async fn list_sources(&self) -> Result<Vec<SumberData>, KernelError>;
    async fn has_active_run(&self, sumber_id: &str) -> Result<bool, KernelError>;
    async fn begin_run(&self, sumber_id: &str, pemicu: &str) -> Result<i64, KernelError>;
    async fn finish_run(
        &self,
        run_id: i64,
        status: EksekusiStatus,
        ringkasan: Value,
    ) -> Result<(), KernelError>;
    async fn store_bronze_batch(
        &self,
        sumber_kode: &str,
        items: &[RawPayloadItem],
    ) -> Result<usize, KernelError>;
}

/// Unified connector port replacing both legacy `Connector` and unused `Fetcher`.
#[async_trait]
pub trait ConnectorPort: Send + Sync {
    fn source_code(&self) -> &'static str;
    async fn fetch_raw_json(&self, url: &str) -> Result<Value, KernelError>;
}

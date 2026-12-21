//! Operational dashboard read-model port (#08) — CQRS-lite pure contracts.
//! Uses `kernel::cache::CacheEpochPort` instead of duplicate `DashboardCache`/`RefresherPort`.

use async_trait::async_trait;
use kernel::{CakupanPeran, KernelError};
use serde_json::Value;

#[async_trait]
pub trait DashboardReadPort: Send + Sync {
    async fn operasional_kpi(&self, scope: &CakupanPeran) -> Result<Vec<Value>, KernelError>;
    async fn operasional_stok(&self, scope: &CakupanPeran) -> Result<Value, KernelError>;
    async fn operasional_logistik(&self, scope: &CakupanPeran) -> Result<Value, KernelError>;
}

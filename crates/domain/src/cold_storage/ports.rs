//! Active outbound port for cold storage (#13).

use async_trait::async_trait;
use kernel::KernelError;
use uuid::Uuid;

use super::domain::TransaksiStok;

#[async_trait]
pub trait ColdStorageRepository: Send + Sync {
    async fn record_stock_movement(&self, tx: &TransaksiStok) -> Result<Uuid, KernelError>;
}

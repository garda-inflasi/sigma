//! Active output ports for `harga` & `lapangan` (zero `*UseCase` traits).
//! Uses `kernel::cache::CacheEpochPort` (eliminating duplicate `DashboardRefreshTrigger`).

use async_trait::async_trait;
use kernel::{CakupanPeran, KernelError};
use uuid::Uuid;

use super::domain::{EntriHarga, EntriHargaVersi, LineageNode};

#[async_trait]
pub trait HargaRepository: Send + Sync {
    async fn get_by_id(&self, id: Uuid) -> Result<Option<EntriHarga>, KernelError>;
    async fn save(&self, entry: &EntriHarga) -> Result<(), KernelError>;
    async fn list_versi_batch(&self, ids: &[i64]) -> Result<Vec<EntriHargaVersi>, KernelError>;
    async fn list_lineage_batch(&self, ids: &[i64]) -> Result<Vec<LineageNode>, KernelError>;
}

#[async_trait]
pub trait HargaScopeRepository: Send + Sync {
    async fn load_scope(&self, user_id: Uuid, role: &str) -> Result<CakupanPeran, KernelError>;
}

#[async_trait]
pub trait LapanganRepository: Send + Sync {
    async fn user_accepted_ethics(&self, user_id: Uuid, version: &str) -> Result<bool, KernelError>;
}

/// Unified object-storage port replacing duplicate `PhotoStorage` enum/trait in `lapangan`.
#[async_trait]
pub trait ObjectStorePort: Send + Sync {
    async fn put_object(&self, key: &str, bytes: &[u8], content_type: &str) -> Result<String, KernelError>;
    async fn get_object(&self, key: &str) -> Result<Option<(Vec<u8>, String)>, KernelError>;
}

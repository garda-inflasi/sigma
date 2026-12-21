//! Concrete `ColdStorageService` enforcing stock movement invariants & audit recording.

use std::sync::Arc;

use kernel::{AuditAppender, AuditEvent, KernelError};
use uuid::Uuid;

use super::domain::{TransaksiStok, validate_transaksi_stok};
use super::ports::ColdStorageRepository;

pub struct ColdStorageService {
    repo: Arc<dyn ColdStorageRepository>,
    audit: Arc<dyn AuditAppender>,
}

impl std::fmt::Debug for ColdStorageService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ColdStorageService").finish()
    }
}

impl ColdStorageService {
    pub fn new(repo: Arc<dyn ColdStorageRepository>, audit: Arc<dyn AuditAppender>) -> Self {
        Self { repo, audit }
    }

    #[tracing::instrument(skip(self))]
    pub async fn catat_transaksi(&self, tx: &TransaksiStok) -> Result<Uuid, KernelError> {
        validate_transaksi_stok(tx)?;
        let id = self.repo.record_stock_movement(tx).await?;
        let ev = AuditEvent::new("COLD_STORAGE_TRANSAKSI", "transaksi_stok", "BERHASIL")
            .with_entity_id(id.to_string());
        self.audit.append(&ev).await?;
        Ok(id)
    }
}

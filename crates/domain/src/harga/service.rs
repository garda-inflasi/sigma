//! Concrete `HargaService` orchestrating 3-role SoD, `DITOLAK` audit, fail-closed scope,
//! and explicit `CacheEpochPort` invalidation (never swallows errors silently).

use std::sync::Arc;

use kernel::{AuditAppender, AuditEvent, CacheEpochPort, DASHBOARD_EPOCH_KEY, KernelError};
use uuid::Uuid;

use super::domain::{BulkHargaAction, EntriHarga};
use super::ports::{HargaRepository, HargaScopeRepository};

pub struct HargaService {
    repo: Arc<dyn HargaRepository>,
    scope_repo: Arc<dyn HargaScopeRepository>,
    audit: Arc<dyn AuditAppender>,
    cache_epoch: Arc<dyn CacheEpochPort>,
}

impl std::fmt::Debug for HargaService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HargaService").finish()
    }
}

impl HargaService {
    pub fn new(
        repo: Arc<dyn HargaRepository>,
        scope_repo: Arc<dyn HargaScopeRepository>,
        audit: Arc<dyn AuditAppender>,
        cache_epoch: Arc<dyn CacheEpochPort>,
    ) -> Self {
        Self {
            repo,
            scope_repo,
            audit,
            cache_epoch,
        }
    }

    /// Apply one `VALIDASI` / `PUBLIKASI` / `TOLAK` transition with fail-closed scope check,
    /// 3-role SoD enforcement, atomic `DITOLAK` audit recording, and explicit cache-epoch bump.
    #[tracing::instrument(skip(self))]
    pub async fn apply_bulk_action(
        &self,
        entry_id: Uuid,
        action: BulkHargaAction,
        actor_id: Uuid,
        actor_role: &str,
    ) -> Result<EntriHarga, KernelError> {
        let scope = self.scope_repo.load_scope(actor_id, actor_role).await?;
        let mut entry = self
            .repo
            .get_by_id(entry_id)
            .await?
            .ok_or_else(|| KernelError::NotFound("entri harga tidak ditemukan".into()))?;

        let allowed = match &scope {
            kernel::CakupanPeran::All => true,
            kernel::CakupanPeran::Kabupaten(kab) => kab == &entry.wilayah_kode,
            kernel::CakupanPeran::OwnOnly(uid) => uid == &entry.pencatat_id.to_string(),
        };
        if !allowed {
            return Err(KernelError::NotFound("entri harga tidak ditemukan".into()));
        }

        let res = match action {
            BulkHargaAction::Validasi => entry.validate_by(actor_id),
            BulkHargaAction::Publikasi => entry.publish_by(actor_id),
            BulkHargaAction::Tolak => {
                if entry.pencatat_id == actor_id {
                    Err(super::domain::SodViolation {
                        reason: "pencatat tidak boleh menolak entrinya sendiri".into(),
                        audit_hasil: "DITOLAK",
                    })
                } else {
                    entry.status = super::domain::StatusHarga::Ditolak;
                    entry.versi += 1;
                    Ok(())
                }
            }
        };

        if let Err(violation) = res {
            let ev = AuditEvent::new(format!("HARGA_{action:?}").to_uppercase(), "entri_harga", violation.audit_hasil)
                .with_entity_id(entry_id.to_string());
            self.audit.append(&ev).await?;
            return Err(KernelError::Forbidden(violation.reason));
        }

        self.repo.save(&entry).await?;
        let ok_ev = AuditEvent::new(format!("HARGA_{action:?}").to_uppercase(), "entri_harga", "BERHASIL")
            .with_entity_id(entry_id.to_string());
        self.audit.append(&ok_ev).await?;

        if matches!(action, BulkHargaAction::Validasi | BulkHargaAction::Publikasi)
            && let Err(err) = self.cache_epoch.incr_epoch(DASHBOARD_EPOCH_KEY).await
        {
            tracing::warn!(error = %err, key = DASHBOARD_EPOCH_KEY, "gagal menaikkan epoch cache dashboard");
        }

        Ok(entry)
    }
}

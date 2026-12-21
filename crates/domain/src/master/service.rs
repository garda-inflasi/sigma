//! Concrete `MasterService` enforcing SoD on change-proposal decisions & audit recording.

use std::sync::Arc;

use kernel::{AuditAppender, AuditEvent, KernelError};
use uuid::Uuid;

use super::domain::{UsulanPerubahan, UsulanStatus, ensure_usulan_sod};
use super::ports::MasterRepository;

pub struct MasterService {
    repo: Arc<dyn MasterRepository>,
    audit: Arc<dyn AuditAppender>,
}

impl std::fmt::Debug for MasterService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MasterService").finish()
    }
}

impl MasterService {
    pub fn new(repo: Arc<dyn MasterRepository>, audit: Arc<dyn AuditAppender>) -> Self {
        Self { repo, audit }
    }

    #[tracing::instrument(skip(self))]
    pub async fn putuskan_usulan(
        &self,
        id: Uuid,
        setuju: bool,
        actor_id: Uuid,
    ) -> Result<UsulanPerubahan, KernelError> {
        let mut usulan = self
            .repo
            .get_usulan(id)
            .await?
            .ok_or_else(|| KernelError::NotFound("usulan perubahan master tidak ditemukan".into()))?;
        if let Err(err) = ensure_usulan_sod(&usulan, actor_id) {
            let ev = AuditEvent::new("MASTER_USULAN_PUTUSKAN", "master_perubahan", "DITOLAK")
                .with_entity_id(id.to_string());
            self.audit.append(&ev).await?;
            return Err(err);
        }
        usulan.status = if setuju {
            UsulanStatus::Disetujui
        } else {
            UsulanStatus::Ditolak
        };
        usulan.diputuskan_oleh = Some(actor_id);
        usulan.versi += 1;
        self.repo.save_usulan(&usulan).await?;
        let ev = AuditEvent::new("MASTER_USULAN_PUTUSKAN", "master_perubahan", "BERHASIL")
            .with_entity_id(id.to_string());
        self.audit.append(&ev).await?;
        Ok(usulan)
    }
}

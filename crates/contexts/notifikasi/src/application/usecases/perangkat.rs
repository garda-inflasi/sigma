use std::sync::Arc;

use async_trait::async_trait;

use crate::application::NotifikasiError;
use crate::application::ports::inbound::{
    DaftarPerangkat, DaftarPerangkatCommand, HapusPerangkat, HapusPerangkatCommand, PerangkatTerdaftar,
};
use crate::application::ports::outbound::{JejakPerangkat, PerangkatBaru, PerangkatUow};
use crate::domain::perangkat::{Platform, TokenPush, parse_topik};

pub(super) struct PerangkatService {
    pub(super) uow: Arc<dyn PerangkatUow>,
}

#[async_trait]
impl DaftarPerangkat for PerangkatService {
    #[tracing::instrument(name = "daftar_perangkat_push", skip_all)]
    async fn jalankan(&self, cmd: DaftarPerangkatCommand) -> Result<PerangkatTerdaftar, NotifikasiError> {
        let baru = PerangkatBaru {
            pengguna_id: cmd.pengguna_id,
            sesi_id: cmd.sesi_id.ok_or(NotifikasiError::SesiBerakhir)?,
            perangkat_id: cmd.perangkat_id,
            platform: Platform::parse(&cmd.platform)?,
            token: TokenPush::parse(&cmd.token)?,
            topik: parse_topik(&cmd.topik)?,
        };
        let mut tx = self.uow.mulai().await?;
        if !tx.is_sesi_hidup(baru.pengguna_id, baru.sesi_id).await? {
            return Err(NotifikasiError::SesiBerakhir);
        }
        let hasil = tx.simpan(&baru).await?;
        // Tokens change often; only a new phone is worth a line in the audit trail.
        if hasil.is_baru {
            tx.audit(
                &cmd.pelaku,
                cmd.pengguna_id,
                hasil.id,
                JejakPerangkat::Didaftarkan,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(hasil)
    }
}

#[async_trait]
impl HapusPerangkat for PerangkatService {
    #[tracing::instrument(name = "hapus_perangkat_push", skip_all)]
    async fn jalankan(&self, cmd: HapusPerangkatCommand) -> Result<(), NotifikasiError> {
        let mut tx = self.uow.mulai().await?;
        if !tx.hapus(cmd.pengguna_id, cmd.id).await? {
            return Err(NotifikasiError::PerangkatTidakAda);
        }
        tx.audit(&cmd.pelaku, cmd.pengguna_id, cmd.id, JejakPerangkat::Dihapus)
            .await?;
        tx.commit().await?;
        Ok(())
    }
}

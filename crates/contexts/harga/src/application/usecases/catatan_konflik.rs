use std::sync::Arc;

use async_trait::async_trait;

use crate::application::HargaError;
use crate::application::ports::inbound::{CatatanKonflik, CatatanKonflikCommand, EntriDiubah};
use crate::application::ports::outbound::{HargaUow, JejakPerubahan};
use crate::domain::penyelesaian::{Catatan, Langkah, putuskan_catatan};
use crate::domain::status::StatusEntri;

pub(super) struct CatatanKonflikService {
    pub(super) uow: Arc<dyn HargaUow>,
}

#[async_trait]
impl CatatanKonflik for CatatanKonflikService {
    #[tracing::instrument(name = "catatan_konflik", skip_all, fields(entri_id = %cmd.id))]
    async fn jalankan(&self, cmd: CatatanKonflikCommand) -> Result<EntriDiubah, HargaError> {
        let (petugas, id) = (cmd.petugas_id, cmd.id);
        let catatan = Catatan::parse(&cmd.catatan)?;
        let mut tx = self.uow.mulai().await?;
        let entri = tx.kunci_entri(petugas, id).await?;
        let mut entri = entri.ok_or(HargaError::EntriTidakDitemukan)?;
        let lama = entri.kiriman.catatan.take();
        let langkah = putuskan_catatan(entri.entri.status, lama.as_deref(), &catatan);
        entri.kiriman.catatan = Some(catatan.as_str().into());
        if langkah.map_err(HargaError::Ditolak)? == Langkah::SudahBegitu {
            return Ok(entri.into());
        }
        entri.entri.versi = tx.beri_catatan(petugas, id, &catatan).await?;
        entri.entri.status = StatusEntri::Diajukan;
        let jejak = JejakPerubahan::Catatan {
            dari: lama.as_deref(),
            ke: &catatan,
        };
        tx.audit_perubahan(&cmd.pelaku, petugas, id, &jejak).await?;
        tx.commit().await?;
        Ok(entri.into())
    }
}

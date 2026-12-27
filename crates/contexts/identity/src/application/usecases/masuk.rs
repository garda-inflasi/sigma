use std::sync::Arc;

use async_trait::async_trait;

use super::IdentitasDeps;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{HasilMasuk, Masuk, MasukCommand};
use crate::application::ports::outbound::Percobaan;
use crate::domain::akun::{Metode, email_baku};

pub(super) struct MasukService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl Masuk for MasukService {
    #[tracing::instrument(name = "masuk", skip_all)]
    async fn jalankan(&self, cmd: MasukCommand) -> Result<HasilMasuk, IdentitasError> {
        let d = &self.0;
        let email = email_baku(&cmd.email);
        let kunci = d.kripto.hash(&email);
        if let Percobaan::TerkunciSampai(sampai) = d.percobaan.mulai(&kunci).await? {
            return Err(IdentitasError::AkunTerkunci { sampai });
        }
        let akun = d.queries.akun_by_email(&email).await?.filter(|a| a.is_aktif);
        let id = akun.as_ref().map(|a| a.id);
        let tersimpan = akun.as_ref().and_then(|a| a.sandi.as_ref());
        // Judged also without an account, so that the answer takes as long.
        let is_cocok = d.sandi.is_cocok(&cmd.sandi, tersimpan).await?;
        let Some(akun) = akun.filter(|_| is_cocok) else {
            d.catat_gagal(id, &cmd.asal, "SANDI_SALAH").await;
            return Err(IdentitasError::KredensialSalah);
        };
        d.percobaan.berhasil(&kunci).await?;
        let tx = d.uow.mulai().await?;
        d.setelah_langkah_pertama(tx, akun, Metode::Sandi, &cmd.asal)
            .await
    }
}

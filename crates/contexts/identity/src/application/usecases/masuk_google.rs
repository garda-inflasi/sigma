use std::sync::Arc;

use async_trait::async_trait;

use super::IdentitasDeps;
use crate::application::ports::inbound::{
    AwalGoogle, BuktiGoogle, HasilMasuk, MasukGoogle, MasukGoogleCommand,
};
use crate::application::ports::outbound::TantanganGoogle;
use crate::application::{GalatGoogle, IdentitasError};
use crate::domain::akun::{Metode, email_baku};

pub(super) struct MasukGoogleService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl MasukGoogle for MasukGoogleService {
    fn is_aktif(&self) -> bool {
        self.0.google.is_aktif()
    }

    async fn mulai(&self) -> Result<AwalGoogle, IdentitasError> {
        let d = &self.0;
        let (awal, verifier) = d.google.mulai()?;
        let tantangan = TantanganGoogle {
            nonce: awal.nonce.clone(),
            verifier,
        };
        d.state_google
            .simpan(&d.kripto.hash(&awal.state), &tantangan)
            .await?;
        Ok(awal)
    }

    #[tracing::instrument(name = "masuk_google", skip_all)]
    async fn jalankan(&self, cmd: MasukGoogleCommand) -> Result<HasilMasuk, IdentitasError> {
        let d = &self.0;
        if !d.google.is_aktif() {
            return Err(GalatGoogle::Nonaktif.into());
        }
        let hash = d.kripto.hash(cmd.state.trim());
        let tantangan = d.state_google.pakai(&hash).await?;
        let tantangan = tantangan.ok_or(IdentitasError::StateGoogleTidakValid)?;
        let google = match &cmd.bukti {
            BuktiGoogle::Kode(kode) => d.google.dari_kode(kode, &tantangan).await?,
            BuktiGoogle::IdToken(token) => d.google.dari_id_token(token, &tantangan.nonce).await?,
        };
        let akun = d.queries.akun_by_email(&email_baku(&google.email)).await?;
        let akun = akun
            .filter(|a| a.is_aktif)
            .ok_or(IdentitasError::GoogleTidakTerdaftar)?;
        let mut tx = d.uow.mulai().await?;
        tx.tautkan_google(akun.id, &google.subject).await?;
        d.setelah_langkah_pertama(tx, akun, Metode::Google, &cmd.asal)
            .await
    }
}

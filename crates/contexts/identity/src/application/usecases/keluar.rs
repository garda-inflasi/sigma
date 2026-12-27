use std::sync::Arc;

use async_trait::async_trait;
use serde_json::json;
use uuid::Uuid;

use super::IdentitasDeps;
use super::penerbit::jejak_perangkat;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{BuktiKeluar, Keluar, KeluarSemua, SesiPemanggil};
use crate::application::ports::outbound::Jejak;
use crate::domain::sesi::Asal;

impl IdentitasDeps {
    /// End one session of the account; `false` when it has none with this id.
    pub(super) async fn akhiri_sesi(
        &self,
        pengguna_id: Uuid,
        sesi_id: Uuid,
        aksi: &'static str,
        asal: &Asal,
    ) -> Result<bool, IdentitasError> {
        let mut tx = self.uow.mulai().await?;
        let Some(perangkat) = tx.cabut_sesi(pengguna_id, sesi_id).await? else {
            return Ok(false);
        };
        tx.audit(Jejak {
            entitas: ("sesi", sesi_id.to_string()),
            metadata: Some(json!({ "sesi": jejak_perangkat(&perangkat) })),
            ..Jejak::akun(pengguna_id, aksi, asal)
        })
        .await?;
        tx.commit().await?;
        self.penanda.tandai(&[sesi_id]).await;
        Ok(true)
    }

    /// End every session of the account except `kecuali`, and tell how many.
    pub(super) async fn akhiri_semua(
        &self,
        pengguna_id: Uuid,
        kecuali: Option<Uuid>,
        aksi: &'static str,
        asal: &Asal,
    ) -> Result<usize, IdentitasError> {
        let mut tx = self.uow.mulai().await?;
        let dicabut = tx.cabut_semua(pengguna_id, kecuali).await?;
        tx.audit(Jejak {
            metadata: Some(json!({ "jumlah_sesi": dicabut.len() })),
            ..Jejak::akun(pengguna_id, aksi, asal)
        })
        .await?;
        tx.commit().await?;
        self.penanda.tandai(&dicabut).await;
        Ok(dicabut.len())
    }
}

pub(super) struct KeluarService(pub(super) Arc<IdentitasDeps>);

impl KeluarService {
    async fn pemilik(
        &self,
        bukti: BuktiKeluar,
        asal: &Asal,
    ) -> Result<Option<SesiPemanggil>, IdentitasError> {
        let d = &self.0;
        let (akses, refresh) = match bukti {
            BuktiKeluar::Pemanggil(p) => return Ok(Some(p)),
            BuktiKeluar::Token { akses, refresh } => (akses, refresh),
        };
        if let Some(p) = akses.and_then(|t| d.kripto.baca_akses(&t)) {
            return Ok(Some(p));
        }
        let Some(refresh) = refresh else { return Ok(None) };
        let mut tx = d.uow.mulai().await?;
        let token = tx
            .kunci_token(&d.kripto.hash(refresh.expose()), asal.klien)
            .await?;
        Ok(token.map(|t| SesiPemanggil {
            pengguna_id: t.pengguna_id,
            sesi_id: Some(t.sesi_id),
            impersonasi_id: t.impersonasi.map(|i| i.id),
        }))
    }
}

#[async_trait]
impl Keluar for KeluarService {
    #[tracing::instrument(name = "keluar", skip_all)]
    async fn jalankan(&self, bukti: BuktiKeluar, asal: Asal) -> Result<(), IdentitasError> {
        let d = &self.0;
        let Some(sesi) = self.pemilik(bukti, &asal).await? else {
            return Ok(());
        };
        if let Some(id) = sesi.impersonasi_id {
            let dicabut = d.impersonasi.akhiri(id, &asal).await?;
            d.penanda.tandai(dicabut.as_slice()).await;
        } else if let Some(sesi_id) = sesi.sesi_id
            && !d.akhiri_sesi(sesi.pengguna_id, sesi_id, "LOGOUT", &asal).await?
        {
            // Ended before; its access token may still be around.
            d.penanda.tandai(&[sesi_id]).await;
        }
        Ok(())
    }
}

pub(super) struct KeluarSemuaService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl KeluarSemua for KeluarSemuaService {
    #[tracing::instrument(name = "keluar_semua", skip_all)]
    async fn jalankan(&self, pengguna_id: Uuid, asal: Asal) -> Result<usize, IdentitasError> {
        self.0.akhiri_semua(pengguna_id, None, "LOGOUT_ALL", &asal).await
    }
}

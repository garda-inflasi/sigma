use std::sync::Arc;

use async_trait::async_trait;
use kernel::mask_phone;
use serde_json::json;
use uuid::Uuid;

use super::IdentitasDeps;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{ProfilLengkap, ProfilSaya, UbahProfil, UbahProfilCommand};
use crate::application::ports::outbound::{Jejak, Kontak};
use crate::domain::profil::{nama_valid, telepon_valid};

pub(super) struct ProfilSayaService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl ProfilSaya for ProfilSayaService {
    async fn jalankan(&self, pengguna_id: Uuid) -> Result<ProfilLengkap, IdentitasError> {
        let profil = self.0.queries.profil(pengguna_id).await?;
        let profil = profil.ok_or(IdentitasError::AkunTidakAda)?;
        let izin = self.0.queries.izin(&profil.akun).await?;
        Ok(ProfilLengkap { profil, izin })
    }
}

pub(super) struct UbahProfilService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl UbahProfil for UbahProfilService {
    #[tracing::instrument(name = "ubah_profil", skip_all)]
    async fn jalankan(&self, cmd: UbahProfilCommand) -> Result<(), IdentitasError> {
        let nama = cmd.nama.as_deref().map(nama_valid).transpose();
        let nama = nama.map_err(IdentitasError::ProfilTidakValid)?;
        let telepon = cmd.telepon.as_deref().map(telepon_valid).transpose();
        let telepon = telepon.map_err(IdentitasError::ProfilTidakValid)?;
        let mut tx = self.0.uow.mulai().await?;
        let lama = tx.kunci_kontak(cmd.pengguna_id).await?;
        let lama = lama.ok_or(IdentitasError::AkunTidakAda)?;
        let mut baru = lama.clone();
        if let Some(nama) = nama {
            baru.nama = nama;
        }
        if let Some(telepon) = telepon {
            baru.telepon = telepon;
        }
        if baru == lama {
            return Ok(());
        }
        tx.ubah_kontak(cmd.pengguna_id, &baru).await?;
        let isi = |k: &Kontak| json!({ "nama": k.nama, "telepon": k.telepon.as_deref().map(mask_phone) });
        tx.audit(Jejak {
            sebelum: Some(isi(&lama)),
            sesudah: Some(isi(&baru)),
            ..Jejak::akun(cmd.pengguna_id, "UPDATE_PROFIL", &cmd.asal)
        })
        .await?;
        Ok(tx.commit().await?)
    }
}

//! Signing in with the fingerprint, face or PIN of a device its owner enrolled before.

use std::sync::Arc;

use async_trait::async_trait;
use kernel::SecretString;
use serde_json::json;
use uuid::Uuid;

use super::IdentitasDeps;
use crate::application::ports::inbound::{
    AwalPasskey, DaftarPasskey, DaftarPasskeyCommand, KelolaPasskey, KonfirmasiSandiCommand, MasukPasskey,
    MasukPasskeyCommand, SesiTerbit,
};
use crate::application::ports::outbound::Jejak;
use crate::application::{GalatPasskey, IdentitasError};
use crate::domain::akun::Metode;
use crate::domain::passkey::{MAKS_PASSKEY, Passkey, nama_perangkat};
use crate::domain::sesi::Asal;

impl IdentitasDeps {
    async fn simpan_tantangan(
        &self,
        pengguna_id: Option<Uuid>,
        keadaan: &str,
    ) -> Result<SecretString, IdentitasError> {
        let tantangan = self.kripto.token_acak();
        let hash = self.kripto.hash(tantangan.expose());
        self.tantangan_passkey.simpan(&hash, pengguna_id, keadaan).await?;
        Ok(tantangan)
    }

    async fn pakai_tantangan(
        &self,
        pengguna_id: Option<Uuid>,
        tantangan: &SecretString,
    ) -> Result<Option<String>, IdentitasError> {
        let hash = self.kripto.hash(tantangan.expose().trim());
        Ok(self.tantangan_passkey.pakai(&hash, pengguna_id).await?)
    }
}

/// `ditolak` is what the user is told; why goes to the log.
fn galat(e: GalatPasskey, ditolak: IdentitasError) -> IdentitasError {
    match e {
        GalatPasskey::Nonaktif => IdentitasError::PasskeyNonaktif,
        GalatPasskey::Ditolak(alasan) => {
            tracing::info!(alasan, "jawaban passkey ditolak");
            ditolak
        }
        GalatPasskey::Repo(e) => e.into(),
    }
}

pub(super) struct DaftarPasskeyService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl DaftarPasskey for DaftarPasskeyService {
    #[tracing::instrument(name = "daftar_passkey_mulai", skip_all)]
    async fn mulai(&self, cmd: KonfirmasiSandiCommand) -> Result<AwalPasskey, IdentitasError> {
        let d = &self.0;
        if !d.passkey.is_aktif() {
            return Err(IdentitasError::PasskeyNonaktif);
        }
        let akun = d.akun_aktif(cmd.pengguna_id).await?;
        d.konfirmasi_sandi(&akun, &cmd.sandi).await?;
        let terdaftar = d.queries.kunci_passkey(akun.id).await?;
        if terdaftar.len() >= MAKS_PASSKEY {
            return Err(IdentitasError::PasskeyPenuh);
        }
        let awal = d.passkey.mulai_daftar(&akun, &terdaftar);
        let (opsi, keadaan) = awal.map_err(|e| galat(e, IdentitasError::PasskeyGagalDaftar))?;
        let tantangan = d.simpan_tantangan(Some(akun.id), &keadaan).await?;
        Ok(AwalPasskey { tantangan, opsi })
    }

    #[tracing::instrument(name = "daftar_passkey", skip_all)]
    async fn jalankan(&self, cmd: DaftarPasskeyCommand) -> Result<Passkey, IdentitasError> {
        let d = &self.0;
        let keadaan = d.pakai_tantangan(Some(cmd.pengguna_id), &cmd.tantangan).await?;
        let keadaan = keadaan.ok_or(IdentitasError::PasskeyGagalDaftar)?;
        let kredensial = d
            .passkey
            .selesai_daftar(&keadaan, &cmd.jawaban)
            .map_err(|e| galat(e, IdentitasError::PasskeyGagalDaftar))?;
        let mut tx = d.uow.mulai().await?;
        // Held until the end, so that two devices at once cannot pass the limit.
        tx.kunci_kontak(cmd.pengguna_id)
            .await?
            .ok_or(IdentitasError::AkunTidakAda)?;
        if tx.jumlah_passkey(cmd.pengguna_id).await? >= MAKS_PASSKEY {
            return Err(IdentitasError::PasskeyPenuh);
        }
        let nama = nama_perangkat(cmd.nama.as_deref());
        let passkey = tx
            .simpan_passkey(cmd.pengguna_id, &kredensial, &nama)
            .await?
            .ok_or(IdentitasError::PasskeyGagalDaftar)?;
        tx.audit(Jejak {
            sesudah: Some(json!({ "passkey_id": passkey.id, "nama": passkey.nama })),
            ..Jejak::akun(cmd.pengguna_id, "PASSKEY_DAFTAR", &cmd.asal)
        })
        .await?;
        tx.commit().await?;
        Ok(passkey)
    }
}

pub(super) struct MasukPasskeyService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl MasukPasskey for MasukPasskeyService {
    fn is_aktif(&self) -> bool {
        self.0.passkey.is_aktif()
    }

    async fn mulai(&self) -> Result<AwalPasskey, IdentitasError> {
        let d = &self.0;
        let awal = d.passkey.mulai_masuk();
        let (opsi, keadaan) = awal.map_err(|e| galat(e, IdentitasError::PasskeyDitolak))?;
        let tantangan = d.simpan_tantangan(None, &keadaan).await?;
        Ok(AwalPasskey { tantangan, opsi })
    }

    #[tracing::instrument(name = "masuk_passkey", skip_all)]
    async fn jalankan(&self, cmd: MasukPasskeyCommand) -> Result<SesiTerbit, IdentitasError> {
        let d = &self.0;
        let ditolak = || IdentitasError::PasskeyDitolak;
        let keadaan = d
            .pakai_tantangan(None, &cmd.tantangan)
            .await?
            .ok_or_else(ditolak)?;
        let (pengguna_id, kredensial_id) = d.passkey.pemilik(&cmd.jawaban).ok_or_else(ditolak)?;
        let mut tx = d.uow.mulai().await?;
        let tersimpan = tx.kunci_kredensial(&kredensial_id).await?;
        let tersimpan = tersimpan
            .filter(|t| t.pengguna_id == pengguna_id)
            .ok_or_else(ditolak)?;
        let kunci = match d.passkey.selesai_masuk(&keadaan, &cmd.jawaban, &tersimpan.kunci) {
            Ok(kunci) => kunci,
            Err(e) => {
                drop(tx);
                d.catat_gagal(Some(pengguna_id), &cmd.asal, "PASSKEY_DITOLAK")
                    .await;
                return Err(galat(e, ditolak()));
            }
        };
        let akun = tx
            .akun(pengguna_id)
            .await?
            .filter(|a| a.is_aktif)
            .ok_or_else(ditolak)?;
        tx.catat_pakai_passkey(tersimpan.id, &kunci, d.clock.now())
            .await?;
        // User verification is required, so this was the device and its owner: two factors already.
        d.mulai_sesi(tx, akun, Metode::Passkey, &cmd.asal).await
    }
}

pub(super) struct KelolaPasskeyService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl KelolaPasskey for KelolaPasskeyService {
    async fn daftar(&self, pengguna_id: Uuid) -> Result<Vec<Passkey>, IdentitasError> {
        Ok(self.0.queries.passkey(pengguna_id).await?)
    }

    #[tracing::instrument(name = "hapus_passkey", skip_all)]
    async fn hapus(&self, pengguna_id: Uuid, id: Uuid, asal: Asal) -> Result<(), IdentitasError> {
        let mut tx = self.0.uow.mulai().await?;
        let nama = tx.hapus_passkey(pengguna_id, id).await?;
        let nama = nama.ok_or(IdentitasError::PasskeyTidakAda)?;
        tx.audit(Jejak {
            sebelum: Some(json!({ "passkey_id": id, "nama": nama })),
            ..Jejak::akun(pengguna_id, "PASSKEY_HAPUS", &asal)
        })
        .await?;
        Ok(tx.commit().await?)
    }
}

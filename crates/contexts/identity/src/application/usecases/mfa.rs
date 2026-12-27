//! Turning the second step on and off.

use std::sync::Arc;

use async_trait::async_trait;
use kernel::SecretString;
use serde_json::json;
use uuid::Uuid;

use super::IdentitasDeps;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{
    AktifkanMfa, AktifkanMfaCommand, KodeCadanganBaru, KonfirmasiSandiCommand, MfaAktif, NonaktifkanMfa,
    RahasiaMfa, SiapkanMfa,
};
use crate::application::ports::outbound::{Jejak, Percobaan};
use crate::domain::kode::{JUMLAH_KODE_CADANGAN, is_kode_totp, teks_kode_cadangan};
use crate::domain::sesi::Asal;

impl IdentitasDeps {
    fn kode_cadangan_baru(&self, pengguna_id: Uuid) -> (Vec<SecretString>, Vec<String>) {
        let kode: Vec<_> = (0..JUMLAH_KODE_CADANGAN)
            .map(|_| self.kripto.kode_cadangan())
            .collect();
        let id = pengguna_id.to_string();
        let hash = kode
            .iter()
            .map(|k| self.kripto.hash(&teks_kode_cadangan(&id, k.expose())))
            .collect();
        (kode, hash)
    }
}

pub(super) struct SiapkanMfaService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl SiapkanMfa for SiapkanMfaService {
    #[tracing::instrument(name = "siapkan_mfa", skip_all)]
    async fn jalankan(&self, pengguna_id: Uuid, asal: Asal) -> Result<RahasiaMfa, IdentitasError> {
        let d = &self.0;
        let akun = d.akun_aktif(pengguna_id).await?;
        let (segel, rahasia) = d.kripto.totp_baru(&akun.email)?;
        let mut tx = d.uow.mulai().await?;
        if !tx.simpan_rahasia_totp(akun.id, &segel).await? {
            return Err(IdentitasError::MfaSudahAktif);
        }
        tx.audit(Jejak::akun(akun.id, "MFA_SETUP", &asal)).await?;
        tx.commit().await?;
        Ok(rahasia)
    }
}

pub(super) struct AktifkanMfaService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl AktifkanMfa for AktifkanMfaService {
    #[tracing::instrument(name = "aktifkan_mfa", skip_all)]
    async fn jalankan(&self, cmd: AktifkanMfaCommand) -> Result<MfaAktif, IdentitasError> {
        let d = &self.0;
        let id = cmd.pemanggil.pengguna_id;
        let kunci = d.kunci_mfa(id);
        if let Percobaan::TerkunciSampai(sampai) = d.percobaan.mulai(&kunci).await? {
            return Err(IdentitasError::TerlaluSering { sampai });
        }
        let mut tx = d.uow.mulai().await?;
        // Held until the end: another `setup` cannot replace the secret between the check and the activation.
        tx.kunci_kontak(id).await?.ok_or(IdentitasError::AkunTidakAda)?;
        let akun = tx.akun(id).await?.ok_or(IdentitasError::AkunTidakAda)?;
        if akun.mfa_aktif {
            return Err(IdentitasError::MfaSudahAktif);
        }
        let totp = akun.totp.as_ref().ok_or(IdentitasError::MfaBelumDisiapkan)?;
        let kode = cmd.kode.expose().trim();
        let langkah = if is_kode_totp(kode) {
            d.kripto
                .langkah_totp(&totp.rahasia, kode, totp.langkah_terakhir, d.clock.now())?
        } else {
            None
        };
        let langkah = langkah.ok_or(IdentitasError::KodeAktivasiSalah)?;
        // The code that turned it on cannot sign in as well.
        if !tx.majukan_totp(id, langkah).await? {
            return Err(IdentitasError::KodeAktivasiSalah);
        }
        let (kode_cadangan, hash) = d.kode_cadangan_baru(id);
        tx.ubah_mfa(id, true).await?;
        tx.ganti_kode_cadangan(id, &hash).await?;
        let hasil = d.ganti_sesi(tx.as_mut(), cmd.pemanggil, &cmd.asal).await?;
        tx.audit(Jejak {
            sesudah: Some(json!({ "mfa_aktif": true })),
            ..Jejak::akun(id, "MFA_VERIFY", &cmd.asal)
        })
        .await?;
        tx.commit().await?;
        d.penanda.tandai(&hasil.dicabut).await;
        if let Err(e) = d.percobaan.berhasil(&kunci).await {
            tracing::warn!(error = %e, "hitungan percobaan kode MFA gagal dihapus");
        }
        Ok(MfaAktif {
            kode_cadangan,
            sesi: hasil.sesi,
        })
    }
}

pub(super) struct KodeCadanganBaruService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl KodeCadanganBaru for KodeCadanganBaruService {
    #[tracing::instrument(name = "kode_cadangan_baru", skip_all)]
    async fn jalankan(&self, cmd: KonfirmasiSandiCommand) -> Result<Vec<SecretString>, IdentitasError> {
        let d = &self.0;
        let akun = d.akun_aktif(cmd.pengguna_id).await?;
        if !akun.mfa_aktif {
            return Err(IdentitasError::MfaBelumAktif);
        }
        d.konfirmasi_sandi(&akun, &cmd.sandi).await?;
        let (kode, hash) = d.kode_cadangan_baru(akun.id);
        let mut tx = d.uow.mulai().await?;
        tx.ganti_kode_cadangan(akun.id, &hash).await?;
        tx.audit(Jejak {
            sesudah: Some(json!({ "mfa_aktif": true })),
            metadata: Some(json!({ "kode_cadangan": "DIBUAT_ULANG" })),
            ..Jejak::akun(akun.id, "MFA_VERIFY", &cmd.asal)
        })
        .await?;
        tx.commit().await?;
        Ok(kode)
    }
}

pub(super) struct NonaktifkanMfaService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl NonaktifkanMfa for NonaktifkanMfaService {
    #[tracing::instrument(name = "nonaktifkan_mfa", skip_all)]
    async fn jalankan(&self, cmd: KonfirmasiSandiCommand) -> Result<(), IdentitasError> {
        let d = &self.0;
        let akun = d.akun_aktif(cmd.pengguna_id).await?;
        if akun.mfa_wajib {
            return Err(IdentitasError::MfaDiwajibkan);
        }
        d.konfirmasi_sandi(&akun, &cmd.sandi).await?;
        let mut tx = d.uow.mulai().await?;
        tx.ubah_mfa(akun.id, false).await?;
        tx.ganti_kode_cadangan(akun.id, &[]).await?;
        tx.audit(Jejak {
            sesudah: Some(json!({ "mfa_aktif": false })),
            ..Jejak::akun(akun.id, "MFA_DISABLE", &cmd.asal)
        })
        .await?;
        Ok(tx.commit().await?)
    }
}

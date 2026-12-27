use std::sync::Arc;

use async_trait::async_trait;
use kernel::SecretString;
use uuid::Uuid;

use super::IdentitasDeps;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{KodeMfa, SesiTerbit, ValidasiMfa, ValidasiMfaCommand};
use crate::application::ports::outbound::{IdentitasTx, Percobaan};
use crate::domain::akun::Akun;
use crate::domain::kode::{bentuk_kode_cadangan, is_kode_totp};

pub(super) struct ValidasiMfaService(pub(super) Arc<IdentitasDeps>);

impl IdentitasDeps {
    /// Counter of wrong codes, apart from the one of wrong passwords: whoever gets here already knows the password.
    pub(super) fn kunci_mfa(&self, pengguna_id: Uuid) -> String {
        self.kripto.hash(&format!("mfa:{pengguna_id}"))
    }

    async fn is_totp_benar(
        &self,
        tx: &mut dyn IdentitasTx,
        akun: &Akun,
        kode: &str,
    ) -> Result<bool, IdentitasError> {
        let Some(totp) = akun.totp.as_ref().filter(|_| is_kode_totp(kode)) else {
            return Ok(false);
        };
        let langkah =
            self.kripto
                .langkah_totp(&totp.rahasia, kode, totp.langkah_terakhir, self.clock.now())?;
        match langkah {
            Some(langkah) => Ok(tx.majukan_totp(akun.id, langkah).await?),
            None => Ok(false),
        }
    }

    async fn is_cadangan_benar(
        &self,
        tx: &mut dyn IdentitasTx,
        akun: &Akun,
        id_lama: Option<&str>,
        kode: &str,
    ) -> Result<bool, IdentitasError> {
        let bentuk = bentuk_kode_cadangan(akun.id, id_lama, kode);
        let hash: Vec<String> = bentuk.iter().map(|b| self.kripto.hash(b)).collect();
        Ok(tx.pakai_kode_cadangan(akun.id, &hash).await?)
    }
}

#[async_trait]
impl ValidasiMfa for ValidasiMfaService {
    #[tracing::instrument(name = "validasi_mfa", skip_all)]
    async fn jalankan(&self, cmd: ValidasiMfaCommand) -> Result<SesiTerbit, IdentitasError> {
        let d = &self.0;
        let (id, metode) = d
            .kripto
            .baca_tantangan(&cmd.tantangan)
            .ok_or(IdentitasError::TantanganBerakhir)?;
        let kunci = d.kunci_mfa(id);
        if let Percobaan::TerkunciSampai(sampai) = d.percobaan.mulai(&kunci).await? {
            return Err(IdentitasError::TerlaluSering { sampai });
        }
        let id_lama = d.queries.id_lama(id).await?;
        let mut tx = d.uow.mulai().await?;
        // Read again: between the two steps the account may have been closed or its second step turned off.
        let akun = tx.akun(id).await?.filter(|a| a.is_aktif && a.mfa_aktif);
        let akun = akun.ok_or(IdentitasError::TantanganBerakhir)?;
        let bersih = |kode: &SecretString| SecretString::new(kode.expose().trim());
        let is_benar = match &cmd.kode {
            KodeMfa::Totp(k) => d.is_totp_benar(tx.as_mut(), &akun, bersih(k).expose()).await?,
            KodeMfa::Cadangan(k) => {
                d.is_cadangan_benar(tx.as_mut(), &akun, id_lama.as_deref(), bersih(k).expose())
                    .await?
            }
            KodeMfa::Apa(k) => {
                let k = bersih(k);
                d.is_totp_benar(tx.as_mut(), &akun, k.expose()).await?
                    || d.is_cadangan_benar(tx.as_mut(), &akun, id_lama.as_deref(), k.expose())
                        .await?
            }
        };
        if !is_benar {
            drop(tx);
            d.catat_gagal(Some(id), &cmd.asal, "KODE_MFA_SALAH").await;
            return Err(IdentitasError::KodeMfaSalah);
        }
        let sesi = d.mulai_sesi(tx, akun, metode, &cmd.asal).await?;
        // The session exists; a counter that stays behind must not take it away.
        if let Err(e) = d.percobaan.berhasil(&kunci).await {
            tracing::warn!(error = %e, "hitungan percobaan kode MFA gagal dihapus");
        }
        Ok(sesi)
    }
}

use std::sync::Arc;

use async_trait::async_trait;
use kernel::SecretString;
use uuid::Uuid;

use super::IdentitasDeps;
use super::aktivasi::periksa_sandi;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{GantiSandi, GantiSandiCommand, SesiPemanggil, SesiTerbit};
use crate::application::ports::outbound::{IdentitasTx, Jejak, Percobaan, TokenBaru};
use crate::domain::akun::{Akun, klaim};
use crate::domain::sesi::{Asal, UMUR_AKSES_DETIK, kedaluwarsa_token};

/// New tokens of the calling session, and the sessions that ended.
pub(super) struct SesiBerganti {
    pub(super) sesi: SesiTerbit,
    pub(super) dicabut: Vec<Uuid>,
}

impl IdentitasDeps {
    /// The password again, before something sensitive changes. Wrong ones are counted per account.
    pub(super) async fn konfirmasi_sandi(
        &self,
        akun: &Akun,
        sandi: &SecretString,
    ) -> Result<(), IdentitasError> {
        let kunci = self.kripto.hash(&format!("konfirmasi:{}", akun.id));
        if let Percobaan::TerkunciSampai(sampai) = self.percobaan.mulai(&kunci).await? {
            return Err(IdentitasError::TerlaluSering { sampai });
        }
        if !self.sandi.is_cocok(sandi, akun.sandi.as_ref()).await? {
            return Err(IdentitasError::KonfirmasiSalah);
        }
        Ok(self.percobaan.berhasil(&kunci).await?)
    }

    pub(super) async fn akun_aktif(&self, id: Uuid) -> Result<Akun, IdentitasError> {
        let akun = self.queries.akun(id).await?.filter(|a| a.is_aktif);
        akun.ok_or(IdentitasError::AkunTidakAda)
    }

    /// After a credential changed: end every other session and give the calling one new tokens. Without a live
    /// calling session a new one starts. The caller audits, commits and then marks the ended ones.
    pub(super) async fn ganti_sesi(
        &self,
        tx: &mut dyn IdentitasTx,
        pemanggil: SesiPemanggil,
        asal: &Asal,
    ) -> Result<SesiBerganti, IdentitasError> {
        let sekarang = self.clock.now();
        let akun = tx.akun(pemanggil.pengguna_id).await?;
        let akun = akun.ok_or(IdentitasError::AkunTidakAda)?;
        let lama = match pemanggil.sesi_id {
            Some(id) => tx.sesi_ini(akun.id, id).await?,
            None => None,
        };
        let dipertahankan = pemanggil.sesi_id.filter(|_| lama.is_some());
        let dicabut = tx.cabut_semua(akun.id, dipertahankan).await?;
        let sesi_id = dipertahankan.unwrap_or_else(Uuid::new_v4);
        tx.pensiunkan_token(sesi_id, sekarang).await?;
        let lama = lama.unwrap_or_default();
        let refresh = self.kripto.token_acak();
        tx.simpan_token(&TokenBaru {
            pengguna_id: akun.id,
            sesi_id,
            hash: &self.kripto.hash(refresh.expose()),
            sesi_mulai: lama.mulai.unwrap_or(sekarang),
            dibuat: sekarang,
            kedaluwarsa: kedaluwarsa_token(asal.klien, None, sekarang),
            impersonasi: None,
            asal,
            perangkat: &asal.perangkat.clone().atau(lama.perangkat),
            kota: lama.kota.or_else(|| self.kota(asal)).as_deref(),
        })
        .await?;
        let izin = tx.izin(&akun).await?;
        let akses = self
            .kripto
            .tanda_tangani(&klaim(&akun, izin.clone(), sesi_id, None, sekarang))?;
        let sesi = SesiTerbit {
            akses,
            refresh,
            berlaku_detik: UMUR_AKSES_DETIK,
            akun,
            izin,
        };
        Ok(SesiBerganti { sesi, dicabut })
    }
}

pub(super) struct GantiSandiService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl GantiSandi for GantiSandiService {
    #[tracing::instrument(name = "ganti_sandi", skip_all)]
    async fn jalankan(&self, cmd: GantiSandiCommand) -> Result<SesiTerbit, IdentitasError> {
        let d = &self.0;
        periksa_sandi(cmd.baru.expose())?;
        let akun = d.akun_aktif(cmd.pemanggil.pengguna_id).await?;
        d.konfirmasi_sandi(&akun, &cmd.lama).await?;
        if cmd.baru == cmd.lama {
            return Err(IdentitasError::SandiSama);
        }
        let hash = d.sandi.hash(&cmd.baru).await?;
        let mut tx = d.uow.mulai().await?;
        tx.ganti_sandi(akun.id, &hash).await?;
        let hasil = d.ganti_sesi(tx.as_mut(), cmd.pemanggil, &cmd.asal).await?;
        tx.audit(Jejak::akun(akun.id, "CHANGE_PASSWORD", &cmd.asal))
            .await?;
        tx.commit().await?;
        d.penanda.tandai(&hasil.dicabut).await;
        Ok(hasil.sesi)
    }
}

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::json;

use super::IdentitasDeps;
use super::penerbit::jejak_perangkat;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{PerbaruiSesi, PerbaruiSesiCommand, SesiDiperbarui, SesiPemanggil};
use crate::application::ports::outbound::{IdentitasTx, Jejak, TokenBaru};
use crate::domain::akun::{klaim, klaim_impersonasi};
use crate::domain::sesi::{
    Asal, KeadaanSesi, KeputusanRefresh, Klien, TokenTersimpan, kedaluwarsa_token, putuskan_refresh,
};

pub(super) struct PerbaruiSesiService(pub(super) Arc<IdentitasDeps>);

impl PerbaruiSesiService {
    /// End a session whose old token came back. The answer is the same error as for a session that ended by itself.
    async fn cabut(
        &self,
        mut tx: Box<dyn IdentitasTx>,
        token: &TokenTersimpan,
        asal: &Asal,
    ) -> Result<IdentitasError, IdentitasError> {
        let perangkat = tx.cabut_sesi(token.pengguna_id, token.sesi_id).await?;
        tx.audit(Jejak {
            entitas: ("refresh_token", token.id.to_string()),
            hasil: "DITOLAK",
            metadata: Some(json!({ "family_id": token.sesi_id,
                "sesi": perangkat.as_ref().map(jejak_perangkat) })),
            ..Jejak::akun(token.pengguna_id, "TOKEN_REUSE", asal)
        })
        .await?;
        tx.commit().await?;
        self.0.penanda.tandai(&[token.sesi_id]).await;
        tracing::warn!(sesi = %token.sesi_id, "refresh token lama dipakai ulang; sesi dicabut");
        Ok(IdentitasError::SesiBerakhir("sesi dicabut, silakan masuk ulang"))
    }
}

#[async_trait]
impl PerbaruiSesi for PerbaruiSesiService {
    #[tracing::instrument(name = "perbarui_sesi", skip_all)]
    async fn jalankan(&self, cmd: PerbaruiSesiCommand) -> Result<SesiDiperbarui, IdentitasError> {
        let (d, asal, sekarang) = (&self.0, &cmd.asal, self.0.clock.now());
        let baru = match asal.klien {
            Klien::Web => d.kripto.token_acak(),
            Klien::Mobile => d.kripto.pengganti(&cmd.refresh),
        };
        let hash_baru = d.kripto.hash(baru.expose());
        let mut tx = d.uow.mulai().await?;
        let token = tx
            .kunci_token(&d.kripto.hash(cmd.refresh.expose()), asal.klien)
            .await?
            .ok_or(IdentitasError::SesiBerakhir("refresh token tidak dikenal"))?;
        let keadaan = if token.diputar.is_some() {
            tx.keadaan_sesi(token.sesi_id, &hash_baru).await?
        } else {
            KeadaanSesi::default()
        };
        let keputusan = putuskan_refresh(asal.klien, &token, keadaan, sekarang);
        match keputusan {
            KeputusanRefresh::Tolak(alasan) => return Err(IdentitasError::SesiBerakhir(alasan)),
            KeputusanRefresh::CabutSesi => return Err(self.cabut(tx, &token, asal).await?),
            _ => {}
        }
        // Before anything is stored: an account that was closed keeps no fresh token.
        let akun = tx.akun(token.pengguna_id).await?.filter(|a| a.is_aktif);
        let akun = akun.ok_or(IdentitasError::SesiBerakhir("pengguna tidak aktif"))?;
        let izin = tx.izin(&akun).await?;
        if keputusan == KeputusanRefresh::Putar {
            tx.tandai_diputar(token.id, sekarang).await?;
            tx.simpan_token(&TokenBaru {
                pengguna_id: token.pengguna_id,
                sesi_id: token.sesi_id,
                hash: &hash_baru,
                sesi_mulai: token.sesi_mulai,
                dibuat: sekarang,
                kedaluwarsa: kedaluwarsa_token(asal.klien, token.impersonasi, sekarang),
                impersonasi: token.impersonasi,
                asal,
                perangkat: &asal.perangkat.clone().atau(token.perangkat.clone()),
                kota: token.kota.as_deref(),
            })
            .await?;
        }
        tx.commit().await?;

        let mut klaim = klaim(&akun, izin, token.sesi_id, None, sekarang);
        if let Some(imp) = token.impersonasi {
            let sesi = SesiPemanggil {
                pengguna_id: token.pengguna_id,
                sesi_id: Some(token.sesi_id),
                impersonasi_id: Some(imp.id),
            };
            let Some(berjalan) = d.impersonasi.berjalan(sesi).await? else {
                d.penanda.tandai(&[token.sesi_id]).await;
                return Err(IdentitasError::SesiBerakhir("sesi impersonasi telah berakhir"));
            };
            klaim = klaim_impersonasi(klaim, &berjalan);
        }
        Ok(SesiDiperbarui {
            akses: d.kripto.tanda_tangani(&klaim)?,
            refresh: (keputusan != KeputusanRefresh::AksesSaja).then_some(baru),
            berlaku_detik: klaim.exp - sekarang.timestamp(),
            wajib_ganti_password: klaim.wajib_ganti_password,
            wajib_setup_mfa: klaim.wajib_setup_mfa,
        })
    }
}

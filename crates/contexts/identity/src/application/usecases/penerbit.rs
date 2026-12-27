//! The last step of every way to sign in, so that none of them can skip the second factor.

use serde_json::json;
use uuid::Uuid;

use super::IdentitasDeps;
use crate::application::IdentitasError;
use crate::application::ports::inbound::{HasilMasuk, SesiTerbit};
use crate::application::ports::outbound::{IdentitasTx, Jejak, TokenBaru};
use crate::domain::aktivitas::PerangkatSesi;
use crate::domain::akun::{Akun, Metode, klaim};
use crate::domain::sesi::{Asal, UMUR_AKSES_DETIK, UMUR_TANTANGAN_DETIK, kedaluwarsa_token};

/// Kept in the audit trail, which outlives the session: the sign-in history and `lokasi baru` read it there.
pub(super) fn jejak_perangkat(p: &PerangkatSesi) -> serde_json::Value {
    json!({ "nama": p.nama, "platform": p.platform, "user_agent": p.user_agent, "kota": p.kota })
}

impl IdentitasDeps {
    /// End of the first step: ask for the second one, or start the session. Commits `tx`.
    pub(super) async fn setelah_langkah_pertama(
        &self,
        tx: Box<dyn IdentitasTx>,
        akun: Akun,
        metode: Metode,
        asal: &Asal,
    ) -> Result<HasilMasuk, IdentitasError> {
        if akun.mfa_aktif {
            let tantangan = self.kripto.tantangan(&akun, metode)?;
            tx.commit().await?;
            return Ok(HasilMasuk::PerluMfa {
                tantangan,
                berlaku_detik: UMUR_TANTANGAN_DETIK,
            });
        }
        let sesi = self.mulai_sesi(tx, akun, metode, asal).await?;
        Ok(HasilMasuk::Sesi(Box::new(sesi)))
    }

    /// Start a session for an account that passed every step. Commits `tx`.
    pub(super) async fn mulai_sesi(
        &self,
        mut tx: Box<dyn IdentitasTx>,
        akun: Akun,
        metode: Metode,
        asal: &Asal,
    ) -> Result<SesiTerbit, IdentitasError> {
        let (sekarang, sesi_id) = (self.clock.now(), Uuid::new_v4());
        let izin = tx.izin(&akun).await?;
        let refresh = self.kripto.token_acak();
        let akses =
            self.kripto
                .tanda_tangani(&klaim(&akun, izin.clone(), sesi_id, Some(metode), sekarang))?;
        let perangkat = PerangkatSesi {
            nama: asal.perangkat.nama.clone(),
            platform: asal.perangkat.platform.clone(),
            versi_app: asal.perangkat.versi_app.clone(),
            user_agent: asal.user_agent.clone(),
            kota: self.kota(asal),
        };
        tx.simpan_token(&TokenBaru {
            pengguna_id: akun.id,
            sesi_id,
            hash: &self.kripto.hash(refresh.expose()),
            sesi_mulai: sekarang,
            dibuat: sekarang,
            kedaluwarsa: kedaluwarsa_token(asal.klien, None, sekarang),
            impersonasi: None,
            asal,
            perangkat: &asal.perangkat,
            kota: perangkat.kota.as_deref(),
        })
        .await?;
        tx.catat_masuk(akun.id, sekarang).await?;
        tx.audit(Jejak {
            metadata: Some(
                json!({ "sid": sesi_id, "klien": asal.klien.kode(), "metode": metode.nama(),
                "sesi": jejak_perangkat(&perangkat) }),
            ),
            ..Jejak::akun(akun.id, "LOGIN", asal)
        })
        .await?;
        tx.commit().await?;
        Ok(SesiTerbit {
            akses,
            refresh,
            berlaku_detik: UMUR_AKSES_DETIK,
            akun,
            izin,
        })
    }

    /// The answer is the same whether or not the attempt could be kept.
    pub(super) async fn catat_gagal(&self, pengguna_id: Option<Uuid>, asal: &Asal, alasan: &'static str) {
        let hasil = self
            .percobaan
            .catat_gagal(pengguna_id, asal.ip.as_deref(), alasan)
            .await;
        if let Err(e) = hasil {
            tracing::warn!(error = %e, "percobaan masuk yang gagal tidak tercatat");
        }
    }

    pub(super) fn kota(&self, asal: &Asal) -> Option<String> {
        self.lokasi.kota(asal.ip.as_deref()?)
    }
}

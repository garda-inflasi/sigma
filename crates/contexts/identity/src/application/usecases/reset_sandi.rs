use std::sync::Arc;

use async_trait::async_trait;
use chrono::Duration;
use kernel::ValidationError;
use serde_json::json;

use super::IdentitasDeps;
use super::aktivasi::periksa_sandi;
use crate::application::ports::inbound::{MintaReset, ResetSandi, ResetSandiCommand};
use crate::application::ports::outbound::Jejak;
use crate::application::{IdentitasError, Tautan};
use crate::domain::akun::email_baku;

const UMUR_TAUTAN_MENIT: i64 = 60;

pub(super) struct MintaResetService(pub(super) Arc<IdentitasDeps>);

impl MintaResetService {
    async fn kirim(&self, email: &str) -> Result<(), IdentitasError> {
        let d = &self.0;
        let akun = d.queries.akun_by_email(&email_baku(email)).await?;
        let Some(akun) = akun.filter(|a| a.is_aktif) else {
            return Ok(());
        };
        let token = d.kripto.token_acak();
        let kedaluwarsa = d.clock.now() + Duration::minutes(UMUR_TAUTAN_MENIT);
        let mut tx = d.uow.mulai().await?;
        tx.simpan_token_reset(akun.id, &d.kripto.hash(token.expose()), kedaluwarsa)
            .await?;
        tx.commit().await?;
        Ok(d.surat.reset_sandi(&akun.email, &akun.nama, &token).await?)
    }
}

#[async_trait]
impl MintaReset for MintaResetService {
    #[tracing::instrument(name = "minta_reset", skip_all)]
    async fn jalankan(&self, email: &str) {
        if let Err(e) = self.kirim(email).await {
            tracing::error!(error = %e, "tautan atur ulang kata sandi gagal dikirim");
        }
    }
}

pub(super) struct ResetSandiService(pub(super) Arc<IdentitasDeps>);

#[async_trait]
impl ResetSandi for ResetSandiService {
    #[tracing::instrument(name = "reset_sandi", skip_all)]
    async fn jalankan(&self, cmd: ResetSandiCommand) -> Result<(), IdentitasError> {
        let d = &self.0;
        let token = cmd.token.expose().trim();
        if token.is_empty() {
            return Err(ValidationError::new("token", "token reset wajib diisi").into());
        }
        periksa_sandi(cmd.sandi.expose())?;
        let sandi = d.sandi.hash(&cmd.sandi).await?;
        let mut tx = d.uow.mulai().await?;
        let id = tx
            .pakai_tautan(Tautan::ResetSandi, &d.kripto.hash(token), d.clock.now())
            .await?
            .ok_or(IdentitasError::TautanTidakBerlaku(Tautan::ResetSandi))?;
        tx.ganti_sandi(id, &sandi).await?;
        // Whoever took the account over may have enrolled a device of their own.
        let passkey = tx.hapus_semua_passkey(id).await?;
        let dicabut = tx.cabut_semua(id, None).await?;
        tx.audit(Jejak {
            metadata: Some(json!({ "revoked_families": dicabut.len(), "passkey_dihapus": passkey })),
            ..Jejak::akun(id, "RESET_PASSWORD", &cmd.asal)
        })
        .await?;
        tx.commit().await?;
        d.penanda.tandai(&dicabut).await;
        Ok(())
    }
}

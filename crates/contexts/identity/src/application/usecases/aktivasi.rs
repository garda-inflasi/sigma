use std::sync::Arc;

use async_trait::async_trait;
use kernel::{RepoError, ValidationError};
use serde_json::json;

use super::IdentitasDeps;
use crate::application::ports::inbound::{Aktivasi, AktivasiCommand, HasilMasuk, SetelahAktivasi};
use crate::application::ports::outbound::Jejak;
use crate::application::{IdentitasError, Tautan};
use crate::domain::akun::Metode;
use crate::policy::validate_password_policy;

pub(super) struct AktivasiService(pub(super) Arc<IdentitasDeps>);

pub(super) fn periksa_sandi(sandi: &str) -> Result<(), IdentitasError> {
    validate_password_policy(sandi).map_err(|e| IdentitasError::SandiLemah(e.to_string()))
}

#[async_trait]
impl Aktivasi for AktivasiService {
    #[tracing::instrument(name = "aktivasi", skip_all)]
    async fn jalankan(
        &self,
        cmd: AktivasiCommand,
        setelah: SetelahAktivasi,
    ) -> Result<Option<HasilMasuk>, IdentitasError> {
        let d = &self.0;
        let kode = cmd.kode_undangan.expose().trim();
        if kode.is_empty() {
            return Err(ValidationError::new("kode_undangan", "token aktivasi wajib diisi").into());
        }
        periksa_sandi(cmd.sandi.expose())?;
        let sandi = d.sandi.hash(&cmd.sandi).await?;
        let mut tx = d.uow.mulai().await?;
        let id = tx
            .pakai_tautan(Tautan::Undangan, &d.kripto.hash(kode), d.clock.now())
            .await?
            .ok_or(IdentitasError::TautanTidakBerlaku(Tautan::Undangan))?;
        tx.ganti_sandi(id, &sandi).await?;
        tx.aktifkan(id).await?;
        let akun = tx.akun(id).await?;
        let akun = akun.ok_or_else(|| RepoError::Internal("undangan tanpa akun".into()))?;
        tx.audit(Jejak {
            sesudah: Some(json!({ "status": "AKTIF" })),
            ..Jejak::akun(id, "AKTIVASI_AKUN", &cmd.asal)
        })
        .await?;
        if setelah == SetelahAktivasi::Berhenti {
            tx.commit().await?;
            return Ok(None);
        }
        d.setelah_langkah_pertama(tx, akun, Metode::Sandi, &cmd.asal)
            .await
            .map(Some)
    }
}

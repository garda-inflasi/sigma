use std::sync::Arc;

use async_trait::async_trait;

use crate::application::LapanganError;
use crate::application::ports::inbound::{Persetujuan, SetujuiKodeEtik, SetujuiKodeEtikCommand};
use crate::application::ports::outbound::KodeEtikUow;

pub(super) struct SetujuiKodeEtikService {
    pub(super) uow: Arc<dyn KodeEtikUow>,
}

#[async_trait]
impl SetujuiKodeEtik for SetujuiKodeEtikService {
    #[tracing::instrument(name = "setujui_kode_etik", skip_all)]
    async fn jalankan(&self, cmd: SetujuiKodeEtikCommand) -> Result<Persetujuan, LapanganError> {
        let mut tx = self.uow.mulai().await?;
        let versi_aktif = tx.versi_aktif().await?;
        if versi_aktif.as_deref() != Some(cmd.versi.as_str()) {
            return Err(LapanganError::KodeEtikVersiLama { versi_aktif });
        }
        let (persetujuan, is_baru) = tx.setujui(cmd.pengguna_id, &cmd.versi).await?;
        if is_baru {
            tx.audit(&cmd.pelaku, cmd.pengguna_id, &persetujuan).await?;
            tx.commit().await?;
        }
        Ok(persetujuan)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{DateTime, Utc};
    use kernel::Principal;
    use uuid::Uuid;

    use super::*;
    use crate::testing::LapanganMemori;

    fn cmd(versi: &str) -> SetujuiKodeEtikCommand {
        SetujuiKodeEtikCommand {
            pengguna_id: Uuid::from_u128(1),
            pelaku: Principal {
                user_id: Uuid::from_u128(1).to_string(),
                role: "OPS_MAHASISWA".into(),
                permissions: vec![],
                session_id: None,
                password_change_required: false,
                mfa_setup_required: false,
                impersonation: None,
                authenticated_at: DateTime::<Utc>::UNIX_EPOCH,
            },
            versi: versi.into(),
        }
    }

    #[tokio::test]
    async fn agreeing_again_changes_nothing_and_an_old_version_names_the_new_one() {
        let m = LapanganMemori::default();
        let uc = SetujuiKodeEtikService {
            uow: Arc::new(m.clone()),
        };
        let lama = |aktif: Option<&str>| {
            Err(LapanganError::KodeEtikVersiLama {
                versi_aktif: aktif.map(Into::into),
            })
        };
        assert_eq!(uc.jalankan(cmd("v1")).await, lama(None));
        m.isi().kode_etik = Some("v1".into());
        let pertama = uc.jalankan(cmd("v1")).await.unwrap();
        assert_eq!(uc.jalankan(cmd("v1")).await.unwrap(), pertama);
        let jejak = {
            let isi = m.isi();
            (isi.audit, isi.persetujuan.len())
        };
        assert_eq!(jejak, (1, 1));
        m.isi().kode_etik = Some("v2".into());
        assert_eq!(uc.jalankan(cmd("v1")).await, lama(Some("v2")));
    }
}

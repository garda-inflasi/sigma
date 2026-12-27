use std::sync::Arc;

use async_trait::async_trait;
use uuid::Uuid;

use crate::application::LapanganError;
use crate::application::ports::inbound::KodeEtikAktif;
use crate::application::ports::outbound::KodeEtikQueries;
use crate::domain::kode_etik::KodeEtik;

pub(super) struct KodeEtikAktifService {
    pub(super) queries: Arc<dyn KodeEtikQueries>,
}

#[async_trait]
impl KodeEtikAktif for KodeEtikAktifService {
    #[tracing::instrument(name = "kode_etik_aktif", skip_all)]
    async fn jalankan(&self, pengguna_id: Uuid) -> Result<KodeEtik, LapanganError> {
        let ada = self.queries.aktif(pengguna_id).await?;
        ada.ok_or(LapanganError::KodeEtikTidakAda)
    }
}

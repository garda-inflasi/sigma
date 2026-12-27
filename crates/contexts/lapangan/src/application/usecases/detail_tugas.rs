use std::sync::Arc;

use async_trait::async_trait;
use kernel::Clock;

use crate::application::LapanganError;
use crate::application::ports::inbound::{DetailTugas, DetailTugasQuery, TugasTerbaca};
use crate::application::ports::outbound::{RincianKomoditas, RujukanTugas, TugasQueries};
use crate::domain::tugas::TugasId;

pub(super) struct DetailTugasService {
    pub(super) queries: Arc<dyn TugasQueries>,
    pub(super) clock: Arc<dyn Clock>,
}

#[async_trait]
impl DetailTugas for DetailTugasService {
    #[tracing::instrument(name = "detail_tugas", skip_all)]
    async fn jalankan(
        &self,
        q: DetailTugasQuery,
    ) -> Result<(TugasTerbaca, Vec<RincianKomoditas>), LapanganError> {
        let rujukan = TugasId::parse(&q.rujukan).map_or(RujukanTugas::Kode(q.rujukan), RujukanTugas::Id);
        let ada = self.queries.detail(&rujukan, &q.cakupan).await?;
        let (tugas, rincian) = ada.ok_or(LapanganError::TugasTidakDitemukan)?;
        let status = tugas.status(self.clock.now());
        Ok((TugasTerbaca { tugas, status }, rincian))
    }
}

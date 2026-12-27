use std::sync::Arc;

use async_trait::async_trait;

use crate::application::LapanganError;
use crate::application::ports::inbound::JangkauanTugas;
use crate::application::ports::outbound::TugasQueries;
use crate::domain::tugas::{Cakupan, TugasId};

pub(super) struct JangkauanTugasService {
    pub(super) queries: Arc<dyn TugasQueries>,
}

#[async_trait]
impl JangkauanTugas for JangkauanTugasService {
    #[tracing::instrument(name = "jangkauan_tugas", skip_all)]
    async fn jalankan(&self, tugas_ids: &[TugasId], cakupan: &Cakupan) -> Result<usize, LapanganError> {
        Ok(self.queries.jumlah(tugas_ids, cakupan).await?)
    }
}

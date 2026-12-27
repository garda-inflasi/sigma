use std::sync::Arc;

use async_trait::async_trait;

use crate::application::HargaError;
use crate::application::ports::inbound::{CekKiriman, CekKirimanQuery};
use crate::application::ports::outbound::{EntriDiterima, HargaQueries};

pub(super) struct CekKirimanService {
    pub(super) queries: Arc<dyn HargaQueries>,
}

#[async_trait]
impl CekKiriman for CekKirimanService {
    #[tracing::instrument(name = "cek_kiriman", skip_all, fields(jumlah = q.kunci.len()))]
    async fn jalankan(&self, q: CekKirimanQuery) -> Result<Vec<EntriDiterima>, HargaError> {
        Ok(self.queries.diterima(q.petugas_id, &q.kunci).await?)
    }
}

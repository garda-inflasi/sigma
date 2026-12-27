use std::sync::Arc;

use async_trait::async_trait;
use kernel::CakupanPeran;

use crate::application::HargaError;
use crate::application::ports::inbound::{
    AsalHarga, DetailEntri, DetailHarga, EntriQuery, LangkahHarga, RiwayatHarga, VersiHarga,
};
use crate::application::ports::outbound::{AsalEntri, HargaQueries, VersiEntri};
use crate::domain::bentrok::cari_bentrok;
use crate::domain::status::StatusEntri;

/// Everything there is to read about one entry, behind one rule about who may read it.
pub(super) struct RincianHargaService {
    pub(super) queries: Arc<dyn HargaQueries>,
}

impl RincianHargaService {
    async fn izinkan(&self, q: &EntriQuery) -> Result<(), HargaError> {
        let cakupan = if q.lihat_semua {
            self.queries.cakupan(q.pemanggil_id).await?
        } else {
            CakupanPeran::OwnOnly(q.pemanggil_id.to_string())
        };
        if self.queries.is_terlihat(q.id, q.pemanggil_id, &cakupan).await? {
            Ok(())
        } else {
            Err(HargaError::EntriTidakDitemukan)
        }
    }
}

#[async_trait]
impl DetailHarga for RincianHargaService {
    #[tracing::instrument(name = "detail_harga", skip_all, fields(entri_id = %q.id))]
    async fn jalankan(&self, q: EntriQuery) -> Result<DetailEntri, HargaError> {
        self.izinkan(&q).await?;
        let rincian = self.queries.rincian(q.id).await?;
        let rincian = rincian.ok_or(HargaError::EntriTidakDitemukan)?;
        let pembanding = match rincian.entri.status {
            StatusEntri::Konflik => {
                let kandidat = self.queries.pembanding(&rincian).await?;
                cari_bentrok(rincian.entri.harga, rincian.entri.dicatat_pada, kandidat)
            }
            StatusEntri::Draf
            | StatusEntri::Diajukan
            | StatusEntri::Divalidasi
            | StatusEntri::Dipublikasi
            | StatusEntri::Ditolak => None,
        };
        Ok(DetailEntri { rincian, pembanding })
    }
}

#[async_trait]
impl RiwayatHarga for RincianHargaService {
    #[tracing::instrument(name = "riwayat_harga", skip_all, fields(entri_id = %q.id))]
    async fn jalankan(&self, q: EntriQuery) -> Result<Vec<LangkahHarga>, HargaError> {
        self.izinkan(&q).await?;
        let langkah = self.queries.riwayat(q.id).await?;
        Ok(langkah
            .into_iter()
            .map(|l| LangkahHarga {
                status: l.status,
                waktu: l.waktu,
                oleh: l.pelaku.label(l.status, q.lihat_semua),
                alasan: l.alasan,
            })
            .collect())
    }
}

#[async_trait]
impl VersiHarga for RincianHargaService {
    #[tracing::instrument(name = "versi_harga", skip_all, fields(entri_id = %q.id))]
    async fn jalankan(&self, q: EntriQuery) -> Result<Vec<VersiEntri>, HargaError> {
        self.izinkan(&q).await?;
        Ok(self.queries.versi(q.id).await?)
    }
}

#[async_trait]
impl AsalHarga for RincianHargaService {
    #[tracing::instrument(name = "asal_harga", skip_all, fields(entri_id = %q.id))]
    async fn jalankan(&self, q: EntriQuery) -> Result<AsalEntri, HargaError> {
        self.izinkan(&q).await?;
        let asal = self.queries.asal(q.id).await?;
        asal.ok_or(HargaError::EntriTidakDitemukan)
    }
}

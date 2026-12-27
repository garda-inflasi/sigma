use std::sync::Arc;

use async_trait::async_trait;
use chrono::TimeDelta;
use kernel::Clock;

use crate::application::LapanganError;
use crate::application::ports::inbound::AcuanLapangan;
use crate::application::ports::outbound::{AcuanQueries, CacheAcuan};
use crate::domain::acuan::{Acuan, HARI_MEDIAN, MIN_SAMPEL};

pub(super) struct AcuanLapanganService {
    pub(super) queries: Arc<dyn AcuanQueries>,
    pub(super) cache: Option<Arc<dyn CacheAcuan>>,
    pub(super) clock: Arc<dyn Clock>,
}

#[async_trait]
impl AcuanLapangan for AcuanLapanganService {
    #[tracing::instrument(name = "acuan_lapangan", skip_all)]
    async fn jalankan(&self) -> Result<Acuan, LapanganError> {
        if let Some(cache) = &self.cache
            && let Some(acuan) = cache.ambil().await
        {
            return Ok(acuan);
        }
        let sekarang = self.clock.now();
        let bahan = self
            .queries
            .bahan(sekarang - TimeDelta::days(HARI_MEDIAN), MIN_SAMPEL)
            .await?;
        let acuan = Acuan::susun(bahan, sekarang);
        if let Some(cache) = &self.cache {
            cache.simpan(&acuan).await;
        }
        Ok(acuan)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use chrono::DateTime;
    use kernel::FixedClock;

    use super::*;
    use crate::testing::LapanganMemori;

    #[derive(Default)]
    struct Cache(Mutex<Option<Acuan>>);

    #[async_trait]
    impl CacheAcuan for Cache {
        async fn ambil(&self) -> Option<Acuan> {
            self.0.lock().unwrap().clone()
        }

        async fn simpan(&self, acuan: &Acuan) {
            *self.0.lock().unwrap() = Some(acuan.clone());
        }
    }

    #[tokio::test]
    async fn a_cached_copy_keeps_its_own_time() {
        let cache = Arc::new(Cache::default());
        let pada = |detik| AcuanLapanganService {
            queries: Arc::new(LapanganMemori::default()),
            cache: Some(cache.clone()),
            clock: Arc::new(FixedClock(DateTime::from_timestamp(detik, 0).unwrap())),
        };
        let pertama = pada(1).jalankan().await.unwrap();
        assert_eq!(pertama.dibuat_pada.timestamp(), 1);
        assert_eq!(pada(2).jalankan().await.unwrap(), pertama);
        *cache.0.lock().unwrap() = None;
        assert_eq!(pada(3).jalankan().await.unwrap().dibuat_pada.timestamp(), 3);
    }
}

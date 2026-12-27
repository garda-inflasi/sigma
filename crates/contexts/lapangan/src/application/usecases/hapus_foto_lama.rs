//! Photos older than the owner of the data wants to keep them. The price and its history stay.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use kernel::RepoError;

use crate::application::ports::outbound::{FotoLama, PenyimpananFoto};
use crate::domain::foto::kunci_thumb;

const SEKALIGUS: i64 = 100;
/// Photos of one run; the rest waits for the next one.
const MAKS_PUTARAN: usize = 5_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HasilHapusFoto {
    pub dihapus: usize,
    /// Still in the storage; tried again in the next run.
    pub gagal: usize,
}

/// The file goes first: a record without a file is found again, a file without a record never is.
pub async fn hapus_foto_lama(
    catatan: &dyn FotoLama,
    penyimpanan: &Arc<dyn PenyimpananFoto>,
    sebelum: DateTime<Utc>,
) -> Result<HasilHapusFoto, RepoError> {
    let (mut hasil, mut setelah) = (HasilHapusFoto::default(), 0);
    while hasil.dihapus + hasil.gagal < MAKS_PUTARAN {
        let foto = catatan.sebelum(sebelum, setelah, SEKALIGUS).await?;
        let Some((terakhir, _)) = foto.last() else { break };
        setelah = *terakhir;
        let mut hilang = Vec::with_capacity(foto.len());
        for (id, kunci) in &foto {
            let kecil = penyimpanan.hapus(&kunci_thumb(kunci)).await;
            if kecil.is_ok() && penyimpanan.hapus(kunci).await.is_ok() {
                hilang.push(*id);
            }
        }
        if !hilang.is_empty() {
            catatan.lupakan(&hilang, sebelum).await?;
        }
        hasil.dihapus += hilang.len();
        hasil.gagal += foto.len() - hilang.len();
    }
    Ok(hasil)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use async_trait::async_trait;

    use super::*;

    /// Photos 1 to 250; the storage refuses number 7.
    #[derive(Default)]
    struct Palsu {
        dihapus: Mutex<Vec<String>>,
        lupa: Mutex<Vec<i64>>,
    }

    #[async_trait]
    impl FotoLama for Palsu {
        async fn sebelum(
            &self,
            _: DateTime<Utc>,
            setelah: i64,
            batas: i64,
        ) -> Result<Vec<(i64, String)>, RepoError> {
            let ids = (setelah + 1..=250).take(usize::try_from(batas).unwrap());
            Ok(ids.map(|id| (id, format!("{id}.jpg"))).collect())
        }

        async fn lupakan(&self, ids: &[i64], _: DateTime<Utc>) -> Result<(), RepoError> {
            self.lupa.lock().unwrap().extend(ids);
            Ok(())
        }
    }

    #[async_trait]
    impl PenyimpananFoto for Palsu {
        async fn simpan(&self, _: &str, _: Arc<[u8]>) -> Result<(), RepoError> {
            Ok(())
        }

        async fn ambil(&self, _: &str) -> Result<Option<Vec<u8>>, RepoError> {
            Ok(None)
        }

        async fn hapus(&self, kunci: &str) -> Result<(), RepoError> {
            if kunci == "7.jpg" {
                return Err(RepoError::Unavailable("uji".into()));
            }
            self.dihapus.lock().unwrap().push(kunci.into());
            Ok(())
        }

        fn nama(&self) -> &'static str {
            "palsu"
        }
    }

    #[tokio::test]
    async fn a_photo_that_cannot_be_removed_keeps_its_record_and_stops_nothing() {
        let palsu = Arc::new(Palsu::default());
        let penyimpanan: Arc<dyn PenyimpananFoto> = palsu.clone();
        let hasil = hapus_foto_lama(palsu.as_ref(), &penyimpanan, Utc::now())
            .await
            .unwrap();
        assert_eq!(
            hasil,
            HasilHapusFoto {
                dihapus: 249,
                gagal: 1
            }
        );
        let lupa = palsu.lupa.lock().unwrap();
        assert!(lupa.len() == 249 && !lupa.contains(&7));
        let dihapus = palsu.dihapus.lock().unwrap();
        assert!(dihapus.contains(&"8.jpg".into()) && dihapus.contains(&"8.thumb.jpg".into()));
    }
}

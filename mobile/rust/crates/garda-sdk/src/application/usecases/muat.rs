//! Data baca: dari server bila bisa, dari cache bila luring, selalu dengan waktu datanya.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;

use super::klien::Klien;
use crate::application::ports::{Cache, Jam, Permintaan, Simpanan};
use crate::domain::galat::{Aksi, Galat, Jenis};

#[derive(Clone, PartialEq, Eq)]
pub struct DenganWaktu<T> {
    pub isi: T,
    /// Waktu server saat isi ini terakhir dipastikan benar.
    pub waktu_server: DateTime<Utc>,
    pub is_dari_cache: bool,
}

impl<T> std::fmt::Debug for DenganWaktu<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "DenganWaktu({}, cache {})",
            self.waktu_server, self.is_dari_cache
        )
    }
}

#[derive(Debug, Clone)]
pub struct Muat {
    pub klien: Arc<Klien>,
    pub jam: Arc<dyn Jam>,
}

impl std::fmt::Debug for dyn Jam {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Jam")
    }
}

impl Muat {
    /// `sumber` membedakan isi di cache, termasuk kuerinya bila isinya bergantung padanya.
    pub async fn jalankan<T: DeserializeOwned>(
        &self,
        simpanan: &dyn Simpanan,
        sumber: &str,
        p: Permintaan,
    ) -> Result<DenganWaktu<T>, Galat> {
        // Cache dari versi aplikasi lama yang tidak terbaca lagi dianggap tidak ada.
        let cache = simpanan.baca_cache(sumber)?;
        let cache = cache.and_then(|c| serde_json::from_slice::<T>(&c.isi).ok().map(|isi| (isi, c)));
        let p = Permintaan {
            etag: cache.as_ref().and_then(|(_, c)| c.etag.clone()),
            ..p
        };
        let jawab = match (self.klien.minta(&p).await, cache) {
            (Ok(j), Some((isi, c))) if j.status == 304 => {
                let waktu_server = j.waktu_server.unwrap_or_else(|| self.jam.sekarang());
                simpanan.tulis_cache(sumber, &Cache { waktu_server, ..c })?;
                return Ok(DenganWaktu {
                    isi,
                    waktu_server,
                    is_dari_cache: false,
                });
            }
            (Err(g), Some((isi, c))) if g.aksi == Aksi::Ulangi => {
                return Ok(DenganWaktu {
                    isi,
                    waktu_server: c.waktu_server,
                    is_dari_cache: true,
                });
            }
            (hasil, _) => hasil?,
        };
        if jawab.status == 304 {
            return Err(Galat::lokal(Jenis::BalasanRusak { status: 304 }));
        }
        let isi = jawab.baca()?;
        let waktu_server = jawab.waktu_server.unwrap_or_else(|| self.jam.sekarang());
        let baru = Cache {
            isi: jawab.data.to_string().into_bytes(),
            etag: jawab.etag,
            waktu_server,
        };
        simpanan.tulis_cache(sumber, &baru)?;
        Ok(DenganWaktu {
            isi,
            waktu_server,
            is_dari_cache: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::ports::{Balasan, Metode};
    use crate::application::usecases::tiruan::{Lingkungan, SimpananTiruan, balasan, galat, waktu};

    async fn muat(l: &Lingkungan, s: &SimpananTiruan) -> Result<DenganWaktu<Vec<u32>>, Galat> {
        let m = Muat {
            klien: l.klien.clone(),
            jam: l.jam.clone(),
        };
        m.jalankan(
            s,
            "tugas",
            Permintaan::baru(Metode::Get, "/v1/lapangan/tugas/saya"),
        )
        .await
    }

    fn isi(menit: u32) -> Balasan {
        let b = balasan(200, &json!({"data": [1, 2]}));
        Balasan {
            etag: Some("\"e1\"".into()),
            waktu_server: Some(waktu(menit)),
            ..b
        }
    }

    #[tokio::test]
    async fn offline_shows_the_cache_with_the_time_of_its_data() {
        let s = SimpananTiruan::default();
        let l = Lingkungan::baru([
            Ok(isi(1)),
            Err(Jenis::Jaringan),
            Err(Jenis::Jaringan),
            Err(Jenis::Jaringan),
        ]);
        assert!(!muat(&l, &s).await.unwrap().is_dari_cache);
        let d = muat(&l, &s).await.unwrap();
        assert_eq!(
            (d.isi, d.waktu_server, d.is_dari_cache),
            (vec![1, 2], waktu(1), true)
        );
    }

    #[tokio::test]
    async fn an_unchanged_answer_only_moves_the_time() {
        let s = SimpananTiruan::default();
        let tetap = Balasan {
            isi: vec![],
            waktu_server: Some(waktu(9)),
            ..balasan(304, &json!(null))
        };
        let l = Lingkungan::baru([Ok(isi(1)), Ok(tetap)]);
        muat(&l, &s).await.unwrap();
        let d = muat(&l, &s).await.unwrap();
        assert_eq!(
            (d.isi, d.waktu_server, d.is_dari_cache),
            (vec![1, 2], waktu(9), false)
        );
        assert_eq!(l.transport.terakhir().etag.as_deref(), Some("\"e1\""));
        assert_eq!(s.baca_cache("tugas").unwrap().unwrap().waktu_server, waktu(9));
    }

    #[tokio::test]
    async fn a_refusal_is_not_hidden_by_the_cache() {
        let s = SimpananTiruan::default();
        let l = Lingkungan::baru([Ok(isi(1)), Ok(galat(403, "TIDAK_BERIZIN"))]);
        muat(&l, &s).await.unwrap();
        assert_eq!(muat(&l, &s).await.unwrap_err().aksi, Aksi::Tampilkan);
    }

    #[tokio::test]
    async fn an_unreadable_cache_is_fetched_again_without_its_etag() {
        let s = SimpananTiruan::default();
        let lama = Cache {
            isi: b"{}".to_vec(),
            etag: Some("\"lama\"".into()),
            waktu_server: waktu(0),
        };
        s.tulis_cache("tugas", &lama).unwrap();
        let l = Lingkungan::baru([Ok(isi(2))]);
        assert_eq!(muat(&l, &s).await.unwrap().isi, [1, 2]);
        assert_eq!(l.transport.terakhir().etag, None);
    }
}

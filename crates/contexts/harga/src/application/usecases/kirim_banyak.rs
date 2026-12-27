use std::sync::Arc;

use async_trait::async_trait;
use kernel::{Clock, RepoError};

use crate::application::HargaError;
use crate::application::ports::inbound::{HasilKirim, KirimBanyakCommand, KirimBanyakHarga, KirimHarga};

/// Knows nothing about prices: every rule is in [`KirimHarga`], which also gives each item its own transaction.
pub(super) struct KirimBanyakHargaService {
    pub(super) kirim: Arc<dyn KirimHarga>,
    pub(super) clock: Arc<dyn Clock>,
}

#[async_trait]
impl KirimBanyakHarga for KirimBanyakHargaService {
    #[tracing::instrument(name = "kirim_banyak_harga", skip_all, fields(jumlah = cmd.kiriman.len()))]
    async fn jalankan(&self, cmd: KirimBanyakCommand) -> Vec<Result<HasilKirim, HargaError>> {
        let mut hasil: Vec<_> = cmd.kiriman.iter().map(|_| None).collect();
        let mut urut: Vec<_> = cmd.kiriman.into_iter().enumerate().collect();
        urut.sort_by_key(|(_, k)| k.kiriman.dicatat_pada);
        let mut berhenti = None;
        // One after the other, so that a whole queue never takes more than one database connection.
        for (i, kiriman) in urut {
            if berhenti.is_none() && self.clock.now() >= cmd.tenggat {
                berhenti = Some(RepoError::Unavailable("waktu kiriman habis".into()));
            }
            let jawaban = match &berhenti {
                Some(e) => Err(HargaError::Repo(e.clone())),
                None => self.kirim.jalankan(kiriman).await,
            };
            // The database is gone for the items after this one too. Any other failure is of this item alone.
            if let Err(HargaError::Repo(e @ RepoError::Unavailable(_))) = &jawaban {
                berhenti.get_or_insert_with(|| e.clone());
            }
            if let Some(tempat) = hasil.get_mut(i) {
                *tempat = Some(jawaban);
            }
        }
        hasil
            .into_iter()
            .map(|h| h.unwrap_or_else(|| Err(RepoError::Internal("item tidak diproses".into()).into())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    use chrono::{DateTime, Utc};
    use kernel::Principal;
    use uuid::Uuid;

    use super::*;
    use crate::application::ports::inbound::{Kebijakan, KirimHargaCommand};
    use crate::domain::kiriman::KirimanMentah;

    fn detik(d: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_798_000_000 + d, 0).unwrap()
    }

    /// Every look at the clock is one second later.
    struct Jam(AtomicI64);

    impl Clock for Jam {
        fn now(&self) -> DateTime<Utc> {
            detik(self.0.fetch_add(1, Ordering::Relaxed))
        }
    }

    /// Fails by price, and remembers the keys it was asked for.
    #[derive(Default)]
    struct Palsu(Mutex<Vec<String>>);

    #[async_trait]
    impl KirimHarga for Palsu {
        async fn jalankan(&self, cmd: KirimHargaCommand) -> Result<HasilKirim, HargaError> {
            self.0.lock().unwrap().push(cmd.kunci.unwrap_or_default());
            Err(match cmd.kiriman.harga {
                1 => HargaError::KodeEtikBelum,
                2 => RepoError::Internal("rusak".into()).into(),
                _ => RepoError::Unavailable("putus".into()).into(),
            })
        }
    }

    async fn kirim(harga: &[(i64, i64)], tenggat: i64) -> (Vec<String>, Vec<HargaError>) {
        let palsu = Arc::new(Palsu::default());
        let uc = KirimBanyakHargaService {
            kirim: palsu.clone(),
            clock: Arc::new(Jam(AtomicI64::new(0))),
        };
        let pelaku = Principal {
            user_id: String::new(),
            role: String::new(),
            permissions: Vec::new(),
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: detik(0),
        };
        let kiriman = harga
            .iter()
            .enumerate()
            .map(|(i, (pada, harga))| KirimHargaCommand {
                petugas_id: Uuid::nil(),
                pelaku: pelaku.clone(),
                kunci: Some(i.to_string()),
                tugas_id: None,
                kiriman: KirimanMentah {
                    harga: *harga,
                    dicatat_pada: Some(detik(*pada)),
                    ..KirimanMentah::default()
                },
                perangkat_id: None,
                versi_app: None,
                kebijakan: Kebijakan::Lapangan,
            });
        let cmd = KirimBanyakCommand {
            kiriman: kiriman.collect(),
            tenggat: detik(tenggat),
        };
        let hasil = uc.jalankan(cmd).await;
        let urutan = palsu.0.lock().unwrap().clone();
        (urutan, hasil.into_iter().map(Result::unwrap_err).collect())
    }

    fn is_putus(e: &HargaError) -> bool {
        matches!(e, HargaError::Repo(RepoError::Unavailable(_)))
    }

    #[tokio::test]
    async fn the_oldest_goes_first_and_answers_keep_their_place() {
        let (urutan, hasil) = kirim(&[(30, 1), (10, 2), (20, 1), (10, 1)], 100).await;
        assert_eq!(urutan, ["1", "3", "2", "0"]);
        assert!(
            matches!(hasil[1], HargaError::Repo(RepoError::Internal(_))),
            "only this one"
        );
        for i in [0, 2, 3] {
            assert_eq!(hasil[i], HargaError::KodeEtikBelum);
        }
    }

    #[tokio::test]
    async fn nothing_is_tried_after_the_database_is_gone() {
        let (urutan, hasil) = kirim(&[(1, 1), (2, 3), (3, 1), (0, 1)], 100).await;
        assert_eq!(urutan, ["3", "0", "1"]);
        assert_eq!(
            hasil.iter().map(is_putus).collect::<Vec<_>>(),
            [false, true, true, false]
        );
    }

    #[tokio::test]
    async fn no_item_is_started_after_the_deadline() {
        let (urutan, hasil) = kirim(&[(1, 1), (2, 1), (3, 1)], 2).await;
        assert_eq!(urutan, ["0", "1"]);
        assert_eq!(
            hasil.iter().map(is_putus).collect::<Vec<_>>(),
            [false, false, true]
        );
    }
}

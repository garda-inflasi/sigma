use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, TimeDelta, Utc};
use kernel::{Clock, RepoError};

use crate::application::ports::inbound::{HasilPutaran, KirimPush};
use crate::application::ports::outbound::{
    AntreanPush, GalatPush, HasilPesan, Kiriman, Klaim, PengirimPush, PesanAntre,
};
use crate::domain::push::{JamTenang, MAKS_PERCOBAAN, jeda_ulang};

const BATAS: i64 = 50;
/// Longer than a whole round can take, so a second worker never sends the same notification.
const SEWA: TimeDelta = TimeDelta::minutes(10);
/// How long before its deadline an open task is announced.
const PENGINGAT: TimeDelta = TimeDelta::hours(1);

pub(super) struct KirimPushService {
    pub(super) antrean: Arc<dyn AntreanPush>,
    pub(super) pengirim: Arc<dyn PengirimPush>,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) jam_tenang: Option<JamTenang>,
}

fn nilai(galat: GalatPush, percobaan: i32, kini: DateTime<Utc>) -> HasilPesan {
    match galat {
        GalatPush::TokenMati => HasilPesan::TokenMati,
        GalatPush::Tetap(sebab) => HasilPesan::Gagal(sebab),
        GalatPush::Sementara { sebab, .. } if percobaan >= MAKS_PERCOBAAN => HasilPesan::Gagal(sebab),
        GalatPush::Sementara { sebab, tunggu } => {
            let diminta = tunggu
                .and_then(|t| TimeDelta::from_std(t).ok())
                .unwrap_or_default();
            HasilPesan::Ulang {
                pada: kini + jeda_ulang(percobaan).max(diminta.min(TimeDelta::hours(1))),
                sebab,
            }
        }
    }
}

impl KirimPushService {
    async fn kirim(&self, p: &PesanAntre) -> HasilPesan {
        if !self.pengirim.is_aktif() {
            return HasilPesan::Dicatat("kunci FCM belum dikonfigurasi; hanya dicatat".into());
        }
        let Some(id) = p.rujukan.first() else {
            return HasilPesan::Gagal("notifikasi tanpa rujukan".into());
        };
        let kiriman = Kiriman {
            token: &p.token,
            jenis: p.jenis,
            id,
            kunci: p.kunci,
            isi: p.jenis.isi(p.rujukan.len()),
        };
        match self.pengirim.kirim(&kiriman).await {
            Ok(()) => HasilPesan::Terkirim,
            Err(galat) => nilai(galat, p.percobaan, self.clock.now()),
        }
    }
}

#[async_trait]
impl KirimPush for KirimPushService {
    async fn jalankan(&self) -> Result<HasilPutaran, RepoError> {
        let kini = self.clock.now();
        // Reminders that cannot be queued now are queued in the next round; what waits is sent anyway.
        if let Err(e) = self.antrean.ingatkan(kini, kini + PENGINGAT).await {
            tracing::warn!(error = %e, "pengingat push gagal diantrekan");
        }
        let klaim = Klaim {
            kini,
            hanya_mendesak: self.jam_tenang.is_some_and(|j| j.berlaku(kini)),
            batas: BATAS,
            sewa_sampai: kini + SEWA,
        };
        let mut putaran = HasilPutaran::default();
        for pesan in self.antrean.klaim(&klaim).await? {
            let hasil = self.kirim(&pesan).await;
            match &hasil {
                HasilPesan::Terkirim => putaran.terkirim += 1,
                HasilPesan::Dicatat(_) => putaran.dicatat += 1,
                HasilPesan::Ulang { .. } => putaran.diulang += 1,
                HasilPesan::Gagal(_) => putaran.gagal += 1,
                HasilPesan::TokenMati => putaran.token_mati += 1,
            }
            if let HasilPesan::Ulang { sebab, .. } | HasilPesan::Gagal(sebab) = &hasil {
                tracing::warn!(notifikasi = pesan.id, jenis = pesan.jenis.nama(), percobaan = pesan.percobaan, %sebab, "push gagal dikirim");
            }
            // Not recorded: it is sent again when the claim ends, with the same key.
            if let Err(e) = self.antrean.tandai(&pesan, &hasil).await {
                tracing::warn!(notifikasi = pesan.id, error = %e, "hasil push gagal dicatat");
            }
        }
        Ok(putaran)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Duration;

    use kernel::FixedClock;
    use uuid::Uuid;

    use super::*;
    use crate::domain::perangkat::TokenPush;
    use crate::domain::push::JenisPush;

    #[derive(Default)]
    struct Palsu {
        antre: Vec<PesanAntre>,
        klaim: Mutex<Vec<Klaim>>,
        hasil: Mutex<Vec<(i64, HasilPesan)>>,
        kirim: Mutex<Vec<(String, String)>>,
        mati: bool,
    }

    #[async_trait]
    impl AntreanPush for Palsu {
        async fn ingatkan(&self, _: DateTime<Utc>, _: DateTime<Utc>) -> Result<(), RepoError> {
            Err(RepoError::Unavailable("uji".into()))
        }

        async fn klaim(&self, k: &Klaim) -> Result<Vec<PesanAntre>, RepoError> {
            self.klaim.lock().unwrap().push(*k);
            Ok(self.antre.clone())
        }

        async fn tandai(&self, p: &PesanAntre, hasil: &HasilPesan) -> Result<(), RepoError> {
            self.hasil.lock().unwrap().push((p.id, hasil.clone()));
            Err(RepoError::Unavailable("uji".into()))
        }
    }

    #[async_trait]
    impl PengirimPush for Palsu {
        fn is_aktif(&self) -> bool {
            !self.mati
        }

        async fn kirim(&self, k: &Kiriman<'_>) -> Result<(), GalatPush> {
            self.kirim.lock().unwrap().push((k.id.into(), k.isi.teks.clone()));
            let sementara = |tunggu| GalatPush::Sementara {
                sebab: "sibuk".into(),
                tunggu,
            };
            match k.token.buka() {
                "mati" => Err(GalatPush::TokenMati),
                "sibuk" => Err(sementara(None)),
                "tunggu" => Err(sementara(Some(Duration::from_secs(300)))),
                "tetap" => Err(GalatPush::Tetap("isi".into())),
                _ => Ok(()),
            }
        }
    }

    fn pesan(id: i64, token: &str, percobaan: i32) -> PesanAntre {
        PesanAntre {
            id,
            percobaan,
            kunci: Uuid::from_u128(1),
            jenis: JenisPush::HargaDitolak,
            rujukan: vec!["41".into(), "42".into()],
            perangkat_id: Uuid::from_u128(2),
            token: TokenPush::parse(token).unwrap(),
        }
    }

    async fn putar(palsu: Palsu, kini: DateTime<Utc>) -> (HasilPutaran, Arc<Palsu>) {
        let palsu = Arc::new(palsu);
        let malam = JamTenang::parse("21:00-06:00");
        let uc = super::super::pengirim(palsu.clone(), palsu.clone(), Arc::new(FixedClock(kini)), malam);
        (uc.jalankan().await.unwrap(), palsu)
    }

    #[tokio::test]
    async fn every_failure_has_its_own_outcome_and_none_stops_the_round() {
        let kini: DateTime<Utc> = "2026-12-26T15:00:00Z".parse().unwrap();
        let antre = vec![
            pesan(1, "baik", 1),
            pesan(2, "mati", 1),
            pesan(3, "sibuk", 2),
            pesan(4, "tunggu", 1),
            pesan(5, "sibuk", MAKS_PERCOBAAN),
            pesan(6, "tetap", 1),
        ];
        let (putaran, palsu) = putar(
            Palsu {
                antre,
                ..Palsu::default()
            },
            kini,
        )
        .await;
        let ulang = |menit| HasilPesan::Ulang {
            pada: kini + TimeDelta::minutes(menit),
            sebab: "sibuk".into(),
        };
        let hasil: Vec<_> = palsu.hasil.lock().unwrap().iter().map(|h| h.1.clone()).collect();
        let harap = [
            HasilPesan::Terkirim,
            HasilPesan::TokenMati,
            ulang(2),
            ulang(5),
            HasilPesan::Gagal("sibuk".into()),
            HasilPesan::Gagal("isi".into()),
        ];
        assert_eq!(hasil, harap);
        let harap = HasilPutaran {
            terkirim: 1,
            dicatat: 0,
            diulang: 2,
            gagal: 2,
            token_mati: 1,
        };
        assert_eq!(putaran, harap);
        let (id, teks) = palsu.kirim.lock().unwrap()[0].clone();
        assert_eq!(id, "41");
        assert!(teks.starts_with("2 entri"));
        assert!(palsu.klaim.lock().unwrap()[0].hanya_mendesak, "22.00 WIB");
    }

    #[tokio::test]
    async fn without_a_key_nothing_is_sent_or_repeated() {
        let palsu = Palsu {
            antre: vec![pesan(1, "baik", 1)],
            mati: true,
            ..Palsu::default()
        };
        let (putaran, palsu) = putar(palsu, "2026-12-26T03:00:00Z".parse().unwrap()).await;
        assert_eq!((putaran.dicatat, putaran.terkirim), (1, 0));
        assert!(palsu.kirim.lock().unwrap().is_empty());
        assert!(!palsu.klaim.lock().unwrap()[0].hanya_mendesak);
    }

    #[tokio::test]
    async fn without_quiet_hours_everything_is_sent_at_night() {
        let palsu = Arc::new(Palsu::default());
        let malam: DateTime<Utc> = "2026-12-26T15:00:00Z".parse().unwrap();
        let uc = super::super::pengirim(palsu.clone(), palsu.clone(), Arc::new(FixedClock(malam)), None);
        uc.jalankan().await.unwrap();
        assert!(!palsu.klaim.lock().unwrap()[0].hanya_mendesak);
    }
}

//! Kinds of notifications, their text and when they may arrive.

use chrono::{DateTime, NaiveTime, TimeDelta, Utc};

/// Attempts before a notification is given up.
pub const MAKS_PERCOBAAN: i32 = 5;

/// Also the `event_type` in the outbox and `data.type` in the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JenisPush {
    TugasBaru,
    TugasTenggat,
    HargaDitolak,
    HargaKonflik,
    KodeEtikBaru,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsiPush {
    pub judul: &'static str,
    pub teks: String,
}

impl JenisPush {
    pub const SEMUA: [Self; 5] = [
        Self::TugasBaru,
        Self::TugasTenggat,
        Self::HargaDitolak,
        Self::HargaKonflik,
        Self::KodeEtikBaru,
    ];

    pub fn nama(self) -> &'static str {
        match self {
            Self::TugasBaru => "TUGAS_BARU",
            Self::TugasTenggat => "TUGAS_TENGGAT",
            Self::HargaDitolak => "HARGA_DITOLAK",
            Self::HargaKonflik => "HARGA_KONFLIK",
            Self::KodeEtikBaru => "KODE_ETIK_BARU",
        }
    }

    pub fn parse(teks: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|j| j.nama() == teks)
    }

    /// Useless when it waits until the morning.
    pub fn is_mendesak(self) -> bool {
        self == Self::TugasTenggat
    }

    /// Shown on a locked screen: no price, name or market.
    pub fn isi(self, jumlah: usize) -> IsiPush {
        let (judul, teks) = match self {
            Self::TugasBaru => ("Tugas baru", "Ada tugas baru untuk Anda."),
            Self::TugasTenggat => (
                "Tenggat tugas sudah dekat",
                "Ada tugas yang belum selesai. Buka untuk melihat sisanya.",
            ),
            Self::HargaDitolak if jumlah > 1 => {
                let teks = format!("{jumlah} entri ditolak validator. Buka untuk melihat alasannya.");
                let judul = "Ada harga yang perlu diperbaiki";
                return IsiPush { judul, teks };
            }
            Self::HargaDitolak => (
                "Ada harga yang perlu diperbaiki",
                "Satu entri ditolak validator. Buka untuk melihat alasannya.",
            ),
            Self::HargaKonflik => (
                "Ada harga yang perlu diperiksa",
                "Satu entri berbeda dari catatan petugas lain. Buka untuk menyelesaikannya.",
            ),
            Self::KodeEtikBaru => (
                "Kode etik diperbarui",
                "Baca dan setujui versi terbaru agar harga tetap bisa dikirim.",
            ),
        };
        IsiPush {
            judul,
            teks: teks.into(),
        }
    }
}

/// Hours in Aceh (WIB) in which only urgent notifications are sent. The end is outside; it may lie on the next day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JamTenang {
    dari: NaiveTime,
    sampai: NaiveTime,
}

impl JamTenang {
    /// `21:00-06:00`.
    pub fn parse(teks: &str) -> Option<Self> {
        let jam = |t: &str| NaiveTime::parse_from_str(t.trim(), "%H:%M").ok();
        let (dari, sampai) = teks.split_once('-')?;
        let (dari, sampai) = (jam(dari)?, jam(sampai)?);
        (dari != sampai).then_some(Self { dari, sampai })
    }

    pub fn berlaku(self, kini: DateTime<Utc>) -> bool {
        let jam = (kini + TimeDelta::hours(7)).time();
        if self.dari < self.sampai {
            (self.dari..self.sampai).contains(&jam)
        } else {
            jam >= self.dari || jam < self.sampai
        }
    }
}

/// 1, 2, 4, 8 minutes after the first, second, … attempt.
pub fn jeda_ulang(percobaan: i32) -> TimeDelta {
    TimeDelta::minutes(1 << (percobaan - 1).clamp(0, 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_hours_are_in_aceh_time_and_may_pass_midnight() {
        let berlaku = |jam: &str, t: &str| JamTenang::parse(jam).unwrap().berlaku(t.parse().unwrap());
        let malam = |t| berlaku("21:00-06:00", t);
        assert!(!malam("2026-12-26T13:59:59Z"), "20.59 WIB");
        assert!(malam("2026-12-26T14:00:00Z"), "21.00 WIB");
        assert!(malam("2026-12-26T22:59:59Z"), "05.59 WIB");
        assert!(!malam("2026-12-26T23:00:00Z"), "06.00 WIB");
        let siang = |t| berlaku("12:00 - 13:30", t);
        assert!(!siang("2026-12-26T04:59:59Z"), "11.59 WIB");
        assert!(siang("2026-12-26T06:29:00Z"), "13.29 WIB");
        assert!(!siang("2026-12-26T06:30:00Z"), "13.30 WIB");
        for salah in ["", "21-06", "21:00", "24:00-06:00", "06:00-06:00"] {
            assert_eq!(JamTenang::parse(salah), None, "{salah}");
        }
    }

    #[test]
    fn names_read_back_and_texts_only_count() {
        for j in JenisPush::SEMUA {
            assert_eq!(JenisPush::parse(j.nama()), Some(j));
            assert!(!j.isi(1).teks.contains("Rp"));
        }
        assert_eq!(JenisPush::parse("EwsAlertTriggered"), None);
        assert!(JenisPush::HargaDitolak.isi(3).teks.starts_with("3 entri"));
    }

    #[test]
    fn retries_wait_longer_each_time() {
        let menit = [1, 2, 3, 4].map(|n| jeda_ulang(n).num_minutes());
        assert_eq!(menit, [1, 2, 4, 8]);
    }
}

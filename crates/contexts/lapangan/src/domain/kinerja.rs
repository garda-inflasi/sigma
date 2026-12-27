//! How an officer did in one month.

use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, TimeDelta, Utc};
use kernel::waktu::hari_wib;

/// A calendar month in Aceh (WIB), kept as its first day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Periode(NaiveDate);

fn awal_wib(hari: NaiveDate) -> DateTime<Utc> {
    hari.and_time(NaiveTime::MIN).and_utc() - TimeDelta::hours(7)
}

impl Periode {
    /// The month that `saat` falls in.
    pub fn dari(saat: DateTime<Utc>) -> Self {
        let hari = hari_wib(saat);
        Self(hari - Days::new(u64::from(hari.day0())))
    }

    /// Reads `YYYY-MM`.
    pub fn parse(teks: &str) -> Option<Self> {
        let is_bentuk = teks.len() == 7 && teks.as_bytes()[4] == b'-';
        let hari = is_bentuk.then(|| format!("{teks}-01").parse().ok())?;
        hari.map(Self)
    }

    /// First moment of the month, and of the next one.
    pub fn rentang(self) -> (DateTime<Utc>, DateTime<Utc>) {
        (awal_wib(self.0), awal_wib(self.0 + Months::new(1)))
    }
}

impl std::fmt::Display for Periode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.format("%Y-%m"))
    }
}

/// What storage counts. A task belongs to the month of its deadline, a price to the month it was recorded in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HitunganKinerja {
    /// In any status, `KONFLIK` too.
    pub entri: i64,
    /// Validated or published.
    pub lolos: i64,
    pub ditolak: i64,
    pub tugas: i64,
    pub tugas_selesai: i64,
    /// Finished by the deadline. Old tasks without a time of finishing count, as in the team list of the web.
    pub tugas_tepat_waktu: i64,
}

/// Percentages with one decimal; `None` where there is nothing to divide by.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kinerja {
    pub entri_terkirim: i64,
    pub persen_tugas_selesai: Option<f64>,
    pub persen_tepat_waktu: Option<f64>,
    pub persen_lolos_validasi: Option<f64>,
}

fn persen(bagian: i64, dari: i64) -> Option<f64> {
    (dari > 0).then(|| (bagian as f64 * 1000.0 / dari as f64).round() / 10.0)
}

impl From<HitunganKinerja> for Kinerja {
    fn from(h: HitunganKinerja) -> Self {
        Self {
            entri_terkirim: h.entri,
            persen_tugas_selesai: persen(h.tugas_selesai, h.tugas),
            persen_tepat_waktu: persen(h.tugas_tepat_waktu, h.tugas_selesai),
            persen_lolos_validasi: persen(h.lolos, h.lolos + h.ditolak),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_starts_at_midnight_in_aceh() {
        let saat = |t: &str| t.parse::<DateTime<Utc>>().unwrap();
        // 00.30 WIB on the first is still the previous day in UTC.
        assert_eq!(Periode::dari(saat("2026-11-30T17:30:00Z")).to_string(), "2026-12");
        assert_eq!(Periode::dari(saat("2026-11-30T16:59:59Z")).to_string(), "2026-11");
        let (dari, sampai) = Periode::parse("2026-12").unwrap().rentang();
        assert_eq!(
            (dari, sampai),
            (saat("2026-11-30T17:00:00Z"), saat("2026-12-31T17:00:00Z"))
        );
        for salah in [
            "2026-13",
            "2026-00",
            "2026-1",
            "202612",
            "12-2026",
            "2026-12-01",
            "éé26-12",
            "",
        ] {
            assert_eq!(Periode::parse(salah), None, "{salah}");
        }
    }

    #[test]
    fn nothing_to_divide_by_is_no_percentage() {
        let kosong = Kinerja::from(HitunganKinerja::default());
        assert_eq!(kosong.entri_terkirim, 0);
        assert_eq!(
            (
                kosong.persen_tugas_selesai,
                kosong.persen_tepat_waktu,
                kosong.persen_lolos_validasi
            ),
            (None, None, None)
        );
        let k = Kinerja::from(HitunganKinerja {
            entri: 42,
            lolos: 33,
            ditolak: 1,
            tugas: 14,
            tugas_selesai: 12,
            tugas_tepat_waktu: 11,
        });
        assert_eq!(k.persen_tugas_selesai, Some(85.7));
        assert_eq!(
            (k.persen_tepat_waktu, k.persen_lolos_validasi),
            (Some(91.7), Some(97.1))
        );
    }
}

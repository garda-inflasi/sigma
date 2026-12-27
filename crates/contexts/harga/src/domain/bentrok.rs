//! When two officers disagree about one price.

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

use super::kiriman::HargaRupiah;
use super::status::EntriId;
use super::validasi::JENDELA_BENTROK_JAM;

/// Median of a market or regency counts only with this many validated prices behind it.
pub const MIN_SAMPEL_MEDIAN: i64 = 3;
pub const HARI_MEDIAN: i64 = 7;

/// Entry of another officer for the same market, commodity and type.
#[derive(Debug, Clone, PartialEq)]
pub struct Pembanding {
    pub id: EntriId,
    pub harga: i32,
    pub dicatat_pada: DateTime<Utc>,
    pub petugas_nama: String,
}

/// What the officer is shown about a conflict. Kept with the entry, so that sending it again gives the same answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RincianKonflik {
    pub harga: i32,
    pub dicatat_pada: DateTime<Utc>,
    pub median_7_hari: Option<i32>,
    pub selisih_persen: f64,
}

impl RincianKonflik {
    pub fn baru(harga: HargaRupiah, p: &Pembanding, median_7_hari: Option<i32>) -> Self {
        Self {
            harga: p.harga,
            dicatat_pada: p.dicatat_pada,
            median_7_hari,
            selisih_persen: selisih_persen(harga.nilai(), p.harga),
        }
    }
}

/// `(harga - pembanding) / pembanding × 100`, one decimal.
pub fn selisih_persen(harga: i32, pembanding: i32) -> f64 {
    let (h, p) = (f64::from(harga), f64::from(pembanding));
    ((h - p) / p * 1000.0).round() / 10.0
}

/// The closest entry in time with another price, at most [`JENDELA_BENTROK_JAM`] hours away.
pub fn cari_bentrok(
    harga: i32,
    dicatat_pada: DateTime<Utc>,
    kandidat: Vec<Pembanding>,
) -> Option<Pembanding> {
    let jeda = |p: &Pembanding| (p.dicatat_pada - dicatat_pada).abs();
    kandidat
        .into_iter()
        .filter(|p| p.harga != harga && jeda(p) <= TimeDelta::hours(JENDELA_BENTROK_JAM))
        .min_by_key(|p| (jeda(p), p.id))
}

/// Median and number of prices of one area.
pub type Sampel = (i32, i64);

/// The market itself when it has enough prices, otherwise its regency.
pub fn pilih_median(pasar: Option<Sampel>, kabupaten: Option<Sampel>) -> Option<i32> {
    [pasar, kabupaten]
        .into_iter()
        .flatten()
        .find(|(_, n)| *n >= MIN_SAMPEL_MEDIAN)
        .map(|(m, _)| m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pada(menit: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_798_000_000 + menit * 60, 0).unwrap()
    }

    fn p(id: i64, harga: i32, menit: i64) -> Pembanding {
        Pembanding {
            id: EntriId::new(id).unwrap(),
            harga,
            dicatat_pada: pada(menit),
            petugas_nama: "Lain".into(),
        }
    }

    fn cari(kandidat: Vec<Pembanding>) -> Option<i64> {
        cari_bentrok(62_000, pada(0), kandidat).map(|p| p.id.nilai())
    }

    #[test]
    fn exactly_three_hours_is_a_conflict_and_later_is_not() {
        assert_eq!(cari(vec![p(1, 60_000, 180)]), Some(1));
        assert_eq!(cari(vec![p(1, 60_000, -180)]), Some(1));
        assert_eq!(cari(vec![p(1, 60_000, 181)]), None);
    }

    #[test]
    fn the_same_price_is_no_conflict_and_the_closest_other_price_wins() {
        assert_eq!(cari(vec![p(1, 62_000, 0)]), None);
        assert_eq!(
            cari(vec![
                p(1, 62_000, 0),
                p(2, 60_000, 90),
                p(4, 61_000, -30),
                p(3, 60_000, 30)
            ]),
            Some(3)
        );
    }

    #[test]
    fn difference_is_relative_to_the_other_price() {
        assert_eq!(selisih_persen(68_500, 62_000), 10.5);
        assert_eq!(selisih_persen(50_000, 62_000), -19.4);
    }

    #[test]
    fn median_needs_three_prices() {
        assert_eq!(pilih_median(Some((10, 3)), Some((20, 9))), Some(10));
        assert_eq!(pilih_median(Some((10, 2)), Some((20, 9))), Some(20));
        assert_eq!(pilih_median(Some((10, 2)), Some((20, 2))), None);
        assert_eq!(pilih_median(None, None), None);
    }
}

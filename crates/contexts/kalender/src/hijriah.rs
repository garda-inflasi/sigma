//! Tabular Hijri calendar. It can be a day or two off the official date, so everything made from it is PERKIRAAN.

use chrono::{Datelike, NaiveDate, TimeDelta};

const EPOCH_ORDINAL: i64 = 227_015;

/// Gregorian date of a tabular Hijri date.
pub fn ke_masehi(tahun: i32, bulan: u32, hari: u32) -> Option<NaiveDate> {
    let ordinal = i64::from(hari)
        + (59 * (i64::from(bulan) - 1) + 1).div_euclid(2)
        + i64::from(tahun - 1) * 354
        + (3 + 11 * i64::from(tahun)).div_euclid(30)
        + EPOCH_ORDINAL
        - 1;
    NaiveDate::from_ymd_opt(1, 1, 1)?.checked_add_signed(TimeDelta::days(ordinal - 1))
}

/// Every occurrence of a Hijri month and day inside one Gregorian year (none, one or two), with its Hijri year.
pub fn dalam_tahun(tahun: i32, bulan: u32, hari: u32) -> Vec<(i32, NaiveDate)> {
    let kira = (i64::from(tahun - 622) * 33 / 32) as i32;
    (kira - 2..=kira + 3)
        .filter_map(|h| Some((h, ke_masehi(h, bulan, hari)?)))
        .filter(|(_, d)| d.year() == tahun)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabular_dates_stay_within_two_days_of_the_official_ones() {
        let resmi = [
            (1445, 10, 1, (2024, 4, 10)),
            (1446, 10, 1, (2025, 3, 31)),
            (1447, 10, 1, (2026, 3, 21)),
            (1448, 12, 10, (2027, 5, 17)),
            (1448, 3, 12, (2026, 8, 25)),
        ];
        for (y, m, h, (gy, gm, gd)) in resmi {
            let sebenarnya = NaiveDate::from_ymd_opt(gy, gm, gd).unwrap();
            let beda = (ke_masehi(y, m, h).unwrap() - sebenarnya).num_days().abs();
            assert!(beda <= 2, "{y}-{m}-{h}: beda {beda} hari");
        }
    }

    #[test]
    fn a_gregorian_year_can_hold_two_occurrences() {
        // Ramadan starts in January and again in December 2030.
        let r = dalam_tahun(2030, 9, 1);
        assert_eq!(r.len(), 2, "{r:?}");
        assert_eq!(dalam_tahun(2026, 10, 1).len(), 1);
    }
}

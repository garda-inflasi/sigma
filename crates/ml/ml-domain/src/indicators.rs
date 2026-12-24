//! Official BPS indicators (`public.indikator_makro`, source `BPS`) as a cycle reads them, and the day each value
//! became public.
//!
//! Release dates are conservative estimates of the BPS calendar, the same ones the API's data schedule uses
//! (`crates/contexts/ingestion/src/jadwal_rilis.rs`): inflation, CPI and farmer terms of trade of month M on the 5th
//! of M+1, unemployment of year Y on 15 January Y+1, regional GDP of year Y on 31 August Y+1, … A value that BPS
//! revises keeps the release date of its period, so features never depend on when the crawler fetched it.

use chrono::{Datelike, Months, NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};

/// One value of one indicator in one region and period.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroObservation {
    pub dataset: String,
    /// Indicator key of the crawler (`inflasi_yoy`, `ntp`, `tpt`, …).
    pub kunci: String,
    /// Indicator name (`inflasi_year_on_year`, `nilai_tukar_petani`, …).
    pub indikator: String,
    /// `0000` (Indonesia), `11` (Aceh) or a regency `11xx`.
    pub wilayah_kode: String,
    /// First day of the period.
    pub periode: NaiveDate,
    /// `HARIAN`, `BULANAN`, `TRIWULANAN` or `TAHUNAN`.
    pub frekuensi: String,
    pub nilai: f64,
    pub satuan: String,
}

impl MacroObservation {
    /// Last day of the period.
    pub fn period_end(&self) -> Option<NaiveDate> {
        period_end(self.periode, &self.frekuensi)
    }

    /// Day the value became public (see [`bps_release_date`]).
    pub fn release_date(&self) -> Option<NaiveDate> {
        bps_release_date(&self.kunci, &self.frekuensi, self.periode)
    }
}

fn first_of_month(d: NaiveDate) -> Option<NaiveDate> {
    d.with_day(1)
}

/// Last day of the period that starts at `periode`; `None` for an unknown frequency.
pub fn period_end(periode: NaiveDate, frekuensi: &str) -> Option<NaiveDate> {
    match frekuensi {
        "HARIAN" => Some(periode),
        "BULANAN" => first_of_month(periode)?
            .checked_add_months(Months::new(1))?
            .pred_opt(),
        "TRIWULANAN" => NaiveDate::from_ymd_opt(periode.year(), periode.month0() / 3 * 3 + 1, 1)?
            .checked_add_months(Months::new(3))?
            .pred_opt(),
        "TAHUNAN" => NaiveDate::from_ymd_opt(periode.year(), 12, 31),
        _ => None,
    }
}

/// Day the BPS value of `kunci` for the period starting at `periode` is public.
///
/// A key whose frequency does not match its calendar, and any other key, gets the default of its frequency:
/// daily + 2 days, monthly + 35 days, quarterly + 45 days and annual + 180 days after the end of the period.
/// `None` for an unknown frequency.
pub fn bps_release_date(kunci: &str, frekuensi: &str, periode: NaiveDate) -> Option<NaiveDate> {
    let y = periode.year();
    let on = |year: i32, month: u32, day: u32| NaiveDate::from_ymd_opt(year, month, day);
    let calendar = match (kunci, frekuensi) {
        ("inflasi_mtm" | "inflasi_yoy" | "inflasi_ytd" | "ihk" | "ihk_150" | "ntp" | "inflasi_mtm_kota", "BULANAN") => {
            first_of_month(periode)?
                .checked_add_months(Months::new(1))?
                .with_day(5)
        }
        // Sakernas wages: February on 15 May, August on 15 November; any other month waits for the next of the two.
        ("upah_buruh", "BULANAN") => match periode.month() {
            1 | 2 => on(y, 5, 15),
            3..=8 => on(y, 11, 15),
            _ => on(y + 1, 5, 15),
        },
        ("inflasi_tahunan_kota", "TAHUNAN") => on(y + 1, 1, 5),
        ("produksi_padi", "TAHUNAN") => on(y + 1, 3, 31),
        ("tpt" | "tpak", "TAHUNAN") => on(y + 1, 1, 15),
        ("pdrb_adhb" | "pdrb_adhk" | "pertumbuhan_ekonomi", "TAHUNAN") => on(y + 1, 8, 31),
        // Adjusted per-capita expenditure (Susenas of March) is published in December of the same year.
        ("pengeluaran_per_kapita", "TAHUNAN") => on(y, 12, 15),
        ("produksi_kayu", "TAHUNAN") => on(y + 1, 7, 31),
        ("produksi_perikanan", "TAHUNAN") => on(y + 2, 6, 30),
        _ => None,
    };
    if calendar.is_some() {
        return calendar;
    }
    let lag = match frekuensi {
        // Regional budget realisation (DJPK) reaches the portal well after the month has closed.
        "BULANAN" if kunci.starts_with("apbd_") => 60,
        "HARIAN" => 2,
        "BULANAN" => 35,
        "TRIWULANAN" => 45,
        _ => 180,
    };
    Some(period_end(periode, frekuensi)? + TimeDelta::days(lag))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn release_dates_follow_the_bps_calendar() {
        let rilis = |kunci: &str, frek: &str, p: NaiveDate| bps_release_date(kunci, frek, p);
        assert_eq!(
            rilis("inflasi_yoy", "BULANAN", d(2026, 11, 1)),
            Some(d(2026, 12, 5))
        );
        assert_eq!(rilis("ntp", "BULANAN", d(2026, 12, 1)), Some(d(2027, 1, 5)));
        assert_eq!(rilis("tpt", "TAHUNAN", d(2025, 1, 1)), Some(d(2026, 1, 15)));
        assert_eq!(
            rilis("pertumbuhan_ekonomi", "TAHUNAN", d(2025, 1, 1)),
            Some(d(2026, 8, 31))
        );
        assert_eq!(
            rilis("upah_buruh", "BULANAN", d(2026, 2, 1)),
            Some(d(2026, 5, 15))
        );
        assert_eq!(
            rilis("upah_buruh", "BULANAN", d(2026, 8, 1)),
            Some(d(2026, 11, 15))
        );
        assert_eq!(
            rilis("upah_buruh", "BULANAN", d(2026, 11, 1)),
            Some(d(2027, 5, 15))
        );
        assert_eq!(
            rilis("produksi_perikanan", "TAHUNAN", d(2024, 1, 1)),
            Some(d(2026, 6, 30))
        );
        // Defaults per frequency, also for a key whose frequency does not match its calendar.
        assert_eq!(rilis("lain", "BULANAN", d(2026, 1, 1)), Some(d(2026, 3, 7)));
        assert_eq!(
            rilis("inflasi_yoy", "TAHUNAN", d(2025, 1, 1)),
            Some(d(2026, 6, 29))
        );
        assert_eq!(rilis("lain", "TRIWULANAN", d(2026, 5, 1)), Some(d(2026, 8, 14)));
        assert_eq!(rilis("lain", "HARIAN", d(2026, 5, 1)), Some(d(2026, 5, 3)));
        assert_eq!(rilis("apbd_serapan_belanja", "BULANAN", d(2026, 1, 1)), Some(d(2026, 4, 1)));
        assert_eq!(rilis("lain", "MINGGUAN", d(2026, 5, 1)), None);
    }

    #[test]
    fn feature_indicators_are_public_only_after_their_period_ends() {
        for (kunci, frek) in [
            ("inflasi_yoy", "BULANAN"),
            ("ntp", "BULANAN"),
            ("tpt", "TAHUNAN"),
            ("pertumbuhan_ekonomi", "TAHUNAN"),
            ("upah_buruh", "BULANAN"),
        ] {
            for m in 1..=12 {
                let p = d(2026, if frek == "TAHUNAN" { 1 } else { m }, 1);
                let end = period_end(p, frek).unwrap();
                assert!(bps_release_date(kunci, frek, p).unwrap() > end, "{kunci} {p}");
            }
        }
        assert_eq!(period_end(d(2026, 2, 1), "BULANAN"), Some(d(2026, 2, 28)));
        assert_eq!(period_end(d(2026, 11, 1), "TRIWULANAN"), Some(d(2026, 12, 31)));
    }
}

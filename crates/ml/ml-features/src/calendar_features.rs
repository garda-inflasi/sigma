//! Indonesian holiday and Islamic calendar features (100% deterministic, leakage-free).
//!
//! Mirrors `apps/ml/src/garda_ml/features/calendar_features.py` verbatim.

use chrono::{Datelike, NaiveDate, TimeDelta};

pub const IDULFITRI: [(i32, u32, u32); 13] = [
    (2018, 6, 15), (2019, 6, 5), (2020, 5, 24), (2021, 5, 13), (2022, 5, 2), (2023, 4, 22),
    (2024, 4, 10), (2025, 3, 31), (2026, 3, 21), (2027, 3, 10), (2028, 2, 27), (2029, 2, 15),
    (2030, 2, 5),
];

pub const IDULADHA: [(i32, u32, u32); 13] = [
    (2018, 8, 22), (2019, 8, 11), (2020, 7, 31), (2021, 7, 20), (2022, 7, 10), (2023, 6, 29),
    (2024, 6, 17), (2025, 6, 6), (2026, 5, 27), (2027, 5, 17), (2028, 5, 5), (2029, 4, 24),
    (2030, 4, 13),
];

pub const AWAL_RAMADAN: [(i32, u32, u32); 14] = [
    (2018, 5, 17), (2019, 5, 6), (2020, 4, 24), (2021, 4, 13), (2022, 4, 3), (2023, 3, 23),
    (2024, 3, 12), (2025, 3, 1), (2026, 2, 19), (2027, 2, 8), (2028, 1, 28), (2029, 1, 16),
    (2030, 1, 6), (2030, 12, 26),
];

const HIJRI_EPOCH_ORDINAL: i64 = 227_015;
const TABLE_SNAP_DAYS: i64 = 3;

/// Convert a tabular Hijri date into a Gregorian [`NaiveDate`] (matching Python `date.fromordinal`).
pub fn hijri_to_gregorian(year: i32, month: u32, day: u32) -> NaiveDate {
    let ordinal = i64::from(day)
        + (29.5 * f64::from(month - 1)).ceil() as i64
        + i64::from(year - 1) * 354
        + (3 + 11 * i64::from(year)).div_euclid(30)
        + HIJRI_EPOCH_ORDINAL
        - 1;
    // Python ordinal 1 == 0001-01-01 (ce_days offset 1).
    let base = NaiveDate::from_ymd_opt(1, 1, 1).expect("epoch valid");
    base + TimeDelta::days(ordinal - 1)
}

fn build_event_dates(hijri_month: u32, hijri_day: u32, official: &[(i32, u32, u32)]) -> Vec<NaiveDate> {
    let table: Vec<NaiveDate> = official
        .iter()
        .map(|&(y, m, d)| NaiveDate::from_ymd_opt(y, m, d).expect("official date valid"))
        .collect();
    let mut dates = Vec::with_capacity(64);
    for hijri_year in 1430..1491 {
        let approx = hijri_to_gregorian(hijri_year, hijri_month, hijri_day);
        let snapped = table
            .iter()
            .copied()
            .find(|&d| (d - approx).num_days().abs() <= TABLE_SNAP_DAYS);
        dates.push(snapped.unwrap_or(approx));
    }
    dates.sort();
    dates.dedup();
    dates
}

fn days_until(day: NaiveDate, events: &[NaiveDate]) -> f64 {
    let pos = events.partition_point(|&e| e < day).min(events.len() - 1);
    (events[pos] - day).num_days() as f64
}

fn days_since(day: NaiveDate, events: &[NaiveDate]) -> f64 {
    let idx = events.partition_point(|&e| e <= day).saturating_sub(1);
    (day - events[idx]).num_days() as f64
}

fn annual_holidays(dates: &[NaiveDate], month: u32, day: u32) -> Vec<NaiveDate> {
    let min_y = dates.iter().map(Datelike::year).min().unwrap_or(2020) - 1;
    let max_y = dates.iter().map(Datelike::year).max().unwrap_or(2030) + 1;
    (min_y..=max_y)
        .filter_map(|y| NaiveDate::from_ymd_opt(y, month, day))
        .collect()
}

/// Deterministic calendar proximity features for one business date.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalendarFeatures {
    pub kal_hari_ke_idulfitri: f64,
    pub kal_hari_sejak_idulfitri: f64,
    pub kal_hari_ke_iduladha: f64,
    pub kal_is_ramadan: f64,
    pub kal_hari_ke_natal: f64,
    pub kal_hari_ke_tahun_baru: f64,
    pub kal_hari_minggu: f64,
    pub kal_bulan: f64,
}

/// Build calendar features matching `build_calendar_features` column names & clipping bounds.
pub fn build_calendar_features(dates: &[NaiveDate]) -> Vec<CalendarFeatures> {
    if dates.is_empty() {
        return Vec::new();
    }
    let eid_fitr = build_event_dates(10, 1, &IDULFITRI);
    let eid_adha = build_event_dates(12, 10, &IDULADHA);
    let ramadan = build_event_dates(9, 1, &AWAL_RAMADAN);
    let christmas = annual_holidays(dates, 12, 25);
    let new_year = annual_holidays(dates, 1, 1);

    dates
        .iter()
        .map(|&d| {
            let to_eid = days_until(d, &eid_fitr);
            let since_ramadan = days_since(d, &ramadan);
            let is_ramadan = if (0.0..31.0).contains(&since_ramadan) && to_eid > 0.0 && to_eid <= 30.0 {
                1.0
            } else {
                0.0
            };
            CalendarFeatures {
                kal_hari_ke_idulfitri: to_eid.clamp(0.0, 90.0),
                kal_hari_sejak_idulfitri: days_since(d, &eid_fitr).clamp(0.0, 45.0),
                kal_hari_ke_iduladha: days_until(d, &eid_adha).clamp(0.0, 60.0),
                kal_is_ramadan: is_ramadan,
                kal_hari_ke_natal: days_until(d, &christmas).clamp(0.0, 45.0),
                kal_hari_ke_tahun_baru: days_until(d, &new_year).clamp(0.0, 45.0),
                // Monday=0 .. Sunday=6 (matches pandas `dayofweek`)
                kal_hari_minggu: f64::from(d.weekday().num_days_from_monday()),
                kal_bulan: f64::from(d.month()),
            }
        })
        .collect()
}

/// Return the first Eid al-Fitr Gregorian date in the specified year.
pub fn eid_fitr_date(gregorian_year: i32) -> NaiveDate {
    let eid_fitr = build_event_dates(10, 1, &IDULFITRI);
    let start = NaiveDate::from_ymd_opt(gregorian_year, 1, 1).expect("year start valid");
    let pos = eid_fitr.partition_point(|&e| e < start).min(eid_fitr.len() - 1);
    eid_fitr[pos]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eid_fitr_and_ramadan_match_official_indonesia_table() {
        assert_eq!(eid_fitr_date(2026), NaiveDate::from_ymd_opt(2026, 3, 21).unwrap());
        assert_eq!(eid_fitr_date(2025), NaiveDate::from_ymd_opt(2025, 3, 31).unwrap());

        let inside_ramadan = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        let after_eid = NaiveDate::from_ymd_opt(2026, 3, 25).unwrap();
        let feats = build_calendar_features(&[inside_ramadan, after_eid]);
        assert_eq!(feats[0].kal_is_ramadan, 1.0);
        assert_eq!(feats[0].kal_hari_ke_idulfitri, 11.0);
        assert_eq!(feats[1].kal_is_ramadan, 0.0);
        assert_eq!(feats[1].kal_hari_sejak_idulfitri, 4.0);
    }
}

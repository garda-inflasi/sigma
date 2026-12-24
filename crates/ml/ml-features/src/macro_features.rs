//! Macro indicator `asof_release` joiner preventing publication-date leakage, and the BPS indicators the panel
//! reads (`indikator_makro`, each point with its explicit release date).

use std::collections::BTreeMap;

use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::release_lag_days;
use ml_domain::indicators::MacroObservation;

/// Month-on-month change (%) of the BPS food CPI (`BPS_TABLES`, see `apps/ml/src/macro_ihk.rs`).
pub const IHK_MAKANAN_MTM: &str = "ihk_makanan_mtm";
/// Year-on-year CPI inflation (%), BPS key `inflasi_yoy`.
pub const INFLASI_YOY: &str = "inflasi_yoy";
/// Month-on-month CPI inflation (%), BPS key `inflasi_mtm`.
pub const INFLASI_MTM: &str = "inflasi_mtm";
/// Open unemployment rate (%), BPS key `tpt`.
pub const TPT: &str = "tpt";
/// Real regional GDP growth (%), BPS key `pertumbuhan_ekonomi`.
pub const PERTUMBUHAN_EKONOMI: &str = "pertumbuhan_ekonomi";
/// Budget absorption (%): cumulative spending over the budget of the year, DJPK key.
pub const SERAPAN_BELANJA: &str = "apbd_serapan_belanja";
/// Fiscal room (%): regional income not tied up in staff and interest, DJPK key.
pub const RUANG_FISKAL: &str = "apbd_ruang_fiskal";
/// Share (%) of subsidies and social aid in the budget, DJPK key.
pub const PORSI_SUBSIDI_BANSOS: &str = "apbd_porsi_subsidi_bansos";
/// Region whose points stand in for a regency without its own series of an indicator.
pub const PROVINCE: &str = "11";

#[derive(Debug, Clone, PartialEq)]
pub struct MacroPoint {
    pub domain: String,
    pub indicator: String,
    pub frequency: String,
    pub period_end: NaiveDate,
    pub release_date: Option<NaiveDate>,
    pub value: f64,
}

impl MacroPoint {
    /// Effective date when this macro observation became publicly known.
    pub fn effective_release_date(&self) -> NaiveDate {
        if let Some(d) = self.release_date {
            return d;
        }
        let lag = release_lag_days(&self.frequency).unwrap_or(35);
        self.period_end + TimeDelta::days(i64::from(lag))
    }
}

/// Canonical slug matching Python `_slugify` so XAI factor grouping stays stable.
pub fn slugify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_us = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Perform leakage-free backward as-of lookup against effective release dates.
///
/// Pass the points of one indicator only: the newest released point wins, whatever its indicator.
pub fn asof_release<'a>(
    dates: &[NaiveDate],
    points: impl IntoIterator<Item = &'a MacroPoint>,
) -> Vec<Option<f64>> {
    let mut sorted: Vec<(NaiveDate, f64)> = points
        .into_iter()
        .map(|p| (p.effective_release_date(), p.value))
        .collect();
    sorted.sort_by_key(|(d, _)| *d);

    dates
        .iter()
        .map(|&day| {
            let idx = sorted.partition_point(|(rel, _)| *rel <= day);
            if idx == 0 {
                None
            } else {
                Some(sorted[idx - 1].1)
            }
        })
        .collect()
}

/// Points of `indicator` for `region`, or of the province when the region has none of that indicator.
pub fn indicator_points<'a>(
    by_region: &'a BTreeMap<String, Vec<MacroPoint>>,
    region: &str,
    indicator: &str,
) -> Vec<&'a MacroPoint> {
    let of = |code: &str| -> Vec<&'a MacroPoint> {
        by_region
            .get(code)
            .map(|pts| pts.iter().filter(|p| p.indicator == indicator).collect())
            .unwrap_or_default()
    };
    let own = of(region);
    if own.is_empty() && region != PROVINCE {
        of(PROVINCE)
    } else {
        own
    }
}

fn point(o: &MacroObservation, indicator: &str, value: f64) -> Option<MacroPoint> {
    Some(MacroPoint {
        domain: if o.kunci.starts_with("apbd_") { "DJPK" } else { "BPS" }.into(),
        indicator: indicator.into(),
        frequency: o.frekuensi.clone(),
        period_end: o.period_end()?,
        release_date: Some(o.release_date()?),
        value,
    })
}

fn is_aceh_region(code: &str) -> bool {
    code == PROVINCE || (code.len() == 4 && code.starts_with(PROVINCE))
}

/// Panel points of the BPS indicators per region (`"11"` = province, `"11xx"` = regency), as published and each
/// released on its calendar date: inflation m-to-m and y-on-y, open unemployment, real GDP growth and the DJPK budget ratios.
///
/// The farmer terms of trade (NTP) is deliberately not a feature: it exists for the province only, so in a model
/// pooled over regencies its monthly value marks the month rather than the place, and in walk-forward A/B runs it
/// raised the out-of-sample error of the pooled GBDT. It stays in the cycle's macro block.
pub fn bps_macro_points(observations: &[MacroObservation]) -> BTreeMap<String, Vec<MacroPoint>> {
    let mut out: BTreeMap<String, Vec<MacroPoint>> = BTreeMap::new();
    for o in observations
        .iter()
        .filter(|o| o.nilai.is_finite() && is_aceh_region(&o.wilayah_kode))
    {
        let indicator = match (o.kunci.as_str(), o.frekuensi.as_str()) {
            ("inflasi_mtm", "BULANAN") => INFLASI_MTM,
            ("inflasi_yoy", "BULANAN") => INFLASI_YOY,
            ("tpt", "TAHUNAN") => TPT,
            ("pertumbuhan_ekonomi", "TAHUNAN") => PERTUMBUHAN_EKONOMI,
            ("apbd_serapan_belanja", "BULANAN") => SERAPAN_BELANJA,
            ("apbd_ruang_fiskal", "BULANAN") => RUANG_FISKAL,
            ("apbd_porsi_subsidi_bansos", "BULANAN") => PORSI_SUBSIDI_BANSOS,
            _ => continue,
        };
        if let Some(p) = point(o, indicator, o.nilai) {
            out.entry(o.wilayah_kode.clone()).or_default().push(p);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asof_release_respects_conservative_monthly_lag() {
        let p = MacroPoint {
            domain: "INFLASI".into(),
            indicator: "inflasi_yoy".into(),
            frequency: "BULANAN".into(),
            period_end: NaiveDate::from_ymd_opt(2026, 4, 30).unwrap(),
            release_date: None, // -> +35 days = 2026-06-04
            value: 3.12,
        };
        let vals = asof_release(
            &[
                NaiveDate::from_ymd_opt(2026, 6, 3).unwrap(),
                NaiveDate::from_ymd_opt(2026, 6, 4).unwrap(),
            ],
            &[p],
        );
        assert_eq!(vals, vec![None, Some(3.12)]);
    }

    fn obs(kunci: &str, wilayah: &str, frek: &str, y: i32, m: u32, nilai: f64) -> MacroObservation {
        MacroObservation {
            dataset: "bps".into(),
            kunci: kunci.into(),
            indikator: kunci.into(),
            wilayah_kode: wilayah.into(),
            periode: NaiveDate::from_ymd_opt(y, m, 1).unwrap(),
            frekuensi: frek.into(),
            nilai,
            satuan: "persen".into(),
        }
    }

    #[test]
    fn bps_points_carry_explicit_release_dates() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        let points = bps_macro_points(&[
            obs("inflasi_yoy", "1171", "BULANAN", 2026, 10, 3.1),
            obs("ntp", "11", "BULANAN", 2026, 9, 123.0), // block only, not a feature
            obs("tpt", "11", "BULANAN", 2026, 9, 5.0),   // unexpected frequency
            obs("tpt", "1106", "TAHUNAN", 2025, 1, 5.2),
            obs("pertumbuhan_ekonomi", "1171", "TAHUNAN", 2025, 1, 4.4),
            obs("tpt", "0000", "TAHUNAN", 2025, 1, 4.9), // national: not a panel region
            obs("ihk", "1171", "BULANAN", 2026, 10, 110.0), // not a panel indicator
        ]);
        assert_eq!(points.keys().collect::<Vec<_>>(), ["1106", "1171"]);
        let kota = &points["1171"];
        let yoy = kota.iter().find(|p| p.indicator == INFLASI_YOY).unwrap();
        assert_eq!(
            (yoy.period_end, yoy.release_date),
            (d(2026, 10, 31), Some(d(2026, 11, 5)))
        );
        let pe = kota.iter().find(|p| p.indicator == PERTUMBUHAN_EKONOMI).unwrap();
        assert_eq!(pe.release_date, Some(d(2026, 8, 31)));
        assert_eq!(points["1106"][0].release_date, Some(d(2026, 1, 15)));
        assert_eq!(points["1106"][0].period_end, d(2025, 12, 31));
    }

    #[test]
    fn indicator_points_fall_back_to_the_province_per_indicator() {
        let points = bps_macro_points(&[
            obs("inflasi_yoy", "1171", "BULANAN", 2026, 10, 3.1),
            obs("inflasi_yoy", "11", "BULANAN", 2026, 10, 2.0),
            obs("tpt", "11", "TAHUNAN", 2025, 1, 5.5),
        ]);
        let value = |region: &str, ind: &str| indicator_points(&points, region, ind).first().map(|p| p.value);
        assert_eq!(value("1171", INFLASI_YOY), Some(3.1), "own series first");
        assert_eq!(value("1171", TPT), Some(5.5), "no own TPT: the province");
        assert_eq!(value("1106", INFLASI_YOY), Some(2.0));
        assert_eq!(value("1106", PERTUMBUHAN_EKONOMI), None);
        // As of release only: inflation of October 2026 is unknown on 4 November.
        let d = |m, day| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let vals = asof_release(
            &[d(11, 4), d(11, 5)],
            indicator_points(&points, "1171", INFLASI_YOY),
        );
        assert_eq!(vals, vec![None, Some(3.1)]);
    }
}

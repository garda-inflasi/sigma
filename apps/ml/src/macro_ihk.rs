//! BPS food CPI (`BPS_TABLES`, dataset `…ihk_01_makanan…`) as a month-on-month macro feature.
//!
//! Every sub-index of a regency is turned into a month-on-month change and averaged per month. The value is
//! known only from its release (period end + the monthly release lag), which `asof_release` enforces.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use ml_data::schemas::RawPriceRecord;
use ml_features::macro_features::MacroPoint;

pub const DATASET_MARKER: &str = "ihk_01_makanan";
pub const INDICATOR: &str = ml_features::macro_features::IHK_MAKANAN_MTM;
pub const PROVINCE: &str = "11";

fn month_end(d: NaiveDate) -> Option<NaiveDate> {
    let (y, m) = if d.month() == 12 {
        (d.year() + 1, 1)
    } else {
        (d.year(), d.month() + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1)?.pred_opt()
}

fn region(code: &str) -> String {
    match code.trim() {
        "1100" | "11" => PROVINCE.into(),
        other => other.into(),
    }
}

const MONTHS: [&str; 12] = [
    "januari", "februari", "maret", "april", "mei", "juni", "juli", "agustus", "september", "oktober", "november",
    "desember",
];

/// Name of the sub-index without the month that older raw files append to it (`…_tembakau_januari`). With the month
/// in the name every month is a series of its own and no change can be computed.
fn sub_index(indicator: &str) -> &str {
    match indicator.rsplit_once('_') {
        Some((name, month)) if MONTHS.contains(&month) => name,
        _ => indicator,
    }
}

/// Month-on-month change (%) of the food CPI per regency (province rows under `"11"`).
pub fn macro_points_from_records(records: &[RawPriceRecord]) -> BTreeMap<String, Vec<MacroPoint>> {
    // (region, indicator) -> month -> index value
    let mut levels: BTreeMap<(String, &str), BTreeMap<NaiveDate, f64>> = BTreeMap::new();
    for r in records
        .iter()
        .filter(|r| r.indikator.starts_with(DATASET_MARKER) && !r.is_carried_forward)
    {
        let (Some(kab), Some(v), Some(end)) = (r.kabupaten_kode.as_deref(), r.nilai, month_end(r.periode))
        else {
            continue;
        };
        if v.is_finite() && v > 0.0 {
            levels
                .entry((region(kab), sub_index(&r.indikator)))
                .or_default()
                .insert(end, v);
        }
    }
    let mut changes: BTreeMap<String, BTreeMap<NaiveDate, Vec<f64>>> = BTreeMap::new();
    for ((kab, _), series) in &levels {
        let months: Vec<(&NaiveDate, &f64)> = series.iter().collect();
        for w in months.windows(2) {
            let ((d0, v0), (d1, v1)) = (w[0], w[1]);
            // Only consecutive months; a gap would mix several months into one change.
            if month_end(*d0 + chrono::TimeDelta::days(1)) == Some(*d1) {
                changes
                    .entry(kab.clone())
                    .or_default()
                    .entry(*d1)
                    .or_default()
                    .push((v1 / v0 - 1.0) * 100.0);
            }
        }
    }
    changes
        .into_iter()
        .map(|(kab, months)| {
            let points = months
                .into_iter()
                .map(|(end, vals)| MacroPoint {
                    domain: "BPS".into(),
                    indicator: INDICATOR.into(),
                    frequency: "BULANAN".into(),
                    period_end: end,
                    release_date: None,
                    value: vals.iter().sum::<f64>() / vals.len() as f64,
                })
                .collect();
            (kab, points)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use ml_domain::enums::SourceStatus;

    fn rec(kab: &str, indikator: &str, y: i32, m: u32, v: f64) -> RawPriceRecord {
        RawPriceRecord {
            record_id: format!("{kab}{indikator}{y}{m}"),
            sumber: "BPS_TABLES".into(),
            dataset: "bps_tbl_01_ihk_01_makanan".into(),
            kunci_seri: indikator.into(),
            indikator: indikator.into(),
            komoditas_kode: None,
            kabupaten_kode: Some(kab.into()),
            satuan: "indeks".into(),
            frekuensi: "monthly".into(),
            periode: NaiveDate::from_ymd_opt(y, m, 1).unwrap(),
            nilai: Some(v),
            is_carried_forward: false,
            last_available_date: None,
            crawled_at: Utc::now(),
            crawl_date: "2026-12-01".into(),
            source_status: SourceStatus::Fresh,
            run_id: "r".into(),
            jenis_data: "AKTUAL".into(),
            status_validasi: None,
        }
    }

    #[test]
    fn a_month_in_the_name_of_a_series_is_not_part_of_it() {
        let points = macro_points_from_records(&[
            rec("1171", "ihk_01_makanan_makanan_september", 2026, 9, 100.0),
            rec("1171", "ihk_01_makanan_makanan_oktober", 2026, 10, 102.0),
            rec("1171", "ihk_01_makanan_makanan", 2026, 11, 102.0),
        ]);
        let values: Vec<f64> = points["1171"].iter().map(|p| (p.value * 1e6).round() / 1e6).collect();
        assert_eq!(values, [2.0, 0.0]);
    }

    #[test]
    fn month_on_month_changes_average_sub_indices_and_skip_gaps() {
        let records = vec![
            rec("1171", "ihk_01_makanan_a", 2026, 9, 100.0),
            rec("1171", "ihk_01_makanan_a", 2026, 10, 102.0),
            rec("1171", "ihk_01_makanan_b", 2026, 9, 200.0),
            rec("1171", "ihk_01_makanan_b", 2026, 10, 200.0),
            rec("1100", "ihk_01_makanan_a", 2026, 8, 100.0),
            rec("1100", "ihk_01_makanan_a", 2026, 10, 110.0), // September missing
            rec("1171", "ihk_umum", 2026, 10, 120.0),
        ];
        let points = macro_points_from_records(&records);
        let kota = &points["1171"];
        assert_eq!(kota.len(), 1);
        assert_eq!(kota[0].period_end, NaiveDate::from_ymd_opt(2026, 10, 31).unwrap());
        assert!((kota[0].value - 1.0).abs() < 1e-12, "(2% + 0%) / 2");
        assert!(kota[0].effective_release_date() > kota[0].period_end);
        assert!(!points.contains_key(PROVINCE), "a gap gives no change");
    }
}

//! Fuses official crawler prices (PIHPS/SP2KP/BAPANAS) with validated field-team prices (LAPANGAN) into one
//! daily series per commodity × regency.
//!
//! * Official values weigh 1.0. One official source is primary (most days); another official source only fills
//!   missing days, rescaled to the primary level by the median ratio of their shared days.
//! * Field entries are checked first: absolute bounds (Rp 100 … Rp 2,000,000) and a causal robust z-score on
//!   log price (trailing 30-day median ± 3.5·1.4826·MAD). A field series whose level disagrees systematically
//!   with the official one (median ratio outside [0.6, 1.6], e.g. another unit) stays out of the fused series
//!   but is still reported. Otherwise field values are brought to the official level by that ratio and enter
//!   with weight `status weight × FIELD_TRUST` as a weighted geometric mean.
//! * The dense series ends on its last real observation (`cutoff_data`); gaps are forward-filled and aged.
//!
//! `series::build_daily_series` (one source per series) stays as the reference the parity tests pin.

use std::collections::BTreeMap;

use chrono::{NaiveDate, TimeDelta};
use ml_data::schemas::SilverPriceRow;
use ml_domain::constants::{FORECAST_MIN_POINTS, INFERENCE_MIN_TRAIN_DAYS, OFFICIAL_PRICE_SOURCES};
use ml_domain::entities::PriceSeries;
use serde_json::{Value, json};

pub const PRICE_MIN_IDR: f64 = 100.0;
pub const PRICE_MAX_IDR: f64 = 2_000_000.0;
/// Trust in a field value relative to an official one, on top of its validation status weight.
pub const FIELD_TRUST: f64 = 0.6;
pub const OUTLIER_Z: f64 = 3.5;
const OUTLIER_WINDOW_DAYS: i64 = 30;
const OUTLIER_MIN_ENTRIES: usize = 5;
/// Smallest MAD on log price used for the z-score, so a flat window does not flag every real move
/// (with 3.5 robust z, a flat window still accepts moves up to ≈ 16%).
const MAD_FLOOR: f64 = 0.03;
pub const LEVEL_RATIO_MIN: f64 = 0.6;
pub const LEVEL_RATIO_MAX: f64 = 1.6;
const MIN_OVERLAP_DAYS: usize = 5;
pub const SOURCE_HISTORY_DAYS: i64 = 90;
const FIELD_SOURCE: &str = "LAPANGAN";

/// Where the value of a grid day came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayOrigin {
    Official,
    Field,
    Both,
}

/// One fused series and the facts behind it.
#[derive(Debug, Clone)]
pub struct FusedSeries {
    pub series: PriceSeries,
    /// Last day with a real observation; the series ends here.
    pub cutoff: NaiveDate,
    /// Origin of every grid day, `None` when forward-filled.
    pub origin: Vec<Option<DayOrigin>>,
    /// `ln(field / official)` before level adjustment, on days with both.
    pub field_gap: Vec<Option<f64>>,
    /// Share of field weight in the fused value of the day.
    pub field_share: Vec<f64>,
    /// Daily official values with their source.
    pub official_days: BTreeMap<NaiveDate, (f64, String)>,
    /// Daily field values (status-weighted mean, before level adjustment) and the number of entries.
    pub field_days: BTreeMap<NaiveDate, (f64, usize)>,
    pub n_official: usize,
    /// Field entries that entered the fused series.
    pub n_field: usize,
    pub field_outliers: usize,
    /// Median field/official ratio of the series, when both exist.
    pub level_ratio: Option<f64>,
    pub field_excluded: bool,
    pub weight_official: f64,
    pub weight_field: f64,
    pub primary_source: String,
}

impl FusedSeries {
    /// `FUSI`, `RESMI` or `ENTRI` (field only).
    pub fn sumber_harga(&self) -> &'static str {
        match (self.n_official > 0, self.n_field > 0) {
            (true, true) => "FUSI",
            (true, false) => "RESMI",
            _ => "ENTRI",
        }
    }

    /// Share of official and field weight in the fused days.
    pub fn proportions(&self) -> (f64, f64) {
        let total = self.weight_official + self.weight_field;
        if total <= 0.0 {
            return (0.0, 0.0);
        }
        (self.weight_official / total, self.weight_field / total)
    }

    /// Observed prices of the last 90 days per origin (`seri_sumber`).
    pub fn seri_sumber(&self) -> Value {
        let from = self.cutoff - TimeDelta::days(SOURCE_HISTORY_DAYS - 1);
        let round = |v: f64| (v * 100.0).round() / 100.0;
        let crawler: Vec<Value> = self
            .official_days
            .range(from..=self.cutoff)
            .map(|(d, (v, src))| json!({ "tanggal": d, "nilai": round(*v), "sumber": src }))
            .collect();
        let lapangan: Vec<Value> = self
            .field_days
            .range(from..=self.cutoff)
            .map(|(d, (v, n))| json!({ "tanggal": d, "nilai": round(*v), "n": n }))
            .collect();
        json!({ "crawler": crawler, "lapangan": lapangan })
    }
}

/// Fused series plus what was left out.
#[derive(Debug, Default)]
pub struct FusedSet {
    pub series: Vec<FusedSeries>,
    pub too_short: usize,
    pub field_excluded: usize,
    pub field_outliers: usize,
}

/// Sum of values and their count per day.
type DailySums = BTreeMap<NaiveDate, (f64, usize)>;

fn median(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let n = values.len();
    Some(if n % 2 == 1 {
        values[n / 2]
    } else {
        0.5 * (values[n / 2 - 1] + values[n / 2])
    })
}

fn in_bounds(v: f64) -> bool {
    v.is_finite() && (PRICE_MIN_IDR..=PRICE_MAX_IDR).contains(&v)
}

fn source_rank(source: &str) -> usize {
    OFFICIAL_PRICE_SOURCES
        .iter()
        .position(|s| *s == source)
        .unwrap_or(OFFICIAL_PRICE_SOURCES.len())
}

/// Keep field entries whose log price is within `OUTLIER_Z` robust z of the trailing 30-day window.
/// Windows with fewer than 5 entries cannot judge and keep the entry. Returns (kept, dropped).
pub fn filter_field_outliers(entries: &[(NaiveDate, f64, f64)]) -> (Vec<(NaiveDate, f64, f64)>, usize) {
    let mut sorted: Vec<(NaiveDate, f64, f64)> = entries.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    let logs: Vec<f64> = sorted.iter().map(|e| e.1.ln()).collect();
    let mut kept = Vec::with_capacity(sorted.len());
    let mut dropped = 0;
    let mut lo = 0;
    for (i, e) in sorted.iter().enumerate() {
        while (e.0 - sorted[lo].0).num_days() > OUTLIER_WINDOW_DAYS {
            lo += 1;
        }
        let hi = sorted[i..].iter().take_while(|x| x.0 == e.0).count() + i;
        let mut window: Vec<f64> = logs[lo..hi].to_vec();
        if window.len() >= OUTLIER_MIN_ENTRIES {
            let med = median(&mut window).unwrap_or(logs[i]);
            let mut dev: Vec<f64> = window.iter().map(|v| (v - med).abs()).collect();
            let mad = median(&mut dev).unwrap_or(0.0).max(MAD_FLOOR);
            if (logs[i] - med).abs() / (1.4826 * mad) > OUTLIER_Z {
                dropped += 1;
                continue;
            }
        }
        kept.push(*e);
    }
    (kept, dropped)
}

/// Official value per day: the primary source, gaps filled by other official sources at the primary level.
fn official_daily(rows: &[&SilverPriceRow]) -> (BTreeMap<NaiveDate, (f64, String)>, usize, String) {
    let mut per_source: BTreeMap<&str, DailySums> = BTreeMap::new();
    for r in rows {
        let day = per_source
            .entry(r.sumber.as_str())
            .or_default()
            .entry(r.periode)
            .or_insert((0.0, 0));
        day.0 += r.nilai;
        day.1 += 1;
    }
    let mut sources: Vec<(&str, DailySums)> = per_source.into_iter().collect();
    sources.sort_by(|a, b| {
        b.1.len()
            .cmp(&a.1.len())
            .then_with(|| source_rank(a.0).cmp(&source_rank(b.0)))
    });
    let Some((primary, days)) = sources.first() else {
        return (BTreeMap::new(), 0, String::new());
    };
    let mut out: BTreeMap<NaiveDate, (f64, String)> = days
        .iter()
        .map(|(d, (sum, n))| (*d, (sum / *n as f64, (*primary).to_string())))
        .collect();
    let mut used = days.values().map(|(_, n)| n).sum::<usize>();
    for (source, other) in sources.iter().skip(1) {
        let mut ratios: Vec<f64> = other
            .iter()
            .filter_map(|(d, (sum, n))| Some(sum / *n as f64 / out.get(d)?.0))
            .collect();
        if ratios.len() < MIN_OVERLAP_DAYS {
            continue;
        }
        let Some(ratio) = median(&mut ratios).filter(|r| *r > 0.0) else {
            continue;
        };
        for (d, (sum, n)) in other {
            if !out.contains_key(d) {
                out.insert(*d, (sum / *n as f64 / ratio, (*source).to_string()));
                used += n;
            }
        }
    }
    (out, used, (*primary).to_string())
}

/// Build one fused daily series per commodity and regency, from rows of the `history_days` days up to
/// `cycle_date`.
pub fn build_fused_series(rows: &[SilverPriceRow], cycle_date: NaiveDate, history_days: i64) -> FusedSet {
    let earliest = cycle_date - TimeDelta::days(history_days);
    let mut grouped: BTreeMap<(&str, &str), Vec<&SilverPriceRow>> = BTreeMap::new();
    for r in rows
        .iter()
        .filter(|r| r.periode <= cycle_date && r.periode >= earliest && in_bounds(r.nilai))
    {
        grouped
            .entry((&r.komoditas_kode, &r.kabupaten_kode))
            .or_default()
            .push(r);
    }
    let mut out = FusedSet::default();
    for ((commodity, regency), items) in grouped {
        let official: Vec<&SilverPriceRow> = items
            .iter()
            .copied()
            .filter(|r| OFFICIAL_PRICE_SOURCES.contains(&r.sumber.as_str()))
            .collect();
        let field: Vec<(NaiveDate, f64, f64)> = items
            .iter()
            .filter(|r| r.sumber == FIELD_SOURCE && r.weight > 0.0)
            .map(|r| (r.periode, r.nilai, r.weight))
            .collect();
        let unit = items
            .iter()
            .find(|r| OFFICIAL_PRICE_SOURCES.contains(&r.sumber.as_str()))
            .or(items.first());
        let unit = unit.map(|r| r.satuan.clone()).unwrap_or_default();
        match fuse_one(commodity, regency, &unit, &official, &field) {
            Some(f) => {
                out.field_excluded += usize::from(f.field_excluded);
                out.field_outliers += f.field_outliers;
                out.series.push(f);
            }
            None => out.too_short += 1,
        }
    }
    out
}

fn fuse_one(
    commodity: &str,
    regency: &str,
    unit: &str,
    official_rows: &[&SilverPriceRow],
    field_entries: &[(NaiveDate, f64, f64)],
) -> Option<FusedSeries> {
    let (official_days, n_official, primary) = official_daily(official_rows);
    let (field_kept, field_outliers) = filter_field_outliers(field_entries);

    // Daily field value: status-weighted mean, highest status weight, number of entries.
    let mut field_acc: BTreeMap<NaiveDate, (f64, f64, f64, usize)> = BTreeMap::new();
    for (d, v, w) in &field_kept {
        let e = field_acc.entry(*d).or_insert((0.0, 0.0, 0.0, 0));
        e.0 += w * v;
        e.1 += w;
        e.2 = e.2.max(*w);
        e.3 += 1;
    }
    let field_days: BTreeMap<NaiveDate, (f64, usize)> = field_acc
        .iter()
        .map(|(d, (wv, w, _, n))| (*d, (wv / w, *n)))
        .collect();

    // Level of field against official: shared days first, whole-series medians otherwise.
    let level_ratio = if official_days.is_empty() || field_days.is_empty() {
        None
    } else {
        let mut shared: Vec<f64> = field_days
            .iter()
            .filter_map(|(d, (f, _))| Some(f / official_days.get(d)?.0))
            .collect();
        if shared.len() >= MIN_OVERLAP_DAYS {
            median(&mut shared)
        } else {
            let mut f: Vec<f64> = field_days.values().map(|v| v.0).collect();
            let mut o: Vec<f64> = official_days.values().map(|v| v.0).collect();
            Some(median(&mut f)? / median(&mut o)?)
        }
    };
    let field_excluded = level_ratio.is_some_and(|r| !(LEVEL_RATIO_MIN..=LEVEL_RATIO_MAX).contains(&r));
    let adjust = level_ratio.filter(|_| !field_excluded).unwrap_or(1.0);

    // day -> (log value, origin, field gap, field share, day weight)
    let mut days: BTreeMap<NaiveDate, (f64, DayOrigin, Option<f64>, f64, f64)> = BTreeMap::new();
    let (mut weight_official, mut weight_field) = (0.0, 0.0);
    for (d, (o, _)) in &official_days {
        days.insert(*d, (o.ln(), DayOrigin::Official, None, 0.0, 1.0));
        weight_official += 1.0;
    }
    let mut n_field = 0;
    if !field_excluded {
        for (d, (wv, w, w_max, n)) in &field_acc {
            let f = wv / w;
            let wf = FIELD_TRUST * w_max;
            let f_log = (f / adjust).ln();
            n_field += n;
            weight_field += wf;
            match days.get_mut(d) {
                Some(day) => {
                    let o_log = day.0;
                    *day = (
                        (o_log + wf * f_log) / (1.0 + wf),
                        DayOrigin::Both,
                        Some(f.ln() - o_log),
                        wf / (1.0 + wf),
                        1.0,
                    );
                }
                None => {
                    days.insert(*d, (f_log, DayOrigin::Field, None, 1.0, wf));
                }
            }
        }
    }

    let (Some((&first, _)), Some((&last, _))) = (days.first_key_value(), days.last_key_value()) else {
        return None;
    };
    let grid_days = (last - first).num_days() + 1;
    if days.len() < FORECAST_MIN_POINTS || grid_days < INFERENCE_MIN_TRAIN_DAYS as i64 {
        return None;
    }
    let capacity = grid_days as usize;
    let mut series = PriceSeries {
        commodity_code: commodity.into(),
        regency_code: regency.into(),
        dates: Vec::with_capacity(capacity),
        log_prices: Vec::with_capacity(capacity),
        is_original: Vec::with_capacity(capacity),
        weights: Vec::with_capacity(capacity),
        ages: Vec::with_capacity(capacity),
        unit: unit.into(),
        source_code: if n_official > 0 && n_field > 0 {
            "FUSI".into()
        } else if n_official > 0 {
            primary.clone()
        } else {
            FIELD_SOURCE.into()
        },
    };
    let mut origin = Vec::with_capacity(capacity);
    let mut field_gap = Vec::with_capacity(capacity);
    let mut field_share = Vec::with_capacity(capacity);
    let (mut log_price, mut weight, mut age) = (0.0, 1.0, 0.0);
    for offset in 0..grid_days {
        let date = first + TimeDelta::days(offset);
        match days.get(&date) {
            Some((v, o, gap, share, w)) => {
                (log_price, weight, age) = (*v, *w, 0.0);
                origin.push(Some(*o));
                field_gap.push(*gap);
                field_share.push(*share);
            }
            None => {
                age += 1.0;
                origin.push(None);
                field_gap.push(None);
                field_share.push(0.0);
            }
        }
        series.dates.push(date);
        series.log_prices.push(log_price);
        series.is_original.push(age == 0.0);
        series.weights.push(weight);
        series.ages.push(age);
    }
    Some(FusedSeries {
        series,
        cutoff: last,
        origin,
        field_gap,
        field_share,
        official_days,
        field_days,
        n_official,
        n_field,
        field_outliers,
        level_ratio,
        field_excluded,
        weight_official,
        weight_field,
        primary_source: primary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;

    fn d(i: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, 1).unwrap() + TimeDelta::days(i)
    }

    fn row(sumber: &str, i: i64, nilai: f64, weight: f64) -> SilverPriceRow {
        SilverPriceRow {
            kunci_seri: format!("{sumber}:{i}:{nilai}"),
            sumber: sumber.into(),
            komoditas_kode: "CBM-KRT".into(),
            kabupaten_kode: "1171".into(),
            periode: d(i),
            nilai,
            satuan: "Rp/kg".into(),
            weight,
            crawled_at: Utc::now(),
        }
    }

    #[test]
    fn field_values_weigh_status_times_trust_at_the_official_level() {
        // Field level 10% above official on every day: adjusted to the official level, so no jump.
        let mut rows: Vec<_> = (0..40).map(|i| row("PIHPS", i, 40_000.0, 1.0)).collect();
        rows.extend((0..45).map(|i| row("LAPANGAN", i, 44_000.0, 0.8)));
        let set = build_fused_series(&rows, d(50), 400);
        let f = &set.series[0];
        assert_eq!(f.sumber_harga(), "FUSI");
        assert!((f.level_ratio.unwrap() - 1.1).abs() < 1e-12);
        assert!(
            (f.series.log_prices[10].exp() - 40_000.0).abs() < 1e-6,
            "same level after adjustment"
        );
        // Field-only days continue at the official level, and the series ends on the last real day.
        assert!((f.series.log_prices[44].exp() - 40_000.0).abs() < 1e-6);
        assert_eq!(f.cutoff, d(44));
        assert_eq!(f.origin[10], Some(DayOrigin::Both));
        assert_eq!(f.origin[42], Some(DayOrigin::Field));
        let wf = FIELD_TRUST * 0.8;
        assert!((f.field_share[10] - wf / (1.0 + wf)).abs() < 1e-12);
        assert!((f.field_gap[10].unwrap() - 1.1_f64.ln()).abs() < 1e-12);
        let (p_off, p_field) = f.proportions();
        assert!((p_off + p_field - 1.0).abs() < 1e-12 && p_field > 0.0);
        assert_eq!((f.n_official, f.n_field), (40, 45));
    }

    #[test]
    fn weighted_geometric_mean_on_shared_days_follows_field_moves() {
        let mut rows: Vec<_> = (0..30).map(|i| row("PIHPS", i, 10_000.0, 1.0)).collect();
        rows.extend((0..30).map(|i| row("LAPANGAN", i, if i == 20 { 11_000.0 } else { 10_000.0 }, 1.0)));
        let f = &build_fused_series(&rows, d(30), 400).series[0];
        let wf = FIELD_TRUST;
        let expected = ((10_000.0_f64).ln() + wf * (11_000.0_f64).ln()) / (1.0 + wf);
        assert!((f.series.log_prices[20] - expected).abs() < 1e-12);
    }

    #[test]
    fn robust_z_drops_field_outliers_only_with_a_full_window() {
        let mut entries: Vec<(NaiveDate, f64, f64)> = (0..20)
            .map(|i| (d(i), 10_000.0 + (i % 3) as f64 * 100.0, 1.0))
            .collect();
        entries.push((d(20), 100_000.0, 1.0)); // ten times the level: a typo
        entries.push((d(21), 10_300.0, 1.0));
        let (kept, dropped) = filter_field_outliers(&entries);
        assert_eq!(dropped, 1);
        assert!(kept.iter().all(|e| e.1 < 20_000.0));
        // Too few entries in the window to judge.
        let (kept, dropped) = filter_field_outliers(&[(d(0), 10_000.0, 1.0), (d(1), 90_000.0, 1.0)]);
        assert_eq!((kept.len(), dropped), (2, 0));
    }

    #[test]
    fn unit_mismatch_keeps_field_out_and_still_reports_it() {
        // Field quoted per ons (0.1 kg) against official per kg: ratio 0.1.
        let mut rows: Vec<_> = (0..40).map(|i| row("PIHPS", i, 40_000.0, 1.0)).collect();
        rows.extend((0..40).map(|i| row("LAPANGAN", i, 4_000.0, 1.0)));
        let set = build_fused_series(&rows, d(40), 400);
        let f = &set.series[0];
        assert!(f.field_excluded);
        assert_eq!(set.field_excluded, 1);
        assert_eq!(f.sumber_harga(), "RESMI");
        assert!(
            f.series
                .log_prices
                .iter()
                .all(|v| (v.exp() - 40_000.0).abs() < 1e-6)
        );
        assert_eq!(f.seri_sumber()["lapangan"].as_array().map(Vec::len), Some(40));
        // Out-of-bounds prices never enter.
        let bad: Vec<_> = (0..40).map(|i| row("PIHPS", i, 50.0, 1.0)).collect();
        assert!(build_fused_series(&bad, d(40), 400).series.is_empty());
    }

    #[test]
    fn single_origin_series_still_work() {
        let field: Vec<_> = (0..30).map(|i| row("LAPANGAN", i, 20_000.0, 1.0)).collect();
        let f = &build_fused_series(&field, d(30), 400).series[0];
        assert_eq!(f.sumber_harga(), "ENTRI");
        assert_eq!(f.proportions(), (0.0, 1.0));
        let official: Vec<_> = (0..30)
            .filter(|i| i % 7 < 5)
            .map(|i| row("PIHPS", i, 20_000.0, 1.0))
            .collect();
        let f = &build_fused_series(&official, d(40), 400).series[0];
        assert_eq!(f.sumber_harga(), "RESMI");
        assert_eq!(f.cutoff, d(29));
        assert_eq!(f.series.ages.last(), Some(&0.0));
        let short: Vec<_> = (0..5).map(|i| row("PIHPS", i, 20_000.0, 1.0)).collect();
        assert_eq!(build_fused_series(&short, d(40), 400).too_short, 1);
    }

    #[test]
    fn a_second_official_source_fills_gaps_at_the_primary_level() {
        let mut rows: Vec<_> = (0..30)
            .filter(|i| *i != 10)
            .map(|i| row("PIHPS", i, 10_000.0, 1.0))
            .collect();
        rows.extend((0..30).map(|i| row("SP2KP", i, 12_000.0, 1.0)));
        let f = &build_fused_series(&rows, d(30), 400).series[0];
        assert_eq!(f.primary_source, "SP2KP", "most days wins");
        // PIHPS (29 days) fills nothing because SP2KP has every day; the level stays SP2KP's.
        assert!(
            f.series
                .log_prices
                .iter()
                .all(|v| (v.exp() - 12_000.0).abs() < 1e-6)
        );
    }
}

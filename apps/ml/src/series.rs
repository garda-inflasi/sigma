//! Turns raw observations into the dense daily series and weather history a cycle trains on.
//!
//! Follows the retired Python pipeline (`merge_price_observations` + `alignment`): one primary source
//! per series, one value per day, causal forward fill up to the cutoff.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use ml_data::schemas::{RawPriceRecord, SilverPriceRow};
use ml_domain::constants::{
    FORECAST_MIN_POINTS, INFERENCE_MIN_TRAIN_DAYS, MAX_FORECAST_STALE_DAYS, OFFICIAL_PRICE_SOURCES,
};
use ml_domain::entities::PriceSeries;
use ml_features::weather_features::WeatherObs;

/// Usable series plus why the others were left out.
#[derive(Debug, Default)]
pub struct SeriesSet {
    pub series: Vec<PriceSeries>,
    pub too_short: usize,
    pub too_stale: usize,
}

fn source_rank(source: &str) -> usize {
    OFFICIAL_PRICE_SOURCES
        .iter()
        .position(|s| *s == source)
        .unwrap_or(OFFICIAL_PRICE_SOURCES.len())
}

enum Unusable {
    TooShort,
    TooStale,
}

/// Dense daily series of one source up to `cutoff`, or why its history cannot support a forecast.
fn dense_series(
    commodity: &str,
    regency: &str,
    source: &str,
    rows: &[&SilverPriceRow],
    cutoff: NaiveDate,
) -> Result<PriceSeries, Unusable> {
    // day -> (sum of weight * price, sum of weights, highest weight)
    let mut by_day: BTreeMap<NaiveDate, (f64, f64, f64)> = BTreeMap::new();
    let mut unit = "";
    for r in rows.iter().filter(|r| r.sumber == source) {
        let day = by_day.entry(r.periode).or_insert((0.0, 0.0, 0.0));
        day.0 += r.weight * r.nilai;
        day.1 += r.weight;
        day.2 = day.2.max(r.weight);
        unit = &r.satuan;
    }
    let (Some((&first, _)), Some((&last, _))) = (by_day.first_key_value(), by_day.last_key_value()) else {
        return Err(Unusable::TooShort);
    };
    let grid_days = (cutoff - first).num_days() + 1;
    if by_day.len() < FORECAST_MIN_POINTS || grid_days < INFERENCE_MIN_TRAIN_DAYS as i64 {
        return Err(Unusable::TooShort);
    }
    if (cutoff - last).num_days() > i64::from(MAX_FORECAST_STALE_DAYS) {
        return Err(Unusable::TooStale);
    }

    let capacity = grid_days as usize;
    let mut s = PriceSeries {
        commodity_code: commodity.into(),
        regency_code: regency.into(),
        dates: Vec::with_capacity(capacity),
        log_prices: Vec::with_capacity(capacity),
        is_original: Vec::with_capacity(capacity),
        weights: Vec::with_capacity(capacity),
        ages: Vec::with_capacity(capacity),
        unit: unit.into(),
        source_code: source.into(),
    };
    let (mut log_price, mut weight, mut age) = (0.0, 1.0, 0.0);
    for offset in 0..grid_days {
        let date = first + TimeDelta::days(offset);
        let observed = by_day.get(&date);
        match observed {
            Some((weighted, total, highest)) => {
                log_price = (weighted / total).ln();
                weight = *highest;
                age = 0.0;
            }
            None => age += 1.0,
        }
        s.dates.push(date);
        s.log_prices.push(log_price);
        s.is_original.push(observed.is_some());
        s.weights.push(weight);
        s.ages.push(age);
    }
    Ok(s)
}

/// Build one daily series per commodity and regency.
///
/// Sources are never mixed inside a series: their price levels differ, and a switch would look like a
/// price jump. The highest-ranked source with enough recent history is used, so an official source that
/// has only just started does not displace a complete field series.
pub fn build_daily_series(rows: &[SilverPriceRow], cutoff: NaiveDate) -> SeriesSet {
    let mut grouped: BTreeMap<(&str, &str), Vec<&SilverPriceRow>> = BTreeMap::new();
    for r in rows.iter().filter(|r| r.periode <= cutoff) {
        grouped.entry((&r.komoditas_kode, &r.kabupaten_kode)).or_default().push(r);
    }

    let mut out = SeriesSet::default();
    for ((commodity, regency), items) in grouped {
        let mut sources: Vec<&str> = items.iter().map(|r| r.sumber.as_str()).collect();
        sources.sort_by_key(|s| (source_rank(s), *s));
        sources.dedup();

        let mut stale = false;
        let usable = sources.into_iter().find_map(|source| {
            match dense_series(commodity, regency, source, &items, cutoff) {
                Ok(series) => Some(series),
                Err(why) => {
                    stale |= matches!(why, Unusable::TooStale);
                    None
                }
            }
        });
        match usable {
            Some(series) => out.series.push(series),
            None if stale => out.too_stale += 1,
            None => out.too_short += 1,
        }
    }
    out
}

/// Daily rainfall and temperature per regency from historical (never forecast) weather records.
pub fn build_weather_history(records: &[RawPriceRecord]) -> Vec<WeatherObs> {
    type Latest = Option<(DateTime<Utc>, f64)>;
    let mut by_day: BTreeMap<(&str, NaiveDate), (Latest, Latest)> = BTreeMap::new();
    for r in records {
        if r.is_carried_forward || r.jenis_data.eq_ignore_ascii_case("PRAKIRAAN") {
            continue;
        }
        let (Some(regency), Some(value)) = (r.kabupaten_kode.as_deref(), r.nilai) else {
            continue;
        };
        let day = by_day.entry((regency, r.periode)).or_default();
        let slot = match r.indikator.as_str() {
            "curah_hujan_harian" => &mut day.0,
            "suhu_rata" => &mut day.1,
            _ => continue,
        };
        if slot.is_none_or(|(at, _)| r.crawled_at >= at) {
            *slot = Some((r.crawled_at, value));
        }
    }
    by_day
        .into_iter()
        .filter_map(|((regency, date), (rain, temp))| {
            Some(WeatherObs {
                regency_code: regency.into(),
                date,
                rainfall_mm: rain?.1,
                temp_c: temp?.1,
                is_forecast: false,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, 1).unwrap() + TimeDelta::days(day)
    }

    fn row(sumber: &str, day: i64, nilai: f64, weight: f64) -> SilverPriceRow {
        SilverPriceRow {
            kunci_seri: format!("{sumber}{day}{nilai}"),
            sumber: sumber.into(),
            komoditas_kode: "BRS-MED".into(),
            kabupaten_kode: "1171".into(),
            periode: d(day),
            nilai,
            satuan: "Rp/kg".into(),
            weight,
            crawled_at: Utc::now(),
        }
    }

    #[test]
    fn several_markets_on_one_day_become_one_weighted_value() {
        let mut rows: Vec<_> = (0..30).map(|i| row("LAPANGAN", i, 10_000.0, 1.0)).collect();
        rows.push(row("LAPANGAN", 29, 13_000.0, 0.5));
        let set = build_daily_series(&rows, d(29));
        assert_eq!(set.series.len(), 1);
        let s = &set.series[0];
        assert_eq!(s.dates.len(), 30, "satu nilai per hari");
        assert!((s.log_prices[29].exp() - 11_000.0).abs() < 1e-6);
    }

    #[test]
    fn gaps_are_filled_forward_to_the_cutoff_and_marked() {
        // Weekday-only source, last seen 4 days before the cutoff.
        let rows: Vec<_> = (0..36).filter(|i| i % 7 < 5).map(|i| row("PIHPS", i, 10_000.0 + i as f64, 1.0)).collect();
        let set = build_daily_series(&rows, d(39));
        let s = &set.series[0];
        assert_eq!(s.dates.len(), 40);
        assert!(!s.is_original[5] && (s.log_prices[5].exp() - 10_004.0).abs() < 1e-6);
        assert_eq!(s.ages[39], 4.0);
        assert_eq!(s.last_original_idx(), Some(35));
    }

    #[test]
    fn official_source_wins_and_levels_are_not_mixed() {
        let mut rows: Vec<_> = (0..30).map(|i| row("LAPANGAN", i, 90_000.0, 1.0)).collect();
        rows.extend((0..30).map(|i| row("PIHPS", i, 10_000.0, 1.0)));
        let s = &build_daily_series(&rows, d(29)).series[0];
        assert_eq!(s.source_code, "PIHPS");
        assert!(s.log_prices.iter().all(|v| (v.exp() - 10_000.0).abs() < 1e-6));
    }

    #[test]
    fn new_official_source_does_not_displace_a_complete_field_series() {
        let mut rows: Vec<_> = (0..40).map(|i| row("LAPANGAN", i, 90_000.0, 1.0)).collect();
        rows.extend((34..40).map(|i| row("PIHPS", i, 10_000.0, 1.0)));
        let set = build_daily_series(&rows, d(39));
        assert_eq!((set.series.len(), set.too_short), (1, 0));
        assert_eq!(set.series[0].source_code, "LAPANGAN");
    }

    #[test]
    fn short_and_stale_series_are_counted_not_forecast() {
        let short: Vec<_> = (0..6).map(|i| row("PIHPS", i, 1.0, 1.0)).collect();
        assert_eq!(build_daily_series(&short, d(6)).too_short, 1);
        let stale: Vec<_> = (0..30).map(|i| row("PIHPS", i, 1.0, 1.0)).collect();
        let set = build_daily_series(&stale, d(29 + 46));
        assert_eq!((set.series.len(), set.too_stale), (0, 1));
    }
}

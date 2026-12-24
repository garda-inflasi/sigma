//! Causal feature panel of one commodity across its regencies: own price momentum, calendar, lagged weather,
//! road disruptions, neighbour price spillover, food balance, field-versus-official gap and BPS macro indicators
//! (food CPI, inflation, unemployment, GDP growth) with DJPK budget ratios.
//!
//! Every feature at day `t` uses only information available on `t` (weather with the `t - 2` lag, monthly
//! balances as of their period, macro values as of their BPS release date). Missing values are `NaN`; models
//! impute them from their own training rows and drop columns that do not vary.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::{MAX_LABEL_STALE_DAYS, WEATHER_AVAILABILITY_LAG_DAYS};
use ml_domain::enums::FactorGroup;

use crate::calendar_index::{CalendarIndex, CalendarView, TARGET_FEATURES};
use crate::macro_features::{
    IHK_MAKANAN_MTM, INFLASI_MTM, INFLASI_YOY, MacroPoint, PERTUMBUHAN_EKONOMI, PORSI_SUBSIDI_BANSOS, RUANG_FISKAL,
    SERAPAN_BELANJA, TPT, asof_release, indicator_points,
};
use crate::region_graph::RegionGraph;
use crate::weather_features::WeatherObs;

pub const N_FEATURES: usize = 42;

/// Feature names; the prefix names the evidence group (see [`feature_group`]). `kal_t_*` describe the target day and
/// are only filled by [`CommodityPanel::row`].
pub const FEATURE_NAMES: [&str; N_FEATURES] = [
    "tren_r1",
    "tren_r7",
    "tren_r14",
    "tren_r30",
    "tren_ma7",
    "tren_vol14",
    "tren_umur",
    "kal_hari_minggu",
    "kal_hari_ke_idulfitri",
    "kal_is_ramadan",
    "kal_hari_ke_natal",
    "kal_hari_ke_tahun_baru",
    "cuaca_hujan_7",
    "cuaca_hujan_anomali",
    "cuaca_suhu_7",
    "cuaca_hujan_sentra",
    "log_gangguan",
    "log_gangguan_tetangga",
    "tet_r7",
    "tet_selisih",
    "tet_surplus",
    "ner_surplus",
    "lap_selisih",
    "lap_porsi",
    "makro_ihk_makanan_mtm",
    "makro_inflasi_mtm",
    "makro_inflasi_yoy",
    "makro_tpt",
    "makro_pertumbuhan_ekonomi",
    "makro_serapan_belanja",
    "makro_ruang_fiskal",
    "makro_porsi_subsidi_bansos",
    "ben_fase",
    "ben_hari",
    "ben_tetangga",
    "kal_t_menjelang",
    "kal_t_sesudah",
    "kal_t_beda_menjelang",
    "kal_t_ramadan",
    "kal_t_meugang",
    "kal_t_maulid",
    "kal_t_libur",
];

/// Macro features and the indicator (`MacroPoint::indicator`) each one reads, per regency with the province as
/// fallback.
pub const MACRO_FEATURES: [(&str, &str); 8] = [
    ("makro_ihk_makanan_mtm", IHK_MAKANAN_MTM),
    ("makro_inflasi_mtm", INFLASI_MTM),
    ("makro_inflasi_yoy", INFLASI_YOY),
    ("makro_tpt", TPT),
    ("makro_pertumbuhan_ekonomi", PERTUMBUHAN_EKONOMI),
    ("makro_serapan_belanja", SERAPAN_BELANJA),
    ("makro_ruang_fiskal", RUANG_FISKAL),
    ("makro_porsi_subsidi_bansos", PORSI_SUBSIDI_BANSOS),
];

/// Index of a feature by name.
pub fn feature_index(name: &str) -> Option<usize> {
    FEATURE_NAMES.iter().position(|n| *n == name)
}

/// Evidence group of a feature.
pub fn feature_group(name: &str) -> FactorGroup {
    match name.split('_').next() {
        Some("kal" | "ben") => FactorGroup::Calendar,
        Some("cuaca") => FactorGroup::Weather,
        Some("log") => FactorGroup::Logistics,
        Some("tet") => FactorGroup::Neighbours,
        Some("ner") => FactorGroup::Balance,
        Some("lap") => FactorGroup::FieldEntries,
        Some("makro") => FactorGroup::Macro,
        _ => FactorGroup::Trend,
    }
}

/// Signed log scale for tonnages: `sign(x) * ln(1 + |x|)`.
pub fn slog(x: f64) -> f64 {
    x.signum() * x.abs().ln_1p()
}

/// Daily historical weather per regency.
#[derive(Debug, Clone, Default)]
pub struct WeatherIndex {
    by_regency: BTreeMap<String, BTreeMap<NaiveDate, (f64, f64)>>,
}

impl WeatherIndex {
    pub fn new(obs: &[WeatherObs]) -> Self {
        let mut by_regency: BTreeMap<String, BTreeMap<NaiveDate, (f64, f64)>> = BTreeMap::new();
        for o in obs
            .iter()
            .filter(|o| !o.is_forecast && o.rainfall_mm.is_finite() && o.temp_c.is_finite())
        {
            by_regency
                .entry(o.regency_code.clone())
                .or_default()
                .insert(o.date, (o.rainfall_mm, o.temp_c));
        }
        Self { by_regency }
    }

    pub fn is_empty(&self) -> bool {
        self.by_regency.is_empty()
    }

    pub fn regencies(&self) -> usize {
        self.by_regency.len()
    }

    /// Mean of `pick` over the `days` days ending `WEATHER_AVAILABILITY_LAG_DAYS` before `day`; needs half the days.
    fn window_mean(&self, kab: &str, day: NaiveDate, days: i64, pick: fn(&(f64, f64)) -> f64) -> Option<f64> {
        let end = day - TimeDelta::days(i64::from(WEATHER_AVAILABILITY_LAG_DAYS));
        let start = end - TimeDelta::days(days - 1);
        let vals: Vec<f64> = self
            .by_regency
            .get(kab)?
            .range(start..=end)
            .map(|(_, v)| pick(v))
            .collect();
        (vals.len() as i64 * 2 >= days).then(|| vals.iter().sum::<f64>() / vals.len() as f64)
    }

    /// Rainfall over the 7 available days (mm).
    pub fn rain_7(&self, kab: &str, day: NaiveDate) -> Option<f64> {
        self.window_mean(kab, day, 7, |v| v.0).map(|m| m * 7.0)
    }

    /// Mean daily rainfall of the last 30 available days (mm/day).
    pub fn rain_30_daily(&self, kab: &str, day: NaiveDate) -> Option<f64> {
        self.window_mean(kab, day, 30, |v| v.0)
    }

    /// Last 7 days against the last 30 days, in mm per day.
    pub fn rain_anomaly(&self, kab: &str, day: NaiveDate) -> Option<f64> {
        Some(self.window_mean(kab, day, 7, |v| v.0)? - self.rain_30_daily(kab, day)?)
    }

    pub fn temp_7(&self, kab: &str, day: NaiveDate) -> Option<f64> {
        self.window_mean(kab, day, 7, |v| v.1)
    }
}

/// Monthly balance as of `day`: the newest period that has started, if it is at most three months old.
pub fn balance_asof(rows: &[(NaiveDate, f64)], day: NaiveDate) -> Option<f64> {
    let idx = rows.partition_point(|(p, _)| *p <= day);
    let (period, value) = rows.get(idx.checked_sub(1)?)?;
    ((day - *period).num_days() <= 92).then_some(*value)
}

/// One daily series of the commodity (dense from `start`, last day = its cutoff).
#[derive(Debug, Clone, Copy)]
pub struct SeriesInput<'a> {
    pub regency: &'a str,
    pub start: NaiveDate,
    pub log_prices: &'a [f64],
    pub ages: &'a [f64],
    /// `ln(field / official)` on days with both, before any level adjustment.
    pub field_gap: &'a [Option<f64>],
    /// Share of field weight in the fused value of the day (0 when official only or forward-filled).
    pub field_share: &'a [f64],
}

/// Context shared by all series of the commodity.
#[derive(Debug, Clone, Copy)]
pub struct PanelContext<'a> {
    pub graph: &'a RegionGraph,
    pub weather: &'a WeatherIndex,
    /// Surplus (+) or deficit (-) in tonnes per regency, sorted by period.
    pub balances: &'a BTreeMap<String, Vec<(NaiveDate, f64)>>,
    /// Macro points of every indicator per region (`"11"` = province), each with its release date; see
    /// [`MACRO_FEATURES`].
    pub macro_points: &'a BTreeMap<String, Vec<MacroPoint>>,
    /// Production centres whose rain matters for horticulture.
    pub production_centres: &'a [&'a str],
    /// Kalender Aceh; an empty index leaves the event features missing.
    pub calendar: &'a CalendarIndex,
    /// Every code the commodity is known under, for events that name commodities.
    pub commodity_codes: &'a [&'a str],
}

/// Features of every series and day on a shared calendar.
#[derive(Debug, Clone)]
pub struct CommodityPanel {
    pub regencies: Vec<String>,
    pub start: NaiveDate,
    pub n_days: usize,
    pub log_price: Vec<Vec<Option<f64>>>,
    pub age: Vec<Vec<Option<f64>>>,
    /// `features[s][t]`, `NaN` for missing values and days outside the series.
    pub features: Vec<Vec<[f64; N_FEATURES]>>,
    /// Price-carrying neighbours and their weights, per series and day.
    pub neighbours: Vec<Vec<Vec<(usize, f64)>>>,
    /// Calendar of the commodity per regency.
    pub calendar: Vec<CalendarView>,
    /// Days of an emergency response per series, as known on the last day of the panel.
    pub emergency: Vec<Vec<bool>>,
}

impl CommodityPanel {
    pub fn day_index(&self, day: NaiveDate) -> Option<usize> {
        let i = (day - self.start).num_days();
        (0..self.n_days as i64).contains(&i).then_some(i as usize)
    }

    pub fn date(&self, t: usize) -> NaiveDate {
        self.start + TimeDelta::days(t as i64)
    }

    /// Features of a forecast made on `t` for `t + h`: those of `t` and the calendar of the target day as known on `t`.
    pub fn row(&self, s: usize, t: usize, h: usize) -> [f64; N_FEATURES] {
        let mut f = self.features[s][t];
        let origin = self.date(t);
        let target = self.calendar[s].target(origin, origin + TimeDelta::days(h as i64));
        let first = N_FEATURES - TARGET_FEATURES.len();
        f[first..].copy_from_slice(&target);
        f
    }

    /// Observed log return from `t` to `t + h`, only when `t + h` holds a fresh genuine observation.
    pub fn target(&self, s: usize, t: usize, h: usize) -> Option<f64> {
        let (now, later) = (
            self.log_price[s].get(t)?.as_ref()?,
            self.log_price[s].get(t + h)?.as_ref()?,
        );
        let age = self.age[s].get(t + h).copied().flatten()?;
        (age <= f64::from(MAX_LABEL_STALE_DAYS) && age < h as f64).then(|| later - now)
    }

    /// Daily log returns of a series over `[from, to]`.
    pub fn returns(&self, s: usize, from: usize, to: usize) -> Vec<Option<f64>> {
        (from.max(1)..=to.min(self.n_days.saturating_sub(1)))
            .map(|t| Some(self.log_price[s][t]? - self.log_price[s][t - 1]?))
            .collect()
    }
}

fn mean(vals: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = vals.fold((0.0, 0usize), |(s, n), v| (s + v, n + 1));
    (n > 0).then(|| sum / n as f64)
}

/// Build the panel of one commodity.
pub fn build_commodity_panel(series: &[SeriesInput<'_>], ctx: &PanelContext<'_>) -> CommodityPanel {
    let start = series.iter().map(|s| s.start).min().unwrap_or(NaiveDate::MIN);
    let end = series
        .iter()
        .map(|s| s.start + TimeDelta::days(s.log_prices.len() as i64 - 1))
        .max()
        .unwrap_or(start);
    let n_days = if series.is_empty() {
        0
    } else {
        ((end - start).num_days() + 1) as usize
    };
    let dates: Vec<NaiveDate> = (0..n_days).map(|t| start + TimeDelta::days(t as i64)).collect();
    let calendar: Vec<CalendarView> = series
        .iter()
        .map(|s| ctx.calendar.view(s.regency, ctx.commodity_codes))
        .collect();
    let emergency: Vec<Vec<bool>> = series
        .iter()
        .map(|s| {
            dates
                .iter()
                .map(|&d| ctx.calendar.emergency(s.regency, d, end))
                .collect()
        })
        .collect();

    let place = |s: &SeriesInput<'_>, vals: &[f64]| -> Vec<Option<f64>> {
        let offset = (s.start - start).num_days() as usize;
        (0..n_days)
            .map(|t| t.checked_sub(offset).and_then(|i| vals.get(i)).copied())
            .collect()
    };
    let log_price: Vec<Vec<Option<f64>>> = series.iter().map(|s| place(s, s.log_prices)).collect();
    let age: Vec<Vec<Option<f64>>> = series.iter().map(|s| place(s, s.ages)).collect();
    let share: Vec<Vec<Option<f64>>> = series.iter().map(|s| place(s, s.field_share)).collect();
    let gap: Vec<Vec<Option<f64>>> = series
        .iter()
        .map(|s| {
            let offset = (s.start - start).num_days() as usize;
            (0..n_days)
                .map(|t| {
                    t.checked_sub(offset)
                        .and_then(|i| s.field_gap.get(i))
                        .copied()
                        .flatten()
                })
                .collect()
        })
        .collect();
    let index: BTreeMap<&str, usize> = series.iter().enumerate().map(|(i, s)| (s.regency, i)).collect();

    // Rain anomaly of the production centres, once per day.
    let sentra: Vec<Option<f64>> = dates
        .iter()
        .map(|&d| {
            mean(
                ctx.production_centres
                    .iter()
                    .filter_map(|k| ctx.weather.rain_anomaly(k, d)),
            )
        })
        .collect();
    let all_regencies: BTreeSet<&str> = series
        .iter()
        .map(|s| s.regency)
        .chain(ctx.balances.keys().map(String::as_str))
        .collect();

    let mut features = Vec::with_capacity(series.len());
    let mut neighbours = Vec::with_capacity(series.len());
    for (s, input) in series.iter().enumerate() {
        let kab = input.regency;
        let lp = &log_price[s];
        let lag = |t: usize, k: usize| Some(lp[t]? - lp[t.checked_sub(k)?]?);
        // One series per indicator: the regency's own, else the province's.
        let macro_vals: Vec<Vec<Option<f64>>> = MACRO_FEATURES
            .iter()
            .map(|(_, indicator)| {
                let pts = indicator_points(ctx.macro_points, kab, indicator);
                if pts.is_empty() {
                    vec![None; n_days]
                } else {
                    asof_release(&dates, pts)
                }
            })
            .collect();
        let own_balance = ctx.balances.get(kab);
        let mut rows = Vec::with_capacity(n_days);
        let mut nb_rows = Vec::with_capacity(n_days);
        for t in 0..n_days {
            let mut f = [f64::NAN; N_FEATURES];
            let Some(p_t) = lp[t] else {
                rows.push(f);
                nb_rows.push(Vec::new());
                continue;
            };
            let d = dates[t];
            let set = |f: &mut [f64; N_FEATURES], name: &str, v: Option<f64>| {
                if let (Some(i), Some(v)) = (feature_index(name), v.filter(|v| v.is_finite())) {
                    f[i] = v;
                }
            };
            set(&mut f, "tren_r1", lag(t, 1));
            set(&mut f, "tren_r7", lag(t, 7));
            set(&mut f, "tren_r14", lag(t, 14));
            set(&mut f, "tren_r30", lag(t, 30));
            let window: Vec<f64> = (t.saturating_sub(6)..=t).filter_map(|i| lp[i]).collect();
            set(
                &mut f,
                "tren_ma7",
                (window.len() >= 3).then(|| p_t - window.iter().sum::<f64>() / window.len() as f64),
            );
            let rets: Vec<f64> = (t.saturating_sub(13)..=t).filter_map(|i| lag(i, 1)).collect();
            if rets.len() >= 5 {
                let m = rets.iter().sum::<f64>() / rets.len() as f64;
                let var = rets.iter().map(|r| (r - m).powi(2)).sum::<f64>() / (rets.len() - 1) as f64;
                set(&mut f, "tren_vol14", Some(var.sqrt()));
            }
            set(&mut f, "tren_umur", age[s][t]);
            let c = calendar[s].origin(d);
            set(&mut f, "kal_hari_minggu", Some(c.hari_minggu));
            set(&mut f, "kal_hari_ke_idulfitri", Some(c.hari_ke_idulfitri));
            set(&mut f, "kal_is_ramadan", Some(c.is_ramadan));
            set(&mut f, "kal_hari_ke_natal", Some(c.hari_ke_natal));
            set(&mut f, "kal_hari_ke_tahun_baru", Some(c.hari_ke_tahun_baru));
            let own = ctx.calendar.disaster(kab, d, d);
            set(&mut f, "ben_fase", Some(own.map_or(0.0, |x| x.fase.weight())));
            set(&mut f, "ben_hari", own.map(|x| x.hari));
            set(&mut f, "cuaca_hujan_7", ctx.weather.rain_7(kab, d));
            set(&mut f, "cuaca_hujan_anomali", ctx.weather.rain_anomaly(kab, d));
            set(&mut f, "cuaca_suhu_7", ctx.weather.temp_7(kab, d));
            set(&mut f, "cuaca_hujan_sentra", sentra[t]);

            // Road disruptions in the regency and, weighted, around it.
            set(&mut f, "log_gangguan", Some(ctx.graph.disruption_index(kab, d)));
            let around = ctx.graph.weights(kab, d, |k| {
                all_regencies.contains(k) || !ctx.graph.neighbours(k).is_empty()
            });
            set(
                &mut f,
                "log_gangguan_tetangga",
                Some(
                    around
                        .iter()
                        .map(|(k, w)| w * ctx.graph.disruption_index(k, d))
                        .sum(),
                ),
            );

            let affected = |k: &str| ctx.calendar.disaster(k, d, d).map_or(0.0, |x| x.fase.weight());
            set(
                &mut f,
                "ben_tetangga",
                Some(around.iter().map(|(k, w)| w * affected(k)).sum()),
            );

            // Neighbours with a price on `t` and a week before.
            let has_price = |k: &str| {
                index.get(k).is_some_and(|&j| {
                    j != s && log_price[j][t].is_some() && t >= 7 && log_price[j][t - 7].is_some()
                })
            };
            let nb: Vec<(usize, f64)> = ctx
                .graph
                .weights(kab, d, has_price)
                .into_iter()
                .filter_map(|(k, w)| Some((*index.get(k.as_str())?, w)))
                .collect();
            if !nb.is_empty() {
                let r7: f64 = nb
                    .iter()
                    .filter_map(|&(j, w)| Some(w * (log_price[j][t]? - log_price[j][t - 7]?)))
                    .sum();
                let level: f64 = nb.iter().filter_map(|&(j, w)| Some(w * log_price[j][t]?)).sum();
                set(&mut f, "tet_r7", Some(r7));
                set(&mut f, "tet_selisih", Some(p_t - level));
            }
            let known: Vec<(f64, f64)> = around
                .iter()
                .filter_map(|(k, w)| Some((*w, balance_asof(ctx.balances.get(k.as_str())?, d)?)))
                .collect();
            let known_w: f64 = known.iter().map(|(w, _)| w).sum();
            if known_w > 0.0 {
                set(
                    &mut f,
                    "tet_surplus",
                    Some(known.iter().map(|(w, v)| w * slog(*v)).sum::<f64>() / known_w),
                );
            }
            set(
                &mut f,
                "ner_surplus",
                own_balance.and_then(|b| balance_asof(b, d)).map(slog),
            );

            let from = t.saturating_sub(13);
            set(&mut f, "lap_selisih", mean((from..=t).filter_map(|i| gap[s][i])));
            set(&mut f, "lap_porsi", mean((from..=t).filter_map(|i| share[s][i])));
            for ((name, _), vals) in MACRO_FEATURES.iter().zip(&macro_vals) {
                set(&mut f, name, vals[t]);
            }
            rows.push(f);
            nb_rows.push(nb);
        }
        features.push(rows);
        neighbours.push(nb_rows);
    }
    CommodityPanel {
        regencies: series.iter().map(|s| s.regency.to_string()).collect(),
        start,
        n_days,
        log_price,
        age,
        features,
        neighbours,
        calendar,
        emergency,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ml_domain::context::RegionEdge;

    fn d(i: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 1).unwrap() + TimeDelta::days(i)
    }

    #[test]
    fn panel_features_are_causal_and_use_neighbours_balances_and_weather() {
        let edges: Vec<RegionEdge> = [("1171", "1108"), ("1108", "1171")]
            .iter()
            .map(|(a, b)| RegionEdge {
                asal: (*a).into(),
                tujuan: (*b).into(),
                jenis: "DARAT".into(),
                jarak_km: 20.0,
                jam_tempuh: 0.5,
            })
            .collect();
        let graph = RegionGraph::new(&edges, &[]);
        let weather = WeatherIndex::new(
            &(0..60)
                .map(|i| WeatherObs {
                    regency_code: "1171".into(),
                    date: d(i),
                    rainfall_mm: if i >= 50 { 30.0 } else { 2.0 },
                    temp_c: 27.0,
                    is_forecast: false,
                })
                .collect::<Vec<_>>(),
        );
        let balances = BTreeMap::from([
            ("1108".to_string(), vec![(d(0), 500.0)]),
            ("1171".to_string(), vec![(d(0), -200.0)]),
        ]);
        let macro_points = BTreeMap::new();
        let ctx = PanelContext {
            graph: &graph,
            weather: &weather,
            balances: &balances,
            macro_points: &macro_points,
            production_centres: &["1106"],
            calendar: &CalendarIndex::default(),
            commodity_codes: &[],
        };

        let a: Vec<f64> = (0..60).map(|i| (10_000.0 + 10.0 * i as f64).ln()).collect();
        let b: Vec<f64> = (0..60).map(|i| (11_000.0 + 50.0 * i as f64).ln()).collect();
        let zeros = vec![0.0; 60];
        let none = vec![None; 60];
        let series = [
            SeriesInput {
                regency: "1171",
                start: d(0),
                log_prices: &a,
                ages: &zeros,
                field_gap: &none,
                field_share: &zeros,
            },
            SeriesInput {
                regency: "1108",
                start: d(0),
                log_prices: &b,
                ages: &zeros,
                field_gap: &none,
                field_share: &zeros,
            },
        ];
        let p = build_commodity_panel(&series, &ctx);
        assert_eq!((p.n_days, p.regencies.len()), (60, 2));
        let f = |name: &str, t: usize| p.features[0][t][feature_index(name).unwrap()];
        assert!((f("tren_r7", 40) - (a[40] - a[33])).abs() < 1e-12);
        assert!(
            (f("tet_r7", 40) - (b[40] - b[33])).abs() < 1e-12,
            "1108 is the only neighbour"
        );
        assert!((f("ner_surplus", 40) - slog(-200.0)).abs() < 1e-12);
        assert!((f("tet_surplus", 40) - slog(500.0)).abs() < 1e-12);
        // Rain from day 50 is visible on day 52 at the earliest (t - 2).
        assert!((f("cuaca_hujan_7", 51) - 14.0).abs() < 1e-9);
        assert!(f("cuaca_hujan_7", 52) > 14.0);
        assert!(f("cuaca_hujan_anomali", 55) > 0.0);
        assert!(f("makro_ihk_makanan_mtm", 40).is_nan());
        assert!(f("tren_r30", 10).is_nan());
        assert_eq!(p.target(0, 40, 7), Some(a[47] - a[40]));
        assert_eq!(p.target(0, 55, 7), None, "beyond the series");
        assert_eq!(feature_group("tet_r7"), FactorGroup::Neighbours);
        assert_eq!(feature_group("tren_umur"), FactorGroup::Trend);
    }

    #[test]
    fn macro_features_are_per_indicator_released_and_fall_back_to_the_province() {
        use crate::macro_features::bps_macro_points;
        use ml_domain::indicators::MacroObservation;

        let obs = |kunci: &str, wilayah: &str, frek: &str, y: i32, m: u32, nilai: f64| MacroObservation {
            dataset: "bps".into(),
            kunci: kunci.into(),
            indikator: kunci.into(),
            wilayah_kode: wilayah.into(),
            periode: NaiveDate::from_ymd_opt(y, m, 1).unwrap(),
            frekuensi: frek.into(),
            nilai,
            satuan: "persen".into(),
        };
        let mut macro_points = bps_macro_points(&[
            obs("inflasi_yoy", "1171", "BULANAN", 2026, 8, 3.0),
            obs("inflasi_yoy", "11", "BULANAN", 2026, 8, 2.0),
            obs("tpt", "11", "TAHUNAN", 2025, 1, 5.5),
            obs("pertumbuhan_ekonomi", "1108", "TAHUNAN", 2025, 1, 4.1),
        ]);
        // The food CPI comes from another source and keeps its own (conservative) lag.
        macro_points.entry("11".into()).or_default().push(MacroPoint {
            domain: "BPS".into(),
            indicator: crate::macro_features::IHK_MAKANAN_MTM.into(),
            frequency: "BULANAN".into(),
            period_end: d(-1),
            release_date: None,
            value: 0.7,
        });
        let graph = RegionGraph::new(&[], &[]);
        let weather = WeatherIndex::default();
        let balances = BTreeMap::new();
        let ctx = PanelContext {
            graph: &graph,
            weather: &weather,
            balances: &balances,
            macro_points: &macro_points,
            production_centres: &[],
            calendar: &CalendarIndex::default(),
            commodity_codes: &[],
        };
        let prices: Vec<f64> = (0..60).map(|i| (10_000.0 + i as f64).ln()).collect();
        let zeros = vec![0.0; 60];
        let none = vec![None; 60];
        let input = |regency| SeriesInput {
            regency,
            start: d(0),
            log_prices: &prices,
            ages: &zeros,
            field_gap: &none,
            field_share: &zeros,
        };
        let p = build_commodity_panel(&[input("1171"), input("1108")], &ctx);
        let f = |s: usize, name: &str, t: i64| p.features[s][t as usize][feature_index(name).unwrap()];
        // August 2026 inflation is released on 5 September (day 4 of the panel), not before.
        assert!(f(0, "makro_inflasi_yoy", 3).is_nan());
        assert_eq!(f(0, "makro_inflasi_yoy", 4), 3.0, "own series of the IHK city");
        assert_eq!(
            f(1, "makro_inflasi_yoy", 4),
            2.0,
            "province for a regency without one"
        );
        assert_eq!(
            f(0, "makro_tpt", 0),
            5.5,
            "2025 unemployment is out since 15 January 2026"
        );
        // 2025 growth is released on 31 August 2026, before the panel starts; 1171 has no series of its own
        // and the province has none either.
        assert_eq!(f(1, "makro_pertumbuhan_ekonomi", 0), 4.1);
        assert!(f(0, "makro_pertumbuhan_ekonomi", 0).is_nan());
        // Indicators never mix: the food CPI is not read as inflation and keeps its 35-day lag (31 Aug + 35).
        assert!(f(0, "makro_ihk_makanan_mtm", 33).is_nan());
        assert_eq!(f(0, "makro_ihk_makanan_mtm", 34), 0.7);
        assert_eq!(f(0, "makro_inflasi_yoy", 34), 3.0);
        assert_eq!(feature_group("makro_tpt"), FactorGroup::Macro);
        assert_eq!(FEATURE_NAMES.len(), N_FEATURES);
        assert!(
            MACRO_FEATURES
                .iter()
                .all(|(name, _)| feature_index(name).is_some())
        );
    }
}

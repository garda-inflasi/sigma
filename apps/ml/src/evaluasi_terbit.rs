//! Accuracy of the forecasts as they are published (`ml evaluasi --terbit`), against holding the last price.
//!
//! Every week a cycle is replayed: its evidence (selection, ensemble weights, intervals, models) only uses prices up
//! to that week, and [`published_path`], the function live cycles publish with, makes the forecast. The daily origins
//! of the week share that evidence, so a model is at most six days older here than in production.
//!
//! Only real observations count. A cycle starts from the last real price, so an origin is a day with one; a target
//! day whose price was carried forward has no truth to compare with. What is left out is counted.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::{NaiveDate, TimeDelta};
use ml_data::registry_sync::display_code;
use ml_data::schemas::SilverPriceRow;
use ml_domain::constants::MAX_LABEL_STALE_DAYS;
use ml_domain::entities::QuantilePoint;
use ml_eval::published::{BLOCK_WEEKS, HORIZONS as SCORED_HORIZONS, REPLICATES, SEED, Scope, ScoredPoint};
use ml_features::macro_features::MacroPoint;
use ml_features::panel::{CommodityPanel, WeatherIndex};
use ml_features::region_graph::RegionGraph;
use ml_features::weather_features::WeatherObs;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::backtest::{EVENT_WINDOW_DAYS, FitCache, HORIZONS, ORIGINS_PER_FOLD};
use crate::fusion::{FusedSeries, build_fused_series};
use crate::pipeline::{
    Evidence, PipelineInput, commodity_panel, last_price_path, published_path, run_pipeline,
};
use crate::publish::MAX_CUTOFF_AGE_DAYS;

/// Threads of the replay; leaves room for the services on the same machine. Memory grows with every thread, so
/// `ML_EVALUASI_UTAS` lowers it where memory is short.
fn threads() -> usize {
    std::env::var("ML_EVALUASI_UTAS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(2, |n| n.get() * 2 / 3))
        .clamp(1, 8)
}

/// Points left out or worth knowing about, over all series.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Pairs the variant comparison scores although the target price was carried forward (up to three days).
    pub carried_target: usize,
    /// Pairs whose origin has no price of its own; no cycle starts there.
    pub carried_origin: usize,
    /// Scored pairs whose target price comes from the secondary official source, rescaled to the primary level.
    pub other_source: usize,
}

/// A forecast of the replay, kept to compare it with the real pipeline.
#[derive(Debug, Clone, PartialEq)]
struct ReplayedPath {
    last_price: f64,
    path: Vec<QuantilePoint>,
    /// Real prices on the target days, where there is one.
    actual: BTreeMap<usize, f64>,
}

type Replayed = BTreeMap<(String, String), ReplayedPath>;

#[derive(Debug, Clone, Default)]
struct CommodityResult {
    all: Scope,
    event: Scope,
    /// Scored pairs with origin and target from the primary source only.
    primary: Scope,
    counts: Counts,
    series: usize,
    champions: BTreeMap<&'static str, usize>,
    /// Audited day -> forecasts whose origin is that day's newest price.
    replayed: BTreeMap<NaiveDate, Replayed>,
}

#[derive(Debug, Clone, Default)]
pub struct PublishedEvaluation {
    per_commodity: BTreeMap<String, CommodityResult>,
}

fn observed(panel: &CommodityPanel, s: usize, t: usize) -> bool {
    panel.age[s].get(t).copied().flatten() == Some(0.0)
}

fn evaluate_commodity(
    input: &PipelineInput<'_>,
    panel: &CommodityPanel,
    series: &[&FusedSeries],
    first: usize,
    audited: &[NaiveDate],
) -> CommodityResult {
    let mut out = CommodityResult::default();
    let mut cache = FitCache::default();
    let mut scored = vec![false; series.len()];
    let from_primary = |s: usize, t: usize| {
        let f = series[s];
        f.official_days
            .get(&panel.date(t))
            .is_none_or(|(_, source)| *source == f.primary_source)
    };
    for (week, start) in (first..panel.n_days).step_by(ORIGINS_PER_FOLD).enumerate() {
        let day = panel.date(start);
        // The newest real price of every series as a cycle on this day would find it.
        let cutoffs: Vec<Option<usize>> = (0..series.len())
            .map(|s| {
                let oldest = start.saturating_sub(MAX_CUTOFF_AGE_DAYS as usize);
                (oldest..=start).rev().find(|&t| observed(panel, s, t))
            })
            .collect();
        let Some(anchor) = cutoffs.iter().flatten().max().copied() else {
            continue;
        };
        let publishable: Vec<usize> = (0..series.len()).filter(|&s| cutoffs[s].is_some()).collect();
        let evidence = Evidence::at(panel, &publishable, anchor, &input.options, &mut cache);
        if audited.contains(&day) {
            let paths = publishable
                .iter()
                .filter_map(|&s| {
                    let o = cutoffs[s]?;
                    let p = published_path(panel, &evidence, s, o, &input.options)?;
                    let price = |t: usize| panel.log_price[s].get(t).copied().flatten().map(f64::exp);
                    let actual = HORIZONS
                        .iter()
                        .filter(|&&h| observed(panel, s, o + h))
                        .filter_map(|&h| Some((h, price(o + h)?)))
                        .collect();
                    let f = &series[s].series;
                    let replayed = ReplayedPath {
                        last_price: price(o)?,
                        path: p.path,
                        actual,
                    };
                    Some(((f.commodity_code.clone(), f.regency_code.clone()), replayed))
                })
                .collect();
            out.replayed.insert(day, paths);
        }
        for &s in &publishable {
            for o in start..(start + ORIGINS_PER_FOLD).min(panel.n_days) {
                // A target may be stale by up to three days for the variants; here only a real price counts.
                let targets: Vec<usize> = HORIZONS
                    .iter()
                    .copied()
                    .filter(|&h| panel.target(s, o, h).is_some())
                    .collect();
                if targets.is_empty() {
                    continue;
                }
                if !observed(panel, s, o) {
                    out.counts.carried_origin += targets.len();
                    continue;
                }
                let real: Vec<usize> = targets
                    .iter()
                    .copied()
                    .filter(|&h| observed(panel, s, o + h))
                    .collect();
                out.counts.carried_target += targets.len() - real.len();
                if real.is_empty() {
                    continue;
                }
                let (Some(p), Some(last)) = (
                    published_path(panel, &evidence, s, o, &input.options),
                    last_price_path(panel, &evidence, s, o),
                ) else {
                    continue;
                };
                *out.champions.entry(p.champion.family().as_str()).or_default() += 1;
                scored[s] = true;
                for h in real {
                    let Some(actual) = panel.log_price[s][o + h].map(f64::exp) else {
                        continue;
                    };
                    let (m, l) = (&p.path[h - 1], &last[h - 1]);
                    let point = ScoredPoint {
                        h: h as u32,
                        week,
                        actual,
                        model: m.p50,
                        model_lo: m.p10,
                        model_hi: m.p90,
                        last: l.p50,
                        last_lo: l.p10,
                        last_hi: l.p90,
                    };
                    out.all.add(&point);
                    if panel.calendar[s].near_big_day(panel.date(o + h), EVENT_WINDOW_DAYS) {
                        out.event.add(&point);
                    }
                    if from_primary(s, o) && from_primary(s, o + h) {
                        out.primary.add(&point);
                    } else {
                        out.counts.other_source += 1;
                    }
                }
            }
        }
    }
    out.series = scored.iter().filter(|s| **s).count();
    out
}

/// Replay the published configuration over the history from `from` on. `audited` days are kept for [`audit`].
pub fn evaluate(input: &PipelineInput<'_>, from: NaiveDate, audited: &[NaiveDate]) -> PublishedEvaluation {
    let graph = RegionGraph::new(&input.context.edges, &input.context.disruptions);
    let mut by_commodity: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in input.fused.iter().enumerate() {
        by_commodity
            .entry(f.series.commodity_code.as_str())
            .or_default()
            .push(i);
    }
    // The largest commodities first, so that no thread is left with one at the end.
    let mut jobs: Vec<(&str, Vec<usize>)> = by_commodity.into_iter().collect();
    jobs.sort_by_key(|(_, m)| std::cmp::Reverse(m.len()));
    let next = AtomicUsize::new(0);
    let done: Mutex<PublishedEvaluation> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..threads() {
            scope.spawn(|| {
                while let Some((kode, members)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let panel = commodity_panel(input, &graph, kode, members);
                    let first = (from - panel.start).num_days().max(1) as usize;
                    let series: Vec<&FusedSeries> = members.iter().map(|&i| &input.fused[i]).collect();
                    let result = evaluate_commodity(input, &panel, &series, first, audited);
                    if let Ok(mut d) = done.lock() {
                        d.per_commodity.insert((*kode).to_string(), result);
                    }
                    eprintln!("selesai: {kode} ({} seri)", members.len());
                }
            });
        }
    });
    done.into_inner().unwrap_or_default()
}

/// One stored row: a scope (all commodities or one, all days or big days) at one horizon (0 = the three together).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Code of the master table; `None` for all commodities together.
    pub komoditas_kode: Option<String>,
    pub hari_besar: bool,
    pub horizon: u32,
    pub n_titik: usize,
    pub n_minggu: usize,
    pub ukuran: Value,
}

fn round(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn row(scope: &Scope, kode: Option<&str>, hari_besar: bool, horizon: Option<u32>) -> Option<Row> {
    let (n_titik, ukuran) = scope.json(horizon, kode.is_some())?;
    Some(Row {
        komoditas_kode: kode.map(str::to_string),
        hari_besar,
        horizon: horizon.unwrap_or(0),
        n_titik,
        n_minggu: scope.weeks(horizon),
        ukuran,
    })
}

impl PublishedEvaluation {
    pub fn rows(&self) -> Vec<Row> {
        let (mut all, mut event) = (Scope::default(), Scope::default());
        for r in self.per_commodity.values() {
            all.merge(&r.all);
            event.merge(&r.event);
        }
        let mut scopes: Vec<(Option<&str>, bool, &Scope)> = vec![(None, false, &all), (None, true, &event)];
        for (kode, r) in &self.per_commodity {
            scopes.push((Some(display_code(kode)), false, &r.all));
            scopes.push((Some(display_code(kode)), true, &r.event));
        }
        let horizons: Vec<Option<u32>> = std::iter::once(None)
            .chain(SCORED_HORIZONS.into_iter().map(Some))
            .collect();
        scopes
            .iter()
            .flat_map(|(kode, big, scope)| horizons.iter().filter_map(|&h| row(scope, *kode, *big, h)))
            .collect()
    }

    pub fn counts(&self) -> Counts {
        self.per_commodity.values().fold(Counts::default(), |mut a, r| {
            a.carried_target += r.counts.carried_target;
            a.carried_origin += r.counts.carried_origin;
            a.other_source += r.counts.other_source;
            a
        })
    }

    pub fn series(&self) -> usize {
        self.per_commodity.values().map(|r| r.series).sum()
    }

    /// Facts that belong to the whole evaluation rather than to one scope.
    pub fn summary(&self) -> Value {
        let mut champions: BTreeMap<&str, usize> = BTreeMap::new();
        let mut primary = Scope::default();
        for r in self.per_commodity.values() {
            for (k, n) in &r.champions {
                *champions.entry(k).or_default() += n;
            }
            primary.merge(&r.primary);
        }
        let c = self.counts();
        json!({
            "dikeluarkan": { "target_terusan": c.carried_target, "asal_terusan": c.carried_origin },
            "target_sumber_kedua": c.other_source,
            "hanya_sumber_utama": primary.balanced().map(|p| json!({
                "n": p.n, "mape": round(p.model.mape), "mape_harga_terakhir": round(p.last_price.mape),
                "cakupan_80_pct": round(p.model.coverage),
            })),
            "model_terbit": champions,
            "bootstrap": {
                "metode": "moving block bootstrap menurut minggu titik asal, semua deret sekaligus",
                "blok_minggu": BLOCK_WEEKS, "ulangan": REPLICATES, "seed": SEED,
            },
            "target_rentang_pct": 80,
            "batas_target_varian_hari": MAX_LABEL_STALE_DAYS,
        })
    }
}

/// Difference between one replayed forecast and the pipeline's on cut-off data.
#[derive(Debug, Clone)]
struct Gap {
    day: NaiveDate,
    kode: String,
    h: usize,
    /// Largest difference of P10, P50 and P90, each relative to its last price.
    pct: f64,
    /// Difference of the last price itself.
    level_pct: f64,
    /// Error of the replayed and of the pipeline's P50, where the target has a real price.
    errors: Option<(f64, f64)>,
}

/// What a cycle builds its input from, before anything is derived from it.
#[derive(Debug, Clone, Copy)]
pub struct RawInputs<'a> {
    pub prices: &'a [SilverPriceRow],
    pub weather: &'a [WeatherObs],
    pub history_days: i64,
}

/// Run the real pipeline on data cut off at each audited day and compare its forecasts with the replay's. Any use of
/// later data, and any difference between scoring and publishing, shows up as a difference here.
pub fn audit(
    input: &PipelineInput<'_>,
    raw: &RawInputs<'_>,
    evaluation: &PublishedEvaluation,
    days: &[NaiveDate],
) -> Value {
    let next = AtomicUsize::new(0);
    let found: Mutex<Vec<Gap>> = Mutex::default();
    let unmatched = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads() {
            scope.spawn(|| {
                while let Some(&day) = days.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let known: Vec<SilverPriceRow> =
                        raw.prices.iter().filter(|r| r.periode <= day).cloned().collect();
                    // The replay reads one fixed history; start both on the same day.
                    let history = raw.history_days - (input.cycle_date - day).num_days();
                    let fused = build_fused_series(&known, day, history);
                    let weather: Vec<WeatherObs> =
                        raw.weather.iter().filter(|w| w.date <= day).cloned().collect();
                    let macro_points: BTreeMap<String, Vec<MacroPoint>> = input
                        .macro_points
                        .iter()
                        .map(|(region, points)| {
                            let out = points.iter().filter(|p| p.effective_release_date() <= day);
                            (region.clone(), out.cloned().collect())
                        })
                        .collect();
                    let live = run_pipeline(&PipelineInput {
                        fused: &fused.series,
                        weather: &WeatherIndex::new(&weather),
                        macro_points: &macro_points,
                        cycle_date: day,
                        ..*input
                    });
                    for p in &live.published {
                        let f = &p.forecast;
                        let key = (f.commodity_code.clone(), f.regency_code.clone());
                        let replayed = evaluation
                            .per_commodity
                            .get(&f.commodity_code)
                            .and_then(|c| c.replayed.get(&day)?.get(&key));
                        let Some(r) = replayed else {
                            unmatched.fetch_add(1, Ordering::Relaxed);
                            continue;
                        };
                        let Ok(mut out) = found.lock() else { continue };
                        for h in HORIZONS {
                            let (a, b) = (&r.path[h - 1], &f.detail.path[h - 1]);
                            // Both as a change from their own last price: a level set by a later price ratio between
                            // two sources moves the price and its forecast alike.
                            let change = |v: f64, last: f64| v / last;
                            let pct = if a.target_date == b.target_date {
                                [(a.p10, b.p10), (a.p50, b.p50), (a.p90, b.p90)]
                                    .iter()
                                    .map(|(x, y)| {
                                        (change(*x, r.last_price) / change(*y, f.latest_price) - 1.0).abs()
                                            * 100.0
                                    })
                                    .fold(0.0, f64::max)
                            } else {
                                // Another origin counts as a full difference.
                                100.0
                            };
                            let errors = r.actual.get(&h).map(|actual| {
                                let ape = |v: f64| (v - actual).abs() / actual * 100.0;
                                (ape(a.p50), ape(b.p50 / f.latest_price * r.last_price))
                            });
                            out.push(Gap {
                                day,
                                kode: format!("{}/{}", f.commodity_code, f.regency_code),
                                h,
                                pct,
                                level_pct: (r.last_price / f.latest_price - 1.0).abs() * 100.0,
                                errors,
                            });
                        }
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_default();
    found.sort_by(|a, b| b.pct.total_cmp(&a.pct));
    let n = found.len();
    let mean = |v: Vec<f64>| (!v.is_empty()).then(|| round(v.iter().sum::<f64>() / v.len() as f64));
    json!({
        "hari": days,
        "n_dibandingkan": n,
        "tanpa_pasangan": unmatched.into_inner(),
        "sama_persis": found.iter().filter(|f| f.pct < 1e-6 && f.level_pct < 1e-6).count(),
        "beda_lebih_0_1_pct": found.iter().filter(|f| f.pct > 0.1).count(),
        "beda_lebih_1_pct": found.iter().filter(|f| f.pct > 1.0).count(),
        "rata_rata_beda_pct": mean(found.iter().map(|f| f.pct).collect()),
        "n_dinilai": found.iter().filter(|f| f.errors.is_some()).count(),
        "mape_replay": mean(found.iter().filter_map(|f| Some(f.errors?.0)).collect()),
        "mape_data_terpotong": mean(found.iter().filter_map(|f| Some(f.errors?.1)).collect()),
        "terbesar": found
            .iter()
            .take(8)
            .map(|f| json!([f.day, f.kode, f.h, round(f.pct), round(f.level_pct)]))
            .collect::<Vec<_>>(),
    })
}

/// Evenly spread days on which the replay starts a week, away from both ends.
pub fn audit_days(from: NaiveDate, to: NaiveDate, n: usize) -> Vec<NaiveDate> {
    let weeks = (to - from).num_days() / ORIGINS_PER_FOLD as i64;
    (1..=n as i64)
        .map(|i| from + TimeDelta::days(weeks * i / (n as i64 + 1) * ORIGINS_PER_FOLD as i64))
        .collect()
}

/// A finished evaluation with the facts needed to repeat it.
#[derive(Debug, Clone)]
pub struct Record {
    pub versi_kode: String,
    pub konfigurasi: Value,
    pub data_mulai: NaiveDate,
    pub uji_mulai: NaiveDate,
    pub uji_selesai: NaiveDate,
    pub kalender_versi: Option<i64>,
    pub kalender_hash: Option<String>,
    pub jumlah_seri: usize,
    pub rincian: Value,
    pub durasi_ms: u64,
    pub rows: Vec<Row>,
}

impl Record {
    /// Scored points over all commodities, days and horizons; 0 when a horizon has none.
    pub fn points(&self) -> usize {
        self.rows
            .iter()
            .find(|r| r.komoditas_kode.is_none() && !r.hari_besar && r.horizon == 0)
            .map_or(0, |r| r.n_titik)
    }

    pub fn json(&self) -> Value {
        json!({
            "versi_kode": self.versi_kode, "konfigurasi": self.konfigurasi, "data_mulai": self.data_mulai,
            "uji_mulai": self.uji_mulai, "uji_selesai": self.uji_selesai,
            "kalender": { "versi": self.kalender_versi, "hash": self.kalender_hash },
            "jumlah_seri": self.jumlah_seri, "jumlah_titik": self.points(), "rincian": self.rincian,
            "durasi_ms": self.durasi_ms,
            "ukuran": self.rows.iter().map(|r| json!({
                "komoditas_kode": r.komoditas_kode, "lingkup_hari": r.lingkup_hari(), "horizon_hari": r.horizon,
                "n_titik": r.n_titik, "n_minggu": r.n_minggu, "ukuran": r.ukuran,
            })).collect::<Vec<_>>(),
        })
    }
}

impl Row {
    fn lingkup_hari(&self) -> &'static str {
        if self.hari_besar { "HARI_BESAR" } else { "SEMUA" }
    }
}

/// Add an evaluation next to the earlier ones, all or nothing. An evaluation without points is refused, so the page
/// keeps showing the last valid one.
pub async fn store(pool: &PgPool, r: &Record) -> Result<i64, String> {
    let points = r.points();
    if points == 0 {
        return Err("evaluasi tanpa titik uji di semua horizon; hasil tidak disimpan".into());
    }
    let int = |n: usize| i32::try_from(n).map_err(|e| e.to_string());
    let fail = |e: sqlx::Error| format!("gagal menyimpan evaluasi: {e}");
    let mut tx = pool.begin().await.map_err(fail)?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO ml_evaluasi_model
             (versi_kode, konfigurasi, data_mulai, uji_mulai, uji_selesai, kalender_versi, kalender_hash,
              jumlah_seri, jumlah_titik, rincian, durasi_ms)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) RETURNING id",
    )
    .bind(&r.versi_kode)
    .bind(&r.konfigurasi)
    .bind(r.data_mulai)
    .bind(r.uji_mulai)
    .bind(r.uji_selesai)
    .bind(r.kalender_versi)
    .bind(&r.kalender_hash)
    .bind(int(r.jumlah_seri)?)
    .bind(int(points)?)
    .bind(&r.rincian)
    .bind(i64::try_from(r.durasi_ms).unwrap_or(i64::MAX))
    .fetch_one(&mut *tx)
    .await
    .map_err(fail)?;
    for row in &r.rows {
        sqlx::query(
            "INSERT INTO ml_evaluasi_model_ukuran
                 (evaluasi_id, komoditas_kode, lingkup_hari, horizon_hari, n_titik, n_minggu, ukuran)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(row.komoditas_kode.as_deref().unwrap_or(""))
        .bind(row.lingkup_hari())
        .bind(int(row.horizon as usize)?)
        .bind(int(row.n_titik)?)
        .bind(int(row.n_minggu)?)
        .bind(&row.ukuran)
        .execute(&mut *tx)
        .await
        .map_err(fail)?;
    }
    tx.commit().await.map_err(fail)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use ml_domain::context::{RegionContext, RegionEdge};
    use ml_features::calendar_index::CalendarIndex;

    use crate::backtest::ModelOptions;

    const REGENCIES: [&str; 4] = ["1171", "1106", "1108", "1174"];

    fn last_day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    /// One official source, no price on Saturdays and Sundays.
    fn rows(n: i64) -> Vec<SilverPriceRow> {
        use chrono::{Datelike, Weekday};
        let mut seed = 11_u64;
        let mut out = Vec::new();
        for (k, kab) in REGENCIES.iter().enumerate() {
            let mut level = 0.0;
            for d in 0..n {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                level += ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.04;
                let day = last_day() - TimeDelta::days(n - 1 - d);
                if matches!(day.weekday(), Weekday::Sat | Weekday::Sun) {
                    continue;
                }
                out.push(SilverPriceRow {
                    kunci_seri: format!("{kab}:{d}"),
                    sumber: "PIHPS".into(),
                    komoditas_kode: "CBM-KRT".into(),
                    kabupaten_kode: (*kab).into(),
                    periode: day,
                    nilai: 30_000.0 * (1.0 + 0.05 * k as f64) * f64::exp(level),
                    satuan: "Rp/kg".into(),
                    weight: 1.0,
                    crawled_at: Utc::now(),
                });
            }
        }
        out
    }

    fn with_input<T>(rows: &[SilverPriceRow], n: i64, f: impl FnOnce(&PipelineInput<'_>) -> T) -> T {
        let fused = build_fused_series(rows, last_day(), n);
        let edges = [
            ("1171", "1106"),
            ("1106", "1171"),
            ("1171", "1108"),
            ("1108", "1174"),
            ("1174", "1108"),
        ]
        .iter()
        .map(|(a, b)| RegionEdge {
            asal: (*a).into(),
            tujuan: (*b).into(),
            jenis: "DARAT".into(),
            jarak_km: 60.0,
            jam_tempuh: 1.5,
        })
        .collect();
        f(&PipelineInput {
            fused: &fused.series,
            context: &RegionContext {
                edges,
                ..RegionContext::default()
            },
            weather: &WeatherIndex::default(),
            macro_points: &BTreeMap::new(),
            calendar: &CalendarIndex::default(),
            cycle_date: last_day(),
            cycle_id: "UJI",
            trained_at: Utc::now(),
            options: ModelOptions::terpilih(),
        })
    }

    const N: i64 = 260;

    fn from() -> NaiveDate {
        last_day() - TimeDelta::days(70)
    }

    /// Equality and leakage at once: the pipeline sees no price after the day, the replay's panel holds all of them.
    #[test]
    fn the_replay_scores_exactly_what_the_pipeline_publishes() {
        let rows = rows(N);
        let days = audit_days(from(), last_day(), 3);
        with_input(&rows, N, |input| {
            let e = evaluate(input, from(), &days);
            let a = audit(
                input,
                &RawInputs {
                    prices: &rows,
                    weather: &[],
                    history_days: N,
                },
                &e,
                &days,
            );
            assert_eq!(a["n_dibandingkan"], 3 * 4 * 3, "{a}");
            assert_eq!(a["sama_persis"], a["n_dibandingkan"], "{a}");
            assert_eq!(a["tanpa_pasangan"], 0);
        });
    }

    #[test]
    fn later_prices_do_not_change_an_earlier_forecast() {
        let base = rows(N);
        let day = audit_days(from(), last_day(), 1)[0];
        let mut later = base.clone();
        for r in later.iter_mut().filter(|r| r.periode > day) {
            r.nilai *= 1.5;
        }
        let path = |rows: &[SilverPriceRow]| {
            with_input(rows, N, |input| {
                let e = evaluate(input, from(), &[day]);
                let replayed = &e.per_commodity["CBM-KRT"].replayed[&day];
                replayed
                    .iter()
                    .map(|(k, r)| (k.clone(), r.path.clone()))
                    .collect::<BTreeMap<_, _>>()
            })
        };
        assert_eq!(path(&base), path(&later));
    }

    #[test]
    fn carried_prices_are_neither_origin_nor_truth() {
        let rows = rows(N);
        with_input(&rows, N, |input| {
            let e = evaluate(input, from(), &[]);
            let c = e.counts();
            assert!(c.carried_origin > 0 && c.carried_target > 0, "{c:?}");
            assert_eq!(c.other_source, 0);
            // Friday + 30 days is a Sunday; the scored pairs all join two weekdays.
            let r = e.rows();
            let find = |kode: Option<&str>, h: u32| {
                r.iter()
                    .find(|x| x.komoditas_kode.as_deref() == kode && x.horizon == h && !x.hari_besar)
                    .unwrap()
            };
            let all = find(None, 0);
            assert_eq!(
                all.n_titik,
                [7, 14, 30].map(|h| find(None, h).n_titik).iter().sum::<usize>()
            );
            assert!(
                all.ukuran["model"]["mae_rp"].is_null(),
                "tanpa rupiah lintas komoditas"
            );
            assert_eq!(all.ukuran["dasar_rasio"], "MAPE");
            assert!(all.ukuran["ik95"].is_null() && all.ukuran["ik95_alasan"].is_string());
            let own = find(Some(display_code("CBM-KRT")), 7);
            assert!(own.ukuran["model"]["mae_rp"].as_f64().unwrap() > 0.0);
            assert_eq!(own.ukuran["dasar_rasio"], "MAE");
            assert!(
                r.iter().all(|x| !x.hari_besar),
                "kalender kosong: tidak ada baris hari besar"
            );
        });
    }
}

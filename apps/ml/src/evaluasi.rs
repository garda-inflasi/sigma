//! Read-only evaluation of model variants over the whole price history (`ml evaluasi`).
//!
//! A cycle only backtests the last ~58 days, so days around the big holidays are usually never scored. This tool
//! replays the weekly model selection over months of history on the same origins for every variant and splits the
//! errors into **event window** targets (7 days either side of 1 Ramadan, Idulfitri and Iduladha) and ordinary
//! days.
//!
//! For every week the pooled models are fitted on targets observed by the first origin of the week, the champion of
//! each series is chosen by the production rule ([`select`]) from the 84 origins whose targets were known by then,
//! and the seven daily origins of the week are scored. Nothing is written to the database or the bucket.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use ml_data::artifact_store::S3ObjectStore;
use ml_data::calendar::{CalendarScope, load_calendar};
use ml_data::indikator_makro::load_bps_indicators;
use ml_data::raw_discovery::RawLocation;
use ml_data::raw_reader::filter_and_dedup_raw_prices;
use ml_data::region_context::load_region_context;
use ml_data::time_utils::to_wib_date;
use ml_domain::constants::INFERENCE_Z_80;
use ml_features::calendar_index::CalendarIndex;
use ml_features::macro_features::bps_macro_points;
use ml_features::panel::{CommodityPanel, WeatherIndex};
use ml_features::region_graph::RegionGraph;
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;

use crate::backtest::{
    BLENDED, Candidate, DisasterTreatment, EVENT_WINDOW_DAYS, EvalPoint, HORIZONS, LocalPaths, ModelOptions,
    N_FOLDS, ORIGINS_PER_FOLD, PooledFit, blend, commodity_ratios, fit_pooled, local_paths_at, select,
};
use crate::config::MlConfig;
use crate::evaluasi_terbit::{self, RawInputs, Record, audit_days};
use crate::fusion::build_fused_series;
use crate::macro_ihk::macro_points_from_records;
use crate::pipeline::{PipelineInput, commodity_panel};
use crate::publish::{band_widths, change_band, error_sigma, sigma_path};
use crate::series::build_weather_history;
use crate::worker::{load_live_inputs, load_macro_records};

/// Origins a selection looks back on, as in a cycle: twelve folds of seven days.
const SELECTION_ORIGINS: usize = N_FOLDS * ORIGINS_PER_FOLD;
const THREADS: usize = 4;

#[derive(Debug, Clone)]
pub struct EvalArgs {
    pub history_days: i64,
    /// First origin that is scored.
    pub mulai: NaiveDate,
    /// Prefixes of the variants to run; empty runs all of them.
    pub varian: Vec<String>,
    /// Score the published configuration instead of the variants (see [`crate::evaluasi_terbit`]).
    pub terbit: bool,
    /// Days on which the replay is compared with the real pipeline on cut-off data.
    pub audit: usize,
    /// Store the evaluation of the published configuration. Nothing is written otherwise.
    pub simpan: bool,
}

/// One way of training the models.
#[derive(Debug, Clone)]
pub struct Variant {
    pub nama: &'static str,
    pub opts: ModelOptions,
}

/// (a) today's training; (b) a long history with recency weights; (c) with the calendar of the target day; (d) with
/// each disaster treatment on top of (c), and on top of (a) alone.
pub fn variants() -> Vec<Variant> {
    let a = ModelOptions::default();
    let b = ModelOptions::terpilih();
    let c = ModelOptions {
        target_calendar: true,
        ..b
    };
    let v = |nama, opts| Variant { nama, opts };
    vec![
        v("a_sekarang", a),
        v("b_riwayat_panjang", b),
        v(
            "b0_tanpa_bobot_peristiwa",
            ModelOptions {
                event_weight: 1.0,
                ..b
            },
        ),
        v(
            "b2_bencana_bobot",
            ModelOptions {
                disaster: DisasterTreatment::BobotRendah,
                ..b
            },
        ),
        v(
            "b3_bencana_fitur",
            ModelOptions {
                disaster: DisasterTreatment::Fitur,
                ..b
            },
        ),
        v("c_kalender_target", c),
        v(
            "d_bencana_fitur",
            ModelOptions {
                disaster: DisasterTreatment::Fitur,
                ..c
            },
        ),
        v(
            "d_bencana_bobot",
            ModelOptions {
                disaster: DisasterTreatment::BobotRendah,
                ..c
            },
        ),
        v(
            "e_kalender_saja",
            ModelOptions {
                target_calendar: true,
                ..a
            },
        ),
    ]
}

/// Sum of absolute percentage errors, interval hits and points.
#[derive(Debug, Clone, Copy, Default)]
struct Acc {
    ape: f64,
    hit: usize,
    /// Interval score of the 80% interval, in % of the price: its width plus ten times any miss.
    skor: f64,
    n: usize,
}

impl Acc {
    fn add(&mut self, ape: f64, (hit, skor): (bool, f64)) {
        self.ape += ape;
        self.hit += usize::from(hit);
        self.skor += skor;
        self.n += 1;
    }

    fn merge(&mut self, o: &Self) {
        self.ape += o.ape;
        self.hit += o.hit;
        self.skor += o.skor;
        self.n += o.n;
    }

    fn mape(&self) -> f64 {
        self.ape / self.n.max(1) as f64
    }
}

/// Errors per horizon, on all targets and on event-window targets.
#[derive(Debug, Clone, Default)]
struct Split {
    all: BTreeMap<usize, Acc>,
    event: BTreeMap<usize, Acc>,
}

impl Split {
    fn add(&mut self, h: usize, event: bool, ape: f64, hit: (bool, f64)) {
        self.all.entry(h).or_default().add(ape, hit);
        if event {
            self.event.entry(h).or_default().add(ape, hit);
        }
    }

    fn merge(&mut self, o: &Self) {
        for (h, a) in &o.all {
            self.all.entry(*h).or_default().merge(a);
        }
        for (h, a) in &o.event {
            self.event.entry(*h).or_default().merge(a);
        }
    }

    /// Horizon-balanced MAPE, per horizon MAPE, coverage and points.
    fn json(part: &BTreeMap<usize, Acc>) -> Value {
        let k = part.len().max(1) as f64;
        let n: usize = part.values().map(|a| a.n).sum();
        let hit: usize = part.values().map(|a| a.hit).sum();
        json!({
            "mape": round(part.values().map(Acc::mape).sum::<f64>() / k),
            "per_h": part.iter().map(|(h, a)| (h.to_string(), json!(round(a.mape())))).collect::<serde_json::Map<_, _>>(),
            "cakupan_80_pct": round(hit as f64 / n.max(1) as f64 * 100.0),
            "skor_rentang": round(part.values().map(|a| a.skor / a.n.max(1) as f64).sum::<f64>() / k),
            "n": n,
        })
    }

    fn balanced(part: &BTreeMap<usize, Acc>) -> f64 {
        part.values().map(Acc::mape).sum::<f64>() / part.len().max(1) as f64
    }
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// What one variant did over all series.
#[derive(Debug, Clone, Default)]
struct VariantScore {
    system: Split,
    baseline: Split,
    per_candidate: BTreeMap<Candidate, Split>,
    champions: BTreeMap<Candidate, usize>,
    /// Series × (system MAPE, baseline MAPE) on all targets and on event targets.
    series: Vec<(f64, f64, f64, f64)>,
    fit_ms: u128,
    /// System and baseline per commodity.
    per_commodity: BTreeMap<String, (Split, Split)>,
}

impl VariantScore {
    fn merge(&mut self, o: Self) {
        self.system.merge(&o.system);
        self.baseline.merge(&o.baseline);
        for (c, s) in &o.per_candidate {
            self.per_candidate.entry(*c).or_default().merge(s);
        }
        for (c, n) in &o.champions {
            *self.champions.entry(*c).or_default() += n;
        }
        self.series.extend(o.series);
        self.fit_ms += o.fit_ms;
        self.per_commodity.extend(o.per_commodity);
    }

    fn json(&self) -> Value {
        type Pick = fn(&(f64, f64, f64, f64)) -> (f64, f64);
        let menang = |f: Pick| {
            self.series
                .iter()
                .filter(|s| {
                    let (a, b) = f(s);
                    a < b - 1e-9
                })
                .count()
        };
        let total: usize = self.champions.values().sum();
        let non_baseline: usize = self
            .champions
            .iter()
            .filter(|(c, _)| !c.is_baseline())
            .map(|(_, n)| n)
            .sum();
        json!({
            "sistem": { "semua": Split::json(&self.system.all), "peristiwa": Split::json(&self.system.event) },
            "baseline": { "semua": Split::json(&self.baseline.all), "peristiwa": Split::json(&self.baseline.event) },
            "seri": self.series.len(),
            "seri_mengalahkan_baseline": menang(|s| (s.0, s.1)),
            "seri_mengalahkan_baseline_peristiwa": menang(|s| (s.2, s.3)),
            "pemilihan_non_baseline_pct": round(non_baseline as f64 / total.max(1) as f64 * 100.0),
            "pemenang": self.champions.iter().map(|(c, n)| (c.family().as_str().to_string(), json!(n))).collect::<serde_json::Map<_, _>>(),
            "kandidat": self.per_candidate.iter().map(|(c, s)| (c.family().as_str().to_string(), json!({
                "semua": round(Split::balanced(&s.all)), "peristiwa": round(Split::balanced(&s.event)),
            }))).collect::<serde_json::Map<_, _>>(),
            "komoditas": self.per_commodity.iter().map(|(k, (s, b))| (k.clone(), json!({
                "sistem": [round(Split::balanced(&s.all)), round(Split::balanced(&s.event))],
                "baseline": [round(Split::balanced(&b.all)), round(Split::balanced(&b.event))],
            }))).collect::<serde_json::Map<_, _>>(),
            "waktu_latih_ms": u64::try_from(self.fit_ms).unwrap_or(u64::MAX),
        })
    }
}

type Key = (usize, usize, usize);

/// Local paths per (series, origin); the same for every variant with the same calendar option.
fn local_table(panel: &CommodityPanel, from: usize, calendar: bool) -> BTreeMap<(usize, usize), LocalPaths> {
    let mut out = BTreeMap::new();
    for s in 0..panel.regencies.len() {
        for o in from..panel.n_days {
            if panel.log_price[s][o].is_some() && HORIZONS.iter().any(|&h| panel.target(s, o, h).is_some()) {
                out.insert((s, o), local_paths_at(panel, s, o, calendar));
            }
        }
    }
    out
}

fn evaluate_commodity(
    panel: &CommodityPanel,
    local: &BTreeMap<(usize, usize), LocalPaths>,
    warmup: usize,
    first: usize,
    opts: &ModelOptions,
) -> VariantScore {
    let mut out = VariantScore::default();
    // Predictions of every candidate, weekly refits.
    let mut preds: BTreeMap<Candidate, BTreeMap<Key, EvalPoint>> = BTreeMap::new();
    let mut ridge: BTreeMap<Key, EvalPoint> = BTreeMap::new();
    for h in HORIZONS {
        let mut week = warmup;
        while week + h < panel.n_days {
            let started = Instant::now();
            let fit: Option<PooledFit> = fit_pooled(panel, h, week, false, opts);
            out.fit_ms += started.elapsed().as_millis();
            for o in week..(week + ORIGINS_PER_FOLD).min(panel.n_days) {
                for s in 0..panel.regencies.len() {
                    let (Some(lp), Some(y)) = (panel.log_price[s][o], panel.target(s, o, h)) else {
                        continue;
                    };
                    let point = |pred_log: f64| EvalPoint {
                        h,
                        fold: 0,
                        origin: o,
                        pred_log,
                        actual_log: lp + y,
                    };
                    let mut push = |c: Candidate, v: f64| {
                        preds.entry(c).or_default().insert((s, h, o), point(v));
                    };
                    if let Some(l) = local.get(&(s, o)) {
                        for c in [
                            Candidate::Naive,
                            Candidate::SeasonalNaive,
                            Candidate::HoltWinters,
                            Candidate::Sarimax,
                        ] {
                            if let Some(v) = l.path(c).and_then(|p| p.get(h - 1).copied()) {
                                push(c, v);
                            }
                        }
                    }
                    let Some(fit) = &fit else { continue };
                    if let Some(v) = fit.gbdt_pred(panel, s, o) {
                        push(Candidate::Gbdt, lp + v);
                    }
                    if let Some(v) = fit.sar_pred(panel, s, o) {
                        push(Candidate::SpatialSar, lp + v);
                    }
                    if let Some(v) = fit.ridge_pred(panel, s, o) {
                        ridge.insert((s, h, o), point(lp + v));
                    }
                }
            }
            week += ORIGINS_PER_FOLD;
        }
    }
    // Ridge + Holt-Winters, weighted by their errors on targets already known at the origin.
    let mut ensemble = BTreeMap::new();
    if let Some(hw) = preds.get(&Candidate::HoltWinters) {
        for (&(s, h, o), r) in &ridge {
            let Some(w) = hw.get(&(s, h, o)) else { continue };
            let (mut er, mut ew, mut n) = (0.0, 0.0, 0usize);
            let range = (s, h, o.saturating_sub(h + SELECTION_ORIGINS))..=(s, h, o.saturating_sub(h));
            for (k, a) in ridge.range(range) {
                if let Some(b) = hw.get(k) {
                    er += (a.pred_log - a.actual_log).abs();
                    ew += (b.pred_log - b.actual_log).abs();
                    n += 1;
                }
            }
            let wr = if n == 0 {
                0.5
            } else {
                ew.max(1e-9) / (er + ew).max(2e-9)
            };
            let pred_log = wr * r.pred_log + (1.0 - wr) * w.pred_log;
            ensemble.insert((s, h, o), EvalPoint { pred_log, ..*r });
        }
    }
    preds.insert(Candidate::RidgeEts, ensemble);
    let blended: BTreeMap<Key, EvalPoint> = preds
        .get(&Candidate::Naive)
        .into_iter()
        .flatten()
        .filter_map(|(k, p)| {
            let parts = BLENDED.map(|c| preds.get(&c)?.get(k).map(|q| q.pred_log));
            Some((*k, EvalPoint { pred_log: blend(p.pred_log, parts)?, ..*p }))
        })
        .collect();
    preds.insert(Candidate::Gabungan, blended);

    for (c, points) in &preds {
        let split = out.per_candidate.entry(*c).or_default();
        for (&(s, h, o), p) in points.range(..).filter(|(k, _)| k.2 >= first) {
            split.add(
                h,
                panel.calendar[s].near_big_day(panel.date(o + h), EVENT_WINDOW_DAYS),
                ape(p),
                (false, 0.0),
            );
        }
    }

    // Weekly champion per series from points known at the first origin of the week, then score the week.
    let n_s = panel.regencies.len();
    let mut own: Vec<(Split, Split)> = vec![(Split::default(), Split::default()); n_s];
    let mut week = first;
    while week < panel.n_days {
        let known = |s: usize, c: Candidate| -> Vec<EvalPoint> {
            let Some(m) = preds.get(&c) else { return Vec::new() };
            let mut v = Vec::new();
            for h in HORIZONS {
                let Some(last) = week.checked_sub(h) else { continue };
                let from = (last + 1).saturating_sub(SELECTION_ORIGINS);
                v.extend(m.range((s, h, from)..=(s, h, last)).map(|(k, p)| EvalPoint {
                    fold: (last - k.2) / ORIGINS_PER_FOLD,
                    ..*p
                }));
            }
            v
        };
        let table: Vec<BTreeMap<Candidate, Vec<EvalPoint>>> = (0..n_s)
            .map(|s| {
                Candidate::ALL
                    .into_iter()
                    .map(|c| (c, known(s, c)))
                    .filter(|(_, v)| !v.is_empty())
                    .collect()
            })
            .collect();
        let mut pooled_sigma: BTreeMap<Candidate, Vec<(usize, f64)>> = BTreeMap::new();
        for c in Candidate::ALL {
            let all: Vec<&EvalPoint> = table.iter().filter_map(|m| m.get(&c)).flatten().collect();
            pooled_sigma.insert(c, error_sigma(&all));
        }
        let ratios = commodity_ratios(table.iter());
        let band = change_band(panel, 0..n_s, week);
        for (s, points) in table.iter().enumerate() {
            if points.is_empty() {
                continue;
            }
            let sel = select(points, &ratios);
            let empty = Vec::new();
            let sigma_of = |c: Candidate| {
                let mine: Vec<&EvalPoint> = points.get(&c).unwrap_or(&empty).iter().collect();
                sigma_path(
                    &error_sigma(&mine),
                    pooled_sigma.get(&c).map_or(&[], Vec::as_slice),
                    None,
                )
            };
            let of_errors = |c: Candidate| {
                let w: Vec<f64> = sigma_of(c).iter().map(|s| s * INFERENCE_Z_80).collect();
                (w.clone(), w)
            };
            // The system as published; the baseline keeps the interval of its recent errors, for comparison.
            let widths = (sel.champion == Candidate::Naive)
                .then(|| band_widths(&change_band(panel, std::iter::once(s), week), &band))
                .flatten()
                .unwrap_or_else(|| of_errors(sel.champion));
            let widths_base = of_errors(sel.baseline);
            let mut scored = false;
            for h in HORIZONS {
                for o in week..(week + ORIGINS_PER_FOLD).min(panel.n_days) {
                    let get = |c: Candidate| preds.get(&c).and_then(|m| m.get(&(s, h, o)));
                    let Some(base) = get(sel.baseline).or_else(|| get(Candidate::Naive)) else {
                        continue;
                    };
                    // As published: the blend stands in for a baseline that won.
                    let blended = sel.champion.is_baseline().then(|| get(Candidate::Gabungan)).flatten();
                    let sys = blended.or_else(|| get(sel.champion)).unwrap_or(base);
                    let event = panel.calendar[s].near_big_day(panel.date(o + h), EVENT_WINDOW_DAYS);
                    let hit = |p: &EvalPoint, (below, above): &(Vec<f64>, Vec<f64>)| {
                        let at = |w: &[f64]| w.get(h - 1).copied().unwrap_or(0.0);
                        let (lo, hi) = (p.pred_log - at(below), p.pred_log + at(above));
                        let pct = |x: f64| (x - p.pred_log).exp() * 100.0;
                        let miss = (pct(lo) - pct(p.actual_log)).max(pct(p.actual_log) - pct(hi)).max(0.0);
                        (miss <= 0.0, pct(hi) - pct(lo) + 10.0 * miss)
                    };
                    let (a, b) = (ape(sys), ape(base));
                    out.system.add(h, event, a, hit(sys, &widths));
                    out.baseline.add(h, event, b, hit(base, &widths_base));
                    own[s].0.add(h, event, a, (false, 0.0));
                    own[s].1.add(h, event, b, (false, 0.0));
                    scored = true;
                }
            }
            if scored {
                *out.champions.entry(sel.champion).or_default() += 1;
            }
        }
        week += ORIGINS_PER_FOLD;
    }
    out.series = own
        .iter()
        .filter(|(a, _)| !a.all.is_empty())
        .map(|(a, b)| {
            (
                Split::balanced(&a.all),
                Split::balanced(&b.all),
                Split::balanced(&a.event),
                Split::balanced(&b.event),
            )
        })
        .collect();
    out
}

fn ape(p: &EvalPoint) -> f64 {
    ((p.pred_log - p.actual_log).exp() - 1.0).abs() * 100.0
}

/// Evaluate every variant on the same series and origins.
pub fn evaluate(input: &PipelineInput<'_>, args: &EvalArgs, variants: &[Variant]) -> Value {
    let graph = RegionGraph::new(&input.context.edges, &input.context.disruptions);
    let mut by_commodity: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in input.fused.iter().enumerate() {
        by_commodity
            .entry(f.series.commodity_code.as_str())
            .or_default()
            .push(i);
    }
    let jobs: Vec<(&str, Vec<usize>)> = by_commodity.into_iter().collect();
    let next = AtomicUsize::new(0);
    let total: Mutex<Vec<VariantScore>> = Mutex::new(vec![VariantScore::default(); variants.len()]);
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                while let Some((kode, members)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let panel = commodity_panel(input, &graph, kode, members);
                    let Some(first) = panel.day_index(args.mulai) else {
                        continue;
                    };
                    let warmup = first.saturating_sub(SELECTION_ORIGINS + 35).max(1);
                    let needed = |c: bool| variants.iter().any(|v| v.opts.target_calendar == c);
                    let table = |c: bool| {
                        if needed(c) {
                            local_table(&panel, warmup, c)
                        } else {
                            BTreeMap::new()
                        }
                    };
                    let local = [table(false), table(true)];
                    let scores: Vec<VariantScore> = variants
                        .iter()
                        .map(|v| {
                            evaluate_commodity(
                                &panel,
                                &local[usize::from(v.opts.target_calendar)],
                                warmup,
                                first,
                                &v.opts,
                            )
                        })
                        .collect();
                    if let Ok(mut t) = total.lock() {
                        for (a, mut b) in t.iter_mut().zip(scores) {
                            b.per_commodity
                                .insert((*kode).to_string(), (b.system.clone(), b.baseline.clone()));
                            a.merge(b);
                        }
                    }
                    eprintln!("selesai: {kode} ({} seri, {} hari)", members.len(), panel.n_days);
                }
            });
        }
    });
    let total = total.into_inner().unwrap_or_default();
    Value::Object(
        variants
            .iter()
            .zip(&total)
            .map(|(v, s)| (v.nama.to_string(), s.json()))
            .collect(),
    )
}

/// Load the same inputs as a live cycle and evaluate. Reads PostgreSQL and the raw bucket; writes nothing unless
/// `simpan` asks to store the evaluation of the published configuration in PostgreSQL.
pub async fn run(cfg: &MlConfig, args: EvalArgs) -> Result<Value, String> {
    let started = Instant::now();
    let now: DateTime<Utc> = Utc::now();
    let today = to_wib_date(now);
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(cfg.database_url.expose())
        .await
        .map_err(|e| format!("gagal konek PostgreSQL: {e}"))?;
    let store = S3ObjectStore::build(
        &cfg.s3.endpoint,
        &cfg.s3.region,
        &cfg.s3.bucket_raw,
        cfg.s3.access_key_id.expose(),
        cfg.s3.secret_access_key.expose(),
        !cfg.s3.secure,
    )
    .map_err(|e| e.to_string())?;
    let loc = RawLocation {
        bucket: &cfg.s3.bucket_raw,
        raw_prefix: &cfg.s3.prefix_raw,
    };
    let days = args.history_days;
    let inputs = load_live_inputs(&store, &pool, loc, None, today, days).await?;
    let (macro_records, _) = load_macro_records(&store, &pool, loc, today, days).await;
    let bps = load_bps_indicators(&pool, today).await;
    let context = load_region_context(&pool, today, days).await;
    let snapshot = load_calendar(&pool, CalendarScope::WithDraftDisasters).await;
    if snapshot.events.is_empty() {
        return Err(snapshot
            .peringatan
            .unwrap_or_else(|| "Kalender Aceh kosong".into()));
    }
    let calendar = CalendarIndex::new(&snapshot);
    let variants: Vec<Variant> = variants()
        .into_iter()
        .filter(|v| args.varian.is_empty() || args.varian.iter().any(|n| v.nama.starts_with(n.as_str())))
        .collect();
    let mut macro_points = macro_points_from_records(&macro_records);
    for (region, points) in bps_macro_points(&bps.observations) {
        macro_points.entry(region).or_default().extend(points);
    }
    let weather_obs = build_weather_history(&inputs.weather.records);
    let weather = WeatherIndex::new(&weather_obs);
    let files = inputs.prices.keys.len();
    let price_rows = filter_and_dedup_raw_prices(inputs.prices.records, None);
    let fused = build_fused_series(&price_rows, today, days);
    let mut lengths: Vec<i64> = fused
        .series
        .iter()
        .map(|f| f.official_days.len() as i64)
        .collect();
    lengths.sort_unstable();
    let at = |q: f64| {
        lengths
            .get(((lengths.len().max(1) - 1) as f64 * q) as usize)
            .copied()
    };
    let load_ms = started.elapsed().as_millis() as u64;
    eprintln!(
        "{} seri dari {files} berkas dibaca dalam {load_ms} ms",
        fused.series.len()
    );
    let input = PipelineInput {
        fused: &fused.series,
        context: &context,
        weather: &weather,
        macro_points: &macro_points,
        calendar: &calendar,
        cycle_date: today,
        cycle_id: "EVALUASI",
        trained_at: now,
        options: ModelOptions::default(),
    };
    if args.terbit || args.simpan {
        let data_mulai = fused.series.iter().filter_map(|f| f.series.dates.first()).min().copied();
        let data_mulai = data_mulai.ok_or("belum ada deret harga untuk dinilai")?;
        if args.mulai < data_mulai {
            return Err(format!("titik asal pertama {} mendahului data pertama {data_mulai}", args.mulai));
        }
        let input = PipelineInput { options: cfg.model_options, ..input };
        let audit_days = audit_days(args.mulai, today, args.audit);
        let (evaluation, audit) = tokio::task::block_in_place(|| {
            let e = evaluasi_terbit::evaluate(&input, args.mulai, &audit_days);
            let raw = RawInputs { prices: &price_rows, weather: &weather_obs, history_days: days };
            let a = (!audit_days.is_empty()).then(|| evaluasi_terbit::audit(&input, &raw, &e, &audit_days));
            (e, a)
        });
        let mut rincian = evaluation.summary();
        rincian["audit_kebocoran"] = json!(audit);
        rincian["riwayat_hari"] = json!(days);
        let record = Record {
            versi_kode: ml_domain::VERSION.into(),
            konfigurasi: json!(cfg.model_options),
            data_mulai,
            uji_mulai: args.mulai,
            uji_selesai: fused.series.iter().map(|f| f.cutoff).max().unwrap_or(today),
            kalender_versi: snapshot.versi,
            kalender_hash: snapshot.hash.clone(),
            jumlah_seri: evaluation.series(),
            rincian,
            durasi_ms: started.elapsed().as_millis() as u64,
            rows: evaluation.rows(),
        };
        let mut out = record.json();
        if args.simpan {
            out["id"] = json!(evaluasi_terbit::store(&pool, &record).await?);
        }
        return Ok(out);
    }
    let hasil = tokio::task::block_in_place(|| evaluate(&input, &args, &variants));
    Ok(json!({
        "dari": args.mulai,
        "sampai": today - TimeDelta::days(1),
        "riwayat_hari": days,
        "seri": fused.series.len(),
        "hari_harga_per_seri": { "min": at(0.0), "median": at(0.5), "maks": at(1.0) },
        "kalender": { "versi": snapshot.versi, "hash": snapshot.hash, "peristiwa": snapshot.events.len(),
                      "fase_bencana": snapshot.phases.len() },
        "varian": hasil,
        "durasi_ms": started.elapsed().as_millis() as u64,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_are_balanced_over_horizons() {
        let mut s = Split::default();
        s.add(7, false, 2.0, (true, 1.0));
        s.add(7, true, 4.0, (false, 1.0));
        s.add(30, false, 9.0, (true, 1.0));
        assert!((Split::balanced(&s.all) - 6.0).abs() < 1e-9);
        assert!((Split::balanced(&s.event) - 4.0).abs() < 1e-9);
        assert_eq!(Split::json(&s.all)["n"], 3);
    }
}

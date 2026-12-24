//! Forecasting step of a cycle: per commodity, build the panel of fused series with real exogenous features,
//! backtest every candidate with refits per fold, pick a champion per regency, forecast 30 days from each
//! series' own last observation, validate, and explain the move with cause cards.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use ml_data::registry_sync::display_code;
use ml_domain::constants::{DEFAULT_HORIZONS, FORECAST_HISTORY_DAYS, INFERENCE_Z_80, MIN_SELECTION_FOLDS};
use ml_domain::context::{RegionBalance, RoadDisruption};
use ml_domain::entities::{ForecastDetail, ForecastResult, QuantilePoint, XaiExplanation};
use ml_domain::enums::ModelFamily;
use ml_features::calendar_index::CalendarIndex;
use ml_features::macro_features::MacroPoint;
use ml_features::panel::{
    CommodityPanel, N_FEATURES, PanelContext, SeriesInput, WeatherIndex, build_commodity_panel, feature_index,
};
use ml_features::region_graph::RegionGraph;
use ml_models::spatial::global_morans_i;
use ml_post::tree_shap::booster_shap;
use serde_json::{Value, json};

use crate::backtest::{
    BLENDED, Backtest, Candidate, EVENT_WINDOW_DAYS, EvalPoint, FitCache, HORIZONS, LocalPaths, METODE_SELEKSI,
    ModelOptions, PooledFit, Scores, Selection, blend, commodity_ratios, fit_pooled, local_paths_at,
    run_backtest_cached, select,
};
use crate::cards::{
    CardInput, HORTICULTURE_CENTRES, NeighbourFact, XAI_HORIZON_DAYS, build_cards, is_horticulture,
};
use crate::fusion::FusedSeries;
use crate::publish::{
    ChangeBand, MAX_CUTOFF_AGE_DAYS, band_widths, change_band, error_sigma, path_from_anchors, peringatan, quantile_path, sigma_path,
    symmetric_path, validate_path,
};

const MORAN_WINDOW_DAYS: usize = 30;
const BALANCE_MAX_AGE_DAYS: i64 = 92;
/// How far ahead the calendar card looks.
const CARD_EVENT_DAYS: i64 = 30;

/// What the forecasting step reads.
#[derive(Debug, Clone, Copy)]
pub struct PipelineInput<'a> {
    pub fused: &'a [FusedSeries],
    pub context: &'a ml_domain::context::RegionContext,
    pub weather: &'a WeatherIndex,
    pub macro_points: &'a BTreeMap<String, Vec<MacroPoint>>,
    pub calendar: &'a CalendarIndex,
    pub cycle_date: NaiveDate,
    pub cycle_id: &'a str,
    pub trained_at: DateTime<Utc>,
    pub options: ModelOptions,
}

/// One published forecast.
#[derive(Debug, Clone)]
pub struct Published {
    pub forecast: ForecastResult,
    pub xai: XaiExplanation,
    /// Index of the series in `PipelineInput::fused`.
    pub fused_index: usize,
    /// Backtest errors of the published model on targets near a big day and on ordinary days.
    pub near_event: ErrorSum,
    pub ordinary: ErrorSum,
}

/// Absolute percentage errors added up.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ErrorSum {
    pub ape: f64,
    pub n: usize,
}

impl ErrorSum {
    pub fn add(&mut self, o: Self) {
        self.ape += o.ape;
        self.n += o.n;
    }

    /// `{ mape, n }`, or null without a point.
    pub fn json(self) -> Value {
        if self.n == 0 {
            return Value::Null;
        }
        json!({ "mape": round(self.ape / self.n as f64, 3), "n": self.n })
    }
}

/// Everything the cycle reports from this step.
#[derive(Debug, Default)]
pub struct PipelineOutput {
    pub published: Vec<Published>,
    /// Series left out, by reason (`DATA_BASI`, `VALIDASI`).
    pub rejected: BTreeMap<String, usize>,
    /// Spatial statistics per master commodity code (`model_metrics.spasial`).
    pub spasial: serde_json::Map<String, Value>,
    pub winners: BTreeMap<String, u64>,
    pub fallbacks: usize,
    pub mapes: Vec<f64>,
    pub rmses: Vec<f64>,
    pub near_event: ErrorSum,
    pub ordinary: ErrorSum,
}

fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

fn feature(panel: &CommodityPanel, s: usize, t: usize, name: &str) -> Option<f64> {
    feature_index(name)
        .map(|i| panel.features[s][t][i])
        .filter(|v| v.is_finite())
}

/// Run the step on every commodity.
pub fn run_pipeline(input: &PipelineInput<'_>) -> PipelineOutput {
    let graph = RegionGraph::new(&input.context.edges, &input.context.disruptions);
    let mut by_commodity: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, f) in input.fused.iter().enumerate() {
        if !f.series.dates.is_empty() {
            by_commodity
                .entry(f.series.commodity_code.as_str())
                .or_default()
                .push(i);
        }
    }
    let mut out = PipelineOutput::default();
    for (kode, members) in by_commodity {
        run_commodity(input, &graph, kode, &members, &mut out);
    }
    out
}

/// Candidate paths of one series at its origin (log price, steps 1..=30).
struct Paths<'a> {
    panel: &'a CommodityPanel,
    fits: &'a BTreeMap<usize, PooledFit>,
    local: LocalPaths,
    s: usize,
    o: usize,
    last_log: f64,
    ensemble: (f64, f64),
}

impl Paths<'_> {
    fn direct(&self, pred: impl Fn(&PooledFit) -> Option<f64>) -> Option<Vec<f64>> {
        let anchors: Vec<(usize, f64)> = self
            .fits
            .iter()
            .filter_map(|(h, fit)| Some((*h, pred(fit)?)))
            .collect();
        (!anchors.is_empty()).then(|| path_from_anchors(self.last_log, &anchors))
    }

    fn of(&self, c: Candidate) -> Option<Vec<f64>> {
        let (panel, s, o) = (self.panel, self.s, self.o);
        match c {
            Candidate::Gbdt => self.direct(|f| f.gbdt_pred(panel, s, o)),
            Candidate::SpatialSar => self.direct(|f| f.sar_pred(panel, s, o)),
            Candidate::RidgeEts => {
                let ridge = self.direct(|f| f.ridge_pred(panel, s, o))?;
                Some(match &self.local.hw {
                    Some(hw) => ridge
                        .iter()
                        .zip(hw)
                        .map(|(r, h)| self.ensemble.0 * r + self.ensemble.1 * h)
                        .collect(),
                    None => ridge,
                })
            }
            Candidate::Gabungan => {
                let [a, b, c] = BLENDED.map(|m| self.of(m));
                let (a, b, c) = (a?, b?, c?);
                (0..a.len().min(b.len()).min(c.len()))
                    .map(|i| blend(self.last_log, [Some(a[i]), Some(b[i]), Some(c[i])]))
                    .collect()
            }
            local => self.local.path(local),
        }
    }

    /// Asymmetric GBDT interval half-widths from the quantile models, at least half the error-based width.
    fn gbdt_widths(&self, sigma: &[f64]) -> Option<(Vec<f64>, Vec<f64>)> {
        let (panel, s, o) = (self.panel, self.s, self.o);
        let mut below = Vec::new();
        let mut above = Vec::new();
        for (h, fit) in self.fits {
            let row = fit.input(panel, s, o);
            let (Some(m), Some(lo), Some(hi)) = (
                fit.gbdt.as_ref().map(|g| g.predict_one(&row)),
                fit.gbdt_lo.as_ref().map(|g| g.predict_one(&row)),
                fit.gbdt_hi.as_ref().map(|g| g.predict_one(&row)),
            ) else {
                continue;
            };
            let floor = 0.5 * INFERENCE_Z_80 * sigma.get(h - 1).copied().unwrap_or(0.0);
            below.push((*h, (m - lo).max(floor)));
            above.push((*h, (hi - m).max(floor)));
        }
        if below.is_empty() {
            return None;
        }
        let monotone = |v: Vec<f64>| {
            let mut run = 0.0_f64;
            v.into_iter()
                .map(|x| {
                    run = run.max(x);
                    run
                })
                .collect::<Vec<f64>>()
        };
        Some((
            monotone(path_from_anchors(0.0, &below)),
            monotone(path_from_anchors(0.0, &above)),
        ))
    }
}

fn candidate_json(c: Candidate, scores: Option<&Scores>, champion: Candidate) -> Value {
    json!({
        "family": c.family().as_str(),
        "nama": c.family().label(),
        "mape_pct": scores.map(|s| round(s.mape, 3)),
        "mae_idr": scores.map(|s| round(s.mae, 0)),
        "rmse_idr": scores.map(|s| round(s.rmse, 0)),
        "r2": scores.and_then(|s| s.r2).map(|v| round(v, 4)),
        "n_fold": scores.map_or(0, |s| s.n_fold),
        "n_titik": scores.map_or(0, |s| s.n_points),
        "menang": c == champion,
    })
}

#[allow(clippy::too_many_arguments)]
fn model_terpilih(
    input: &PipelineInput<'_>,
    f: &FusedSeries,
    sel: &Selection,
    champion: Candidate,
    ensemble: (f64, f64),
) -> Value {
    let scores = sel.scores.get(&champion);
    let (p_crawler, p_lapangan) = f.proportions();
    let bobot = if champion == Candidate::RidgeEts {
        json!({ "ridge": round(ensemble.0, 4), "holt_winters": round(ensemble.1, 4) })
    } else {
        json!({ champion.family().as_str(): 1.0 })
    };
    json!({
        "nama": champion.family().label(),
        "family": champion.family().as_str(),
        "versi": format!("ml-{}", input.cycle_id),
        "mape_pct": scores.map(|s| round(s.mape, 3)),
        "mae_idr": scores.map(|s| round(s.mae, 0)),
        "rmse_idr": scores.map(|s| round(s.rmse, 0)),
        "r2": scores.and_then(|s| s.r2).map(|v| round(v, 4)),
        "horizon_hari": 30,
        "dilatih_pada": input.trained_at.to_rfc3339(),
        "cutoff_data": f.cutoff,
        "jumlah_sampel_crawler": f.n_official,
        "jumlah_sampel_lapangan": f.n_field,
        "bobot_ensemble": bobot,
        "proporsi_sumber": { "crawler": round(p_crawler, 4), "lapangan": round(p_lapangan, 4) },
        "kandidat": Candidate::ALL.iter().map(|c| candidate_json(*c, sel.scores.get(c), champion)).collect::<Vec<_>>(),
        "metode_seleksi": METODE_SELEKSI,
        "baseline": sel.baseline.family().as_str(),
        "rasio_terhadap_baseline": sel.ratio.get(&champion).map(|r| round(*r, 4)),
    })
}

fn latest_balance<'a>(
    balances: &'a [RegionBalance],
    komoditas: &[&str],
    kab: &str,
    day: NaiveDate,
) -> Option<&'a RegionBalance> {
    balances
        .iter()
        .filter(|b| komoditas.contains(&b.komoditas_kode.as_str()) && b.kabupaten_kode == kab)
        .filter(|b| b.periode <= day && (day - b.periode).num_days() <= BALANCE_MAX_AGE_DAYS)
        .max_by_key(|b| b.periode)
}

fn moran_entry(panel: &CommodityPanel, graph: &RegionGraph, anchor: usize, sar: Option<&PooledFit>) -> Value {
    let mut codes = Vec::new();
    let mut values = Vec::new();
    if let Some(from) = anchor.checked_sub(MORAN_WINDOW_DAYS) {
        for s in 0..panel.regencies.len() {
            if let (Some(a), Some(b)) = (panel.log_price[s][anchor], panel.log_price[s][from]) {
                codes.push(panel.regencies[s].clone());
                values.push(a - b);
            }
        }
    }
    let day = panel.date(anchor);
    let moran = global_morans_i(&values, &graph.weight_matrix(&codes, day));
    let pola = moran
        .as_ref()
        .map(|m| match (m.p_value < 0.05, m.i > m.expected) {
            (true, true) => "MENGELOMPOK",
            (true, false) => "MENYEBAR",
            _ => "ACAK",
        });
    let spill = sar
        .and_then(|f| f.sar.as_ref())
        .map(|m| m.spillover_coefficients());
    json!({
        "tanggal": day,
        "jendela_hari": MORAN_WINDOW_DAYS,
        "variabel": "perubahan log harga 30 hari",
        "n": values.len(),
        "moran_i": moran.as_ref().map(|m| round(m.i, 4)),
        "expected": moran.as_ref().map(|m| round(m.expected, 4)),
        "z": moran.as_ref().map(|m| round(m.z, 3)),
        "p_value": moran.as_ref().map(|m| round(m.p_value, 4)),
        "pola": pola,
        "graf": if graph.is_empty() { "CENTROID" } else { "KETETANGGAAN" },
        "sar_spillover": spill.map(|v| v.into_iter().map(|x| round(x, 4)).collect::<Vec<_>>()),
    })
}

/// Panel of one commodity over the given series of `input.fused`.
pub(crate) fn commodity_panel(
    input: &PipelineInput<'_>,
    graph: &RegionGraph,
    kode: &str,
    members: &[usize],
) -> CommodityPanel {
    let codes = [kode, display_code(kode)];
    let mut balances: BTreeMap<String, Vec<(NaiveDate, f64)>> = BTreeMap::new();
    for b in input
        .context
        .balances
        .iter()
        .filter(|b| codes.contains(&b.komoditas_kode.as_str()))
    {
        balances
            .entry(b.kabupaten_kode.clone())
            .or_default()
            .push((b.periode, b.surplus_defisit_ton));
    }
    for rows in balances.values_mut() {
        rows.sort_by_key(|r| r.0);
    }
    let centres: &[&str] = if is_horticulture(kode) {
        &HORTICULTURE_CENTRES
    } else {
        &[]
    };
    let ctx = PanelContext {
        graph,
        weather: input.weather,
        balances: &balances,
        macro_points: input.macro_points,
        production_centres: centres,
        calendar: input.calendar,
        commodity_codes: &codes,
    };
    let series: Vec<&FusedSeries> = members.iter().map(|&i| &input.fused[i]).collect();
    let inputs: Vec<SeriesInput<'_>> = series
        .iter()
        .map(|f| SeriesInput {
            regency: &f.series.regency_code,
            start: f.series.dates[0],
            log_prices: &f.series.log_prices,
            ages: &f.series.ages,
            field_gap: &f.field_gap,
            field_share: &f.field_share,
        })
        .collect();
    build_commodity_panel(&inputs, &ctx)
}

/// What the selection and the intervals of a commodity rest on.
pub(crate) struct Evidence {
    backtest: Backtest,
    /// Selection of every publishable series.
    chosen: BTreeMap<usize, Selection>,
    /// Backtest error of every candidate over all series together.
    pooled_sigma: BTreeMap<Candidate, Vec<(usize, f64)>>,
    band: ChangeBand,
    /// Models the forecasts themselves come from, per horizon, trained up to the anchor.
    fits: BTreeMap<usize, PooledFit>,
}

impl Evidence {
    /// What a cycle whose newest price is on day `anchor` knows about the publishable series.
    pub(crate) fn at(
        panel: &CommodityPanel,
        publishable: &[usize],
        anchor: usize,
        opts: &ModelOptions,
        cache: &mut FitCache,
    ) -> Self {
        let backtest = run_backtest_cached(panel, publishable, anchor, opts, cache);
        let fits = HORIZONS
            .iter()
            .filter_map(|&h| Some((h, fit_pooled(panel, h, anchor, true, opts)?)))
            .collect();
        let ratios = commodity_ratios(backtest.points.values());
        let empty = BTreeMap::new();
        let chosen = publishable
            .iter()
            .map(|&s| (s, select(backtest.points.get(&s).unwrap_or(&empty), &ratios)))
            .collect();
        let pooled_sigma = Candidate::ALL
            .into_iter()
            .map(|c| {
                let all: Vec<&EvalPoint> = backtest.points.values().filter_map(|m| m.get(&c)).flatten().collect();
                (c, error_sigma(&all))
            })
            .collect();
        Self {
            chosen,
            pooled_sigma,
            band: change_band(panel, 0..panel.regencies.len(), anchor),
            backtest,
            fits,
        }
    }
}

/// The forecast of one series as it is published, and how it was chosen.
pub(crate) struct PublishedPath {
    pub champion: Candidate,
    /// Whether the champion beat the last price; otherwise the series is marked as a fallback.
    pub proven: bool,
    /// The first choice failed validation and the last price took its place.
    rejected: bool,
    pub path: Vec<QuantilePoint>,
    warnings: Vec<Value>,
    selection: Selection,
    ensemble: (f64, f64),
}

fn run_commodity(
    input: &PipelineInput<'_>,
    graph: &RegionGraph,
    kode: &str,
    members: &[usize],
    out: &mut PipelineOutput,
) {
    let shown = display_code(kode);
    let codes = [kode, shown];
    let series: Vec<&FusedSeries> = members.iter().map(|&i| &input.fused[i]).collect();
    let panel = commodity_panel(input, graph, kode, members);

    // Series whose last real observation is too old still feed the pooled models and the neighbours.
    let fresh_from = input.cycle_date - TimeDelta::days(MAX_CUTOFF_AGE_DAYS);
    let publishable: Vec<usize> = (0..series.len())
        .filter(|&s| series[s].cutoff >= fresh_from)
        .collect();
    let stale = series.len() - publishable.len();
    if stale > 0 {
        *out.rejected.entry("DATA_BASI".into()).or_default() += stale;
    }
    let Some(anchor) = publishable
        .iter()
        .filter_map(|&s| panel.day_index(series[s].cutoff))
        .max()
    else {
        return;
    };
    let evidence = Evidence::at(&panel, &publishable, anchor, &input.options, &mut FitCache::default());
    let mut spatial = moran_entry(&panel, graph, anchor, evidence.fits.get(&XAI_HORIZON_DAYS));
    spatial["komoditas_siklus"] = json!(kode);
    out.spasial.insert(shown.into(), spatial);

    for &s in &publishable {
        let f = series[s];
        let Some(o) = panel.day_index(f.cutoff) else {
            continue;
        };
        let Some(last_log) = panel.log_price[s][o] else {
            continue;
        };
        match publish_one(input, graph, &panel, &evidence, s, o, last_log, f, &codes) {
            Some(p) => {
                let fused_index = members[s];
                *out.winners
                    .entry(p.forecast.model_name.as_str().into())
                    .or_insert(0) += 1;
                out.fallbacks += usize::from(p.forecast.is_fallback);
                if let Some(m) = p.forecast.metrics.get("mape").and_then(Value::as_f64) {
                    out.mapes.push(m);
                }
                if let Some(r) = p.forecast.metrics.get("rmse").and_then(Value::as_f64) {
                    out.rmses.push(r);
                }
                out.near_event.add(p.near_event);
                out.ordinary.add(p.ordinary);
                out.published.push(Published { fused_index, ..p });
            }
            None => *out.rejected.entry("VALIDASI".into()).or_default() += 1,
        }
    }
}

/// Forecast path of series `s` from its last real price on day `o`: the champion, else [`Candidate::Gabungan`], else
/// the last price, with the interval that goes with it. The evaluation scores this very function.
pub(crate) fn published_path(
    panel: &CommodityPanel,
    evidence: &Evidence,
    s: usize,
    o: usize,
    opts: &ModelOptions,
) -> Option<PublishedPath> {
    let last_log = panel.log_price[s][o]?;
    let cutoff = panel.date(o);
    let last_price = last_log.exp();
    let bt = &evidence.backtest;
    let empty = BTreeMap::new();
    let points = bt.points.get(&s).unwrap_or(&empty);
    let sel = evidence.chosen.get(&s)?.clone();
    let ensemble = bt.ensemble_weights.get(&s).copied().unwrap_or((0.5, 0.5));
    let paths = Paths {
        panel,
        fits: &evidence.fits,
        local: local_paths_at(panel, s, o, opts.target_calendar),
        s,
        o,
        last_log,
        ensemble,
    };
    let daily_vol = feature(panel, s, o, "tren_vol14");
    let sigma_for = |c: Candidate| {
        let own: Vec<&EvalPoint> = points.get(&c).into_iter().flatten().collect();
        let pooled = evidence.pooled_sigma.get(&c).map_or(&[][..], Vec::as_slice);
        sigma_path(&error_sigma(&own), pooled, daily_vol)
    };

    let mut warnings: Vec<Value> = Vec::new();
    let mut champion = sel.champion;
    let mut median = paths.of(champion);
    if median.is_none() {
        warnings.push(peringatan(
            "FALLBACK_BASELINE",
            format!(
                "{} tidak dapat dihitung pada titik asal terbaru",
                champion.family().label()
            ),
        ));
        champion = sel.baseline;
        median = paths.of(champion);
    }
    if median.is_none() {
        champion = Candidate::Naive;
        median = paths.of(champion);
    }
    // Without a proven winner the line still follows the models, held back towards the last price; the series stays
    // marked as a fallback, so nothing downstream counts this change as a proven one.
    let mut proven = !champion.is_baseline();
    if champion.is_baseline()
        && let Some(path) = paths.of(Candidate::Gabungan)
    {
        champion = Candidate::Gabungan;
        median = Some(path);
    }
    let median = median?;
    let sigma = sigma_for(champion);
    // A held price has no model error of its own: its interval is what prices really did over the past year.
    let held = || band_widths(&change_band(panel, std::iter::once(s), o), &evidence.band);
    let widths = match champion {
        Candidate::Gbdt => paths.gbdt_widths(&sigma),
        Candidate::Naive | Candidate::Gabungan => held(),
        _ => None,
    };
    let mut path = match widths {
        Some((below, above)) => quantile_path(cutoff, &median, &below, &above),
        None => symmetric_path(cutoff, &median, &sigma),
    };
    let mut fallback = false;
    match validate_path(&mut path, last_price) {
        Ok(w) => warnings.extend(w),
        Err(rejection) => {
            warnings.push(peringatan(
                "FALLBACK_BASELINE",
                format!(
                    "{} ditolak: {}; dipakai persistensi",
                    champion.family().label(),
                    rejection.pesan()
                ),
            ));
            champion = Candidate::Naive;
            fallback = true;
            proven = false;
            path = match held() {
                Some((below, above)) => quantile_path(cutoff, &[last_log; 30], &below, &above),
                None => symmetric_path(cutoff, &[last_log; 30], &sigma_for(Candidate::Naive)),
            };
            if let Err(again) = validate_path(&mut path, last_price) {
                tracing::warn!(kab = %panel.regencies[s], alasan = %again.pesan(), "seri tidak diterbitkan");
                return None;
            }
        }
    }
    Some(PublishedPath {
        champion,
        proven,
        rejected: fallback,
        path,
        warnings,
        selection: sel,
        ensemble,
    })
}

/// The last price held for 30 days with the interval it would be published with: the reference of the evaluation.
pub(crate) fn last_price_path(
    panel: &CommodityPanel,
    evidence: &Evidence,
    s: usize,
    o: usize,
) -> Option<Vec<QuantilePoint>> {
    let flat = [panel.log_price[s][o]?; 30];
    let (below, above) = band_widths(&change_band(panel, std::iter::once(s), o), &evidence.band)?;
    Some(quantile_path(panel.date(o), &flat, &below, &above))
}

#[allow(clippy::too_many_arguments)]
fn publish_one(
    input: &PipelineInput<'_>,
    graph: &RegionGraph,
    panel: &CommodityPanel,
    evidence: &Evidence,
    s: usize,
    o: usize,
    last_log: f64,
    f: &FusedSeries,
    codes: &[&str],
) -> Option<Published> {
    let last_price = last_log.exp();
    let Some(PublishedPath { champion, proven, rejected: fallback, path, mut warnings, selection: sel, ensemble }) =
        published_path(panel, evidence, s, o, &input.options)
    else {
        tracing::warn!(komoditas = %f.series.commodity_code, kab = %f.series.regency_code, "seri tidak diterbitkan");
        return None;
    };
    let fits = &evidence.fits;
    let empty = BTreeMap::new();
    let points = evidence.backtest.points.get(&s).unwrap_or(&empty);
    let scores = sel.scores.get(&champion);
    if scores.is_none_or(|sc| sc.n_fold < MIN_SELECTION_FOLDS) {
        warnings.push(peringatan(
            "SERI_PENDEK",
            "riwayat belum cukup untuk uji mundur di dua lipatan atau lebih",
        ));
    }
    if f.field_excluded {
        warnings.push(peringatan(
            "LAPANGAN_DIKECUALIKAN",
            format!(
                "harga lapangan {:.2}× harga resmi secara sistematis (di luar 0,6–1,6; kemungkinan beda satuan); tidak dipakai",
                f.level_ratio.unwrap_or(0.0)
            ),
        ));
    }
    if f.sumber_harga() == "ENTRI" {
        warnings.push(peringatan(
            "LAPANGAN_SAJA",
            "seri hanya dari entri lapangan; belum ada harga crawler resmi",
        ));
    }

    // Cause cards at the forecast origin.
    let day = f.cutoff;
    let kab = f.series.regency_code.as_str();
    let fit14 = fits.get(&XAI_HORIZON_DAYS);
    let shap = fit14.and_then(|fit| {
        let model = fit.gbdt.as_ref()?;
        let r = booster_shap(model, &fit.input(panel, s, o));
        let mut phi = [0.0; N_FEATURES];
        for (k, &c) in fit.design.cols.iter().enumerate() {
            phi[c] = r.phi.get(k).copied().unwrap_or(0.0);
        }
        Some(phi)
    });
    let sar_neighbour = fit14.and_then(|fit| {
        Some(
            fit.sar
                .as_ref()?
                .neighbour_contribution(&fit.sar_row(panel, s, o)),
        )
    });
    let mut seen = BTreeSet::new();
    let around: Vec<String> = std::iter::once(kab.to_string())
        .chain(graph.neighbours(kab).into_iter().map(|(k, _)| k.to_string()))
        .collect();
    let disruptions: Vec<&RoadDisruption> = around
        .iter()
        .flat_map(|k| graph.active_disruptions(k, day))
        .filter(|d| seen.insert(d.kode.clone()))
        .collect();
    let neighbours: Vec<NeighbourFact> = panel.neighbours[s][o]
        .iter()
        .map(|&(j, w)| NeighbourFact {
            kode: panel.regencies[j].clone(),
            bobot: w,
            perubahan_7h_pct: feature(panel, j, o, "tren_r7").map(|v| round(v.exp_m1() * 100.0, 2)),
        })
        .collect();
    let card_input = CardInput {
        komoditas: &f.series.commodity_code,
        kabupaten: kab,
        origin: day,
        last_price,
        features: &panel.row(s, o, XAI_HORIZON_DAYS),
        shap,
        sar_neighbour,
        rain_7: input.weather.rain_7(kab, day),
        rain_anomaly: input.weather.rain_anomaly(kab, day),
        balance: latest_balance(&input.context.balances, codes, kab, day),
        cold_stock: input
            .context
            .cold_stock
            .iter()
            .find(|c| codes.contains(&c.komoditas_kode.as_str()) && c.kabupaten_kode == kab),
        disruptions,
        neighbours,
        field_entries: f.n_field,
        field_excluded: f.field_excluded,
        field_ratio: f.level_ratio,
        events: input.calendar.upcoming(kab, codes, day, CARD_EVENT_DAYS),
        disaster: input.calendar.disaster(kab, day, day),
    };
    let (kartu, xai) = build_cards(&card_input);

    let (mut near_event, mut ordinary) = (ErrorSum::default(), ErrorSum::default());
    for p in points.get(&champion).into_iter().flatten() {
        let near = panel.calendar[s].near_big_day(panel.date(p.origin + p.h), EVENT_WINDOW_DAYS);
        let sum = if near { &mut near_event } else { &mut ordinary };
        sum.add(ErrorSum { ape: p.ape(), n: 1 });
    }

    let family: ModelFamily = champion.family();
    let baseline_scores = sel.scores.get(&sel.baseline);
    let mut metrics = BTreeMap::new();
    metrics.insert("mape".to_string(), json!(scores.map(|x| x.mape)));
    metrics.insert("rmse".to_string(), json!(scores.map(|x| x.rmse)));
    metrics.insert("mae".to_string(), json!(scores.map(|x| x.mae)));
    metrics.insert("r2".to_string(), json!(scores.and_then(|x| x.r2)));
    metrics.insert(
        "mape_baseline".to_string(),
        json!(baseline_scores.map(|x| x.mape)),
    );
    metrics.insert("n_fold".to_string(), json!(scores.map_or(0, |x| x.n_fold)));
    metrics.insert(
        "cuaca_hujan_7_mm".to_string(),
        json!(input.weather.rain_7(kab, day)),
    );
    let reason = if fallback {
        "proyeksi pemenang gagal validasi; dipakai persistensi".to_string()
    } else if champion.is_baseline() {
        format!(
            "tidak ada penantang yang konsisten ≥5% lebih akurat dari harga terakhir; dipakai {}",
            family.label().to_lowercase()
        )
    } else if !proven {
        "belum ada model yang konsisten ≥5% lebih akurat dari harga terakhir; garis mengikuti separuh rata-rata \
         perubahan menurut GBDT, ridge + Holt-Winters, dan spasial"
            .to_string()
    } else {
        format!(
            "pemenang uji mundur walk-forward: {} ({:.1}% dari galat baseline)",
            family.label(),
            sel.ratio.get(&champion).copied().unwrap_or(1.0) * 100.0
        )
    };
    let quantiles: Vec<QuantilePoint> = DEFAULT_HORIZONS
        .iter()
        .filter_map(|&h| path.get(h as usize - 1).copied())
        .collect();
    let detail = ForecastDetail {
        cutoff_data: Some(f.cutoff),
        sumber_harga: f.sumber_harga().into(),
        model_terpilih: model_terpilih(input, f, &sel, champion, ensemble),
        seri_sumber: f.seri_sumber(),
        kartu_kendala: kartu,
        peringatan: Value::Array(warnings),
        path,
    };
    let forecast = ForecastResult {
        commodity_code: f.series.commodity_code.clone(),
        regency_code: f.series.regency_code.clone(),
        latest_price: last_price,
        latest_date: f.cutoff,
        unit: f.series.unit.clone(),
        model_name: family,
        is_fallback: !proven,
        reason,
        metrics,
        quantiles,
        candidate_count: Some(sel.scores.len()),
        cluster_id: None,
        history: f.series.recent_observations(FORECAST_HISTORY_DAYS),
        detail,
    };
    Some(Published {
        forecast,
        xai,
        fused_index: 0,
        near_event,
        ordinary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use ml_data::schemas::SilverPriceRow;
    use ml_domain::context::{RegionContext, RegionEdge};

    use crate::fusion::build_fused_series;

    fn rows(cycle: NaiveDate) -> Vec<SilverPriceRow> {
        let regencies = ["1171", "1106", "1108", "1101", "1174"];
        let mut out = Vec::new();
        let mut seed = 7_u64;
        for (k, kab) in regencies.iter().enumerate() {
            for d in 0..200 {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let noise = ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.01;
                let day = cycle - TimeDelta::days(200 - d);
                let level =
                    30_000.0 * (1.0 + 0.05 * k as f64) * (1.0 + 0.03 * ((d as f64) / 9.0).sin() + noise);
                // One regency stopped reporting three weeks ago: not published.
                if *kab == "1174" && d > 180 {
                    continue;
                }
                for (sumber, nilai, weight) in [("PIHPS", level, 1.0), ("LAPANGAN", level * 1.05, 0.8)] {
                    if sumber == "LAPANGAN" && d % 3 != 0 {
                        continue;
                    }
                    out.push(SilverPriceRow {
                        kunci_seri: format!("{sumber}:{kab}:{d}"),
                        sumber: sumber.into(),
                        komoditas_kode: "CBM-KRT".into(),
                        kabupaten_kode: (*kab).into(),
                        periode: day,
                        nilai,
                        satuan: "Rp/kg".into(),
                        weight,
                        crawled_at: Utc::now(),
                    });
                }
            }
        }
        out
    }

    #[test]
    fn pipeline_publishes_fresh_series_with_contract_fields() {
        let cycle = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let fused = build_fused_series(&rows(cycle), cycle, 400);
        let edge = |a: &str, b: &str| RegionEdge {
            asal: a.into(),
            tujuan: b.into(),
            jenis: "DARAT".into(),
            jarak_km: 60.0,
            jam_tempuh: 1.5,
        };
        let context = RegionContext {
            edges: vec![
                edge("1171", "1106"),
                edge("1106", "1171"),
                edge("1171", "1108"),
                edge("1108", "1171"),
                edge("1101", "1108"),
                edge("1108", "1101"),
            ],
            ..RegionContext::default()
        };
        let weather = WeatherIndex::default();
        let macro_points = BTreeMap::new();
        let input = PipelineInput {
            fused: &fused.series,
            context: &context,
            weather: &weather,
            macro_points: &macro_points,
            calendar: &CalendarIndex::default(),
            cycle_date: cycle,
            cycle_id: "C20261221T10Z",
            trained_at: Utc::now(),
            options: ModelOptions::default(),
        };
        let out = run_pipeline(&input);
        assert_eq!(out.rejected.get("DATA_BASI"), Some(&1));
        assert_eq!(out.published.len(), 4);
        for p in &out.published {
            let d = &p.forecast.detail;
            assert_eq!(d.cutoff_data, Some(cycle - TimeDelta::days(1)));
            assert_eq!(d.path.len(), 30);
            assert_eq!(d.path[0].target_date, cycle);
            assert!(d.path.iter().all(|q| q.p10 <= q.p50 && q.p50 <= q.p90));
            assert_eq!(d.sumber_harga, "FUSI");
            let m = &d.model_terpilih;
            assert_eq!(m["kandidat"].as_array().map(Vec::len), Some(8));
            assert!(
                m["kandidat"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|c| c["menang"] == true)
                    .count()
                    == 1
            );
            assert!(m["jumlah_sampel_lapangan"].as_u64().unwrap() > 0);
            assert!(d.seri_sumber["crawler"].as_array().is_some_and(|a| a.len() == 90));
            assert!(d.kartu_kendala.as_array().is_some_and(|a| !a.is_empty()));
            assert_eq!(p.forecast.quantiles.len(), 3);
        }
        let spasial = &out.spasial["CBM-KRT"];
        assert!(spasial["n"].as_u64().unwrap() >= 3);
        assert!(spasial["moran_i"].is_number());
    }
}

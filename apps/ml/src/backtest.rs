//! Champion–challenger walk-forward backtest of one commodity, with every model refitted per fold.
//!
//! Folds: for each horizon `h` in {7, 14, 30} and fold `j` in 0..12 (0 = most recent), a block of seven daily
//! origins ending `anchor - h - 7j`, where `anchor` is the newest cutoff of the commodity's publishable series.
//! Local models (naive, weekly seasonal naive, Holt-Winters, SARIMAX) are refitted at every origin on the
//! series up to that origin. Pooled models (GBDT, ridge, spatial SAR) are fitted once per block on rows whose
//! target was observed by the block's first origin, then scored at each origin of the block. Nothing a model
//! sees at an origin postdates it.
//!
//! Selection: holding the last price is the reference. A challenger replaces it for a series only when, on the
//! points it shares with the reference (≥ 70% coverage), its horizon-balanced MAPE is at least 5% lower, it wins at
//! least two thirds of the (horizon × fold) blocks with at least [`MIN_BLOCKS`] blocks, **and** it is also at least
//! 5% better over all series of the commodity together ([`commodity_ratios`]). Daily origins overlap, so the four
//! weeks used before held little independent evidence: over 2024-12..2026-12 the winners they picked were worse than
//! the last price in every commodity (docs/arch/PIPELINE-DATA-ML.md).

use std::collections::BTreeMap;

use ml_domain::constants::{
    INFERENCE_MIN_COVERAGE, INFERENCE_SEASON_PERIOD, MIN_BASELINE_MARGIN,
};
use ml_domain::enums::ModelFamily;
use ml_features::panel::{CommodityPanel, FEATURE_NAMES, N_FEATURES, feature_index};
use ml_models::boosting::{BoosterParams, QuantileBooster};
use ml_models::forecasting::{fit_smoothing_params, forecast_smoothing_path};
use ml_models::linear::RidgeRegression;
use ml_models::registry::registration;
use ml_models::sarimax::{fit_sarimax, predict_sarimax};
use ml_models::spatial::{SarNeighbour, SarRow, SpatialSarModel};
use serde::Serialize;

pub const HORIZONS: [usize; 3] = [7, 14, 30];
pub const MAX_HORIZON: usize = 30;
pub const ORIGINS_PER_FOLD: usize = 7;
/// Weeks of origins a selection looks back on.
pub const N_FOLDS: usize = 12;
/// Blocks a challenger must have been scored on: half of all horizons × folds.
pub const MIN_BLOCKS: usize = HORIZONS.len() * N_FOLDS / 2;
const RIDGE_LAMBDA: f64 = 0.1;
const SAR_KAPPA: f64 = 1.0;
const SAR_LAMBDA: f64 = 0.1;
/// Share of SAR training rows that must have a neighbour with prices, or the model is not spatial.
const SAR_MIN_LINKED_SHARE: f64 = 0.3;
const CORRELATION_WINDOW_DAYS: usize = 30;
/// Newest days of a series the local models are fitted on.
const LOCAL_WINDOW_DAYS: usize = 400;
pub const BOOSTER: BoosterParams = BoosterParams {
    n_trees: 30,
    learning_rate: 0.1,
    max_depth: 3,
    min_samples_leaf: 15,
    n_bins: 32,
};

/// How the pooled models are trained.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ModelOptions {
    /// Days of history a pooled model trains on.
    pub window_days: usize,
    /// Rows beyond this are thinned (daily rows are strongly autocorrelated): by a fixed stride, or in proportion
    /// to their weight when one of the options below gives rows different weights.
    pub max_rows: usize,
    /// Age in days at which a row counts half as much as the newest; `None` weighs all rows the same.
    pub half_life_days: Option<f64>,
    /// How much more a row counts when its target day is near a big day.
    pub event_weight: f64,
    /// Whether the models see the calendar of the target day (`kal_t_*`, and future values for SARIMAX).
    pub target_calendar: bool,
    pub disaster: DisasterTreatment,
}

/// What the pooled models do with days of an emergency response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DisasterTreatment {
    /// Trained on like any other day.
    Abaikan,
    /// The phase, its age and the phase of the neighbours are features.
    Fitur,
    /// Rows with an emergency at the origin or the target count less.
    BobotRendah,
}

impl DisasterTreatment {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_uppercase().as_str() {
            "ABAIKAN" => Some(Self::Abaikan),
            "FITUR" => Some(Self::Fitur),
            "BOBOT_RENDAH" => Some(Self::BobotRendah),
            _ => None,
        }
    }
}

/// Weight of an emergency row under [`DisasterTreatment::BobotRendah`].
const EMERGENCY_WEIGHT: f64 = 0.2;
/// Days either side of a big day whose targets get [`ModelOptions::event_weight`].
pub const EVENT_WINDOW_DAYS: i64 = 7;

impl ModelOptions {
    /// The options live cycles use: a long history with recency weights and more weight near big days. The calendar
    /// of the target day and the disaster treatments did not improve the evaluation of 2026-12-23
    /// (docs/arch/PIPELINE-DATA-ML.md) and stay off.
    pub fn terpilih() -> Self {
        Self {
            window_days: 900,
            max_rows: 3_000,
            half_life_days: Some(180.0),
            event_weight: 3.0,
            ..Self::default()
        }
    }

    /// Whether the models may use a feature.
    fn allows(&self, name: &str) -> bool {
        if name.starts_with("kal_t_") {
            self.target_calendar
        } else if name.starts_with("ben_") {
            self.disaster == DisasterTreatment::Fitur
        } else {
            true
        }
    }

    fn weighted(&self) -> bool {
        self.half_life_days.is_some()
            || (self.event_weight - 1.0).abs() > 1e-9
            || self.disaster == DisasterTreatment::BobotRendah
    }

    /// Weight of the row (`s`, `t`) of horizon `h` in a fit whose newest origin is `newest`.
    fn weight(&self, panel: &CommodityPanel, s: usize, t: usize, h: usize, newest: usize) -> f64 {
        let mut w = self.half_life_days.map_or(1.0, |hl| {
            0.5_f64.powf(newest.saturating_sub(t) as f64 / hl.max(1.0))
        });
        if panel.calendar[s].near_big_day(panel.date(t + h), EVENT_WINDOW_DAYS) {
            w *= self.event_weight;
        }
        if self.disaster == DisasterTreatment::BobotRendah
            && [t, t + h]
                .iter()
                .any(|&d| panel.emergency[s].get(d) == Some(&true))
        {
            w *= EMERGENCY_WEIGHT;
        }
        w
    }
}

/// Positions of at most `max` rows, each kept with a probability proportional to its weight (never above 1).
/// Systematic and without randomness: the same weights always keep the same rows, spread over the whole list.
fn weighted_positions(weights: &[f64], max: usize) -> Vec<usize> {
    let expected = |scale: f64| -> f64 { weights.iter().map(|w| (w * scale).min(1.0)).sum() };
    // A row of weight 1 is kept when there is room for all; otherwise the largest scale that fits.
    let mut scale = 1.0;
    if expected(scale) > max as f64 {
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..40 {
            scale = 0.5 * (lo + hi);
            if expected(scale) > max as f64 {
                hi = scale;
            } else {
                lo = scale;
            }
        }
        scale = lo;
    }
    let (mut acc, mut kept) = (0.0_f64, Vec::with_capacity(max.min(weights.len())));
    for (i, w) in weights.iter().enumerate() {
        let next = acc + (w * scale).min(1.0);
        if next.floor() > acc.floor() {
            kept.push(i);
        }
        acc = next;
    }
    kept
}

impl Default for ModelOptions {
    fn default() -> Self {
        Self {
            window_days: 150,
            max_rows: 2_000,
            half_life_days: None,
            event_weight: 1.0,
            target_calendar: false,
            disaster: DisasterTreatment::Abaikan,
        }
    }
}

/// Methods compared for every series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Candidate {
    Naive,
    SeasonalNaive,
    HoltWinters,
    Sarimax,
    Gbdt,
    RidgeEts,
    SpatialSar,
    /// [`blend`]: what is published when no challenger beats the last price.
    Gabungan,
}

impl Candidate {
    pub const ALL: [Self; 8] = [
        Self::Naive,
        Self::SeasonalNaive,
        Self::HoltWinters,
        Self::Sarimax,
        Self::Gbdt,
        Self::RidgeEts,
        Self::SpatialSar,
        Self::Gabungan,
    ];

    pub const fn family(self) -> ModelFamily {
        match self {
            Self::Naive => ModelFamily::Naive,
            Self::SeasonalNaive => ModelFamily::SeasonalNaive,
            Self::HoltWinters => ModelFamily::HoltWinters,
            Self::Sarimax => ModelFamily::Sarimax,
            Self::Gbdt => ModelFamily::HgbQuantile,
            Self::RidgeEts => ModelFamily::RidgeEtsEnsemble,
            Self::SpatialSar => ModelFamily::SpatialSar,
            Self::Gabungan => ModelFamily::Gabungan,
        }
    }

    pub const fn is_baseline(self) -> bool {
        matches!(self, Self::Naive | Self::SeasonalNaive)
    }

    /// Minimum history (local) or training rows (pooled), from the model registry.
    pub fn min_observations(self) -> usize {
        registration(self.family()).map_or(usize::MAX, |r| r.min_observations)
    }
}

/// Models whose predicted changes [`blend`] averages: together they read the price trend, the calendar of big days,
/// the weather, the neighbours and the BPS indicators.
pub const BLENDED: [Candidate; 3] = [Candidate::Gbdt, Candidate::RidgeEts, Candidate::SpatialSar];
/// Share of the mean predicted change that is kept. Over December 2024 to December 2026 the full change errs 5.8%,
/// half of it 5.5% and the last price 5.4% (docs/arch/PIPELINE-DATA-ML.md).
pub const BLEND_SHARE: f64 = 0.5;

/// Last price moved by half the mean change that all [`BLENDED`] models predict (log price); `None` without one.
pub fn blend(last_log: f64, preds: [Option<f64>; BLENDED.len()]) -> Option<f64> {
    let mut change = 0.0;
    for p in preds {
        change += p? - last_log;
    }
    Some(last_log + BLEND_SHARE * change / BLENDED.len() as f64)
}

/// One out-of-sample forecast in log price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvalPoint {
    pub h: usize,
    pub fold: usize,
    pub origin: usize,
    pub pred_log: f64,
    pub actual_log: f64,
}

impl EvalPoint {
    pub fn key(&self) -> (usize, usize, usize) {
        (self.h, self.fold, self.origin)
    }

    /// Absolute percentage error on the price.
    pub fn ape(&self) -> f64 {
        let (p, a) = (self.pred_log.exp(), self.actual_log.exp());
        (p - a).abs() / a * 100.0
    }
}

/// A block of origins sharing one pooled fit.
#[derive(Debug, Clone, PartialEq)]
pub struct FoldBlock {
    pub h: usize,
    pub fold: usize,
    pub origins: Vec<usize>,
    /// Pooled training uses rows whose target day is at most this day.
    pub train_end: usize,
}

pub fn fold_blocks(anchor: usize) -> Vec<FoldBlock> {
    let mut out = Vec::new();
    for h in HORIZONS {
        for fold in 0..N_FOLDS {
            let Some(last) = anchor.checked_sub(h + ORIGINS_PER_FOLD * fold) else {
                continue;
            };
            let Some(first) = (last + 1).checked_sub(ORIGINS_PER_FOLD).filter(|f| *f >= 1) else {
                continue;
            };
            out.push(FoldBlock {
                h,
                fold,
                origins: (first..=last).collect(),
                train_end: first,
            });
        }
    }
    out
}

/// Out-of-sample scores (horizon-balanced MAPE, MAE and RMSE in Rp; R² on price levels).
#[derive(Debug, Clone, PartialEq)]
pub struct Scores {
    pub mape: f64,
    pub mae: f64,
    pub rmse: f64,
    pub r2: Option<f64>,
    pub n_points: usize,
    pub n_fold: usize,
    /// h -> (MAPE %, MAE Rp, RMSE Rp, points)
    pub per_h: BTreeMap<usize, (f64, f64, f64, usize)>,
}

pub fn score(points: &[EvalPoint]) -> Option<Scores> {
    if points.is_empty() {
        return None;
    }
    let mut by_h: BTreeMap<usize, Vec<&EvalPoint>> = BTreeMap::new();
    for p in points {
        by_h.entry(p.h).or_default().push(p);
    }
    let per_h: BTreeMap<usize, (f64, f64, f64, usize)> = by_h
        .iter()
        .map(|(h, pts)| {
            let n = pts.len() as f64;
            let ape = pts.iter().map(|p| p.ape()).sum::<f64>() / n;
            let abs = pts
                .iter()
                .map(|p| (p.pred_log.exp() - p.actual_log.exp()).abs())
                .sum::<f64>()
                / n;
            let sq = pts
                .iter()
                .map(|p| (p.pred_log.exp() - p.actual_log.exp()).powi(2))
                .sum::<f64>()
                / n;
            (*h, (ape, abs, sq.sqrt(), pts.len()))
        })
        .collect();
    let k = per_h.len() as f64;
    let actual: Vec<f64> = points.iter().map(|p| p.actual_log.exp()).collect();
    let mean = actual.iter().sum::<f64>() / actual.len() as f64;
    let sst: f64 = actual.iter().map(|a| (a - mean).powi(2)).sum();
    let sse: f64 = points
        .iter()
        .map(|p| (p.pred_log.exp() - p.actual_log.exp()).powi(2))
        .sum();
    let mut blocks: Vec<(usize, usize)> = points.iter().map(|p| (p.h, p.fold)).collect();
    blocks.sort_unstable();
    blocks.dedup();
    Some(Scores {
        mape: per_h.values().map(|v| v.0).sum::<f64>() / k,
        mae: per_h.values().map(|v| v.1).sum::<f64>() / k,
        rmse: per_h.values().map(|v| v.2).sum::<f64>() / k,
        r2: (sst > 1e-9 && points.len() >= 3).then(|| 1.0 - sse / sst),
        n_points: points.len(),
        n_fold: blocks.len(),
        per_h,
    })
}

/// Champion of one series and how every candidate fared.
#[derive(Debug, Clone)]
pub struct Selection {
    pub champion: Candidate,
    pub baseline: Candidate,
    pub scores: BTreeMap<Candidate, Scores>,
    /// MAPE of a challenger over the baseline's on their shared points.
    pub ratio: BTreeMap<Candidate, f64>,
}

pub const METODE_SELEKSI: &str = "walk-forward 12 lipatan × h=7/14/30, 7 titik asal per lipatan, refit tiap lipatan; \
     pemenang = MAPE luar-sampel seimbang-horizon terendah yang ≥5% lebih baik dari harga terakhir, menang di \
     ≥2/3 blok lipatan×horizon, cakupan ≥70%, dan ≥5% lebih baik juga pada gabungan semua daerah komoditas itu";

/// Points of a challenger and of the baseline per (horizon, fold) block.
type BlockPairs<'a> = BTreeMap<(usize, usize), (Vec<&'a EvalPoint>, Vec<&'a EvalPoint>)>;

fn mape_on(points: &[&EvalPoint]) -> f64 {
    let mut by_h: BTreeMap<usize, (f64, usize)> = BTreeMap::new();
    for p in points {
        let e = by_h.entry(p.h).or_insert((0.0, 0));
        e.0 += p.ape();
        e.1 += 1;
    }
    by_h.values().map(|(s, n)| s / *n as f64).sum::<f64>() / by_h.len().max(1) as f64
}

/// MAPE of every challenger over that of the last price, on their shared points of all given series together.
pub fn commodity_ratios<'a>(
    series: impl Iterator<Item = &'a BTreeMap<Candidate, Vec<EvalPoint>>>,
) -> BTreeMap<Candidate, f64> {
    let mut pairs: BTreeMap<Candidate, (Vec<&EvalPoint>, Vec<&EvalPoint>)> = BTreeMap::new();
    for points in series {
        let base: BTreeMap<_, &EvalPoint> = points
            .get(&Candidate::Naive)
            .into_iter()
            .flatten()
            .map(|p| (p.key(), p))
            .collect();
        for (c, own) in points.iter().filter(|(c, _)| !c.is_baseline()) {
            let e = pairs.entry(*c).or_default();
            for p in own {
                if let Some(b) = base.get(&p.key()) {
                    e.0.push(p);
                    e.1.push(b);
                }
            }
        }
    }
    pairs
        .into_iter()
        .filter(|(_, (a, _))| !a.is_empty())
        .map(|(c, (a, b))| (c, mape_on(&a) / mape_on(&b).max(1e-9)))
        .collect()
}

/// Champion of one series; `commodity` holds the ratios of [`commodity_ratios`] over its commodity.
pub fn select(
    points: &BTreeMap<Candidate, Vec<EvalPoint>>,
    commodity: &BTreeMap<Candidate, f64>,
) -> Selection {
    let scores: BTreeMap<Candidate, Scores> =
        points.iter().filter_map(|(c, p)| Some((*c, score(p)?))).collect();
    let keyed = |c: Candidate| -> BTreeMap<(usize, usize, usize), &EvalPoint> {
        points
            .get(&c)
            .into_iter()
            .flatten()
            .map(|p| (p.key(), p))
            .collect()
    };
    let baseline = Candidate::Naive;
    let base = keyed(baseline);
    let mut ratio = BTreeMap::new();
    let mut eligible: Vec<(Candidate, f64, f64)> = Vec::new();
    for c in Candidate::ALL.into_iter().filter(|c| !c.is_baseline()) {
        let mine = keyed(c);
        let shared: Vec<(usize, usize, usize)> =
            mine.keys().filter(|k| base.contains_key(*k)).copied().collect();
        if shared.is_empty() || base.is_empty() {
            continue;
        }
        let a: Vec<&EvalPoint> = shared.iter().map(|k| mine[k]).collect();
        let b: Vec<&EvalPoint> = shared.iter().map(|k| base[k]).collect();
        let r = mape_on(&a) / mape_on(&b).max(1e-9);
        ratio.insert(c, r);
        let mut blocks: BlockPairs<'_> = BTreeMap::new();
        for k in &shared {
            let e = blocks.entry((k.0, k.1)).or_default();
            e.0.push(mine[k]);
            e.1.push(base[k]);
        }
        let wins = blocks.values().filter(|(m, b)| mape_on(m) < mape_on(b)).count();
        let coverage = shared.len() as f64 / base.len() as f64;
        let consistent = blocks.len() >= MIN_BLOCKS && wins * 3 >= blocks.len() * 2;
        let most = 1.0 - MIN_BASELINE_MARGIN;
        let proven = commodity.get(&c).is_some_and(|k| *k <= most);
        if coverage >= INFERENCE_MIN_COVERAGE && consistent && proven && r <= most {
            let rmse = scores.get(&c).map_or(f64::INFINITY, |s| s.rmse);
            eligible.push((c, r, rmse));
        }
    }
    eligible.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
    Selection {
        champion: eligible.first().map_or(baseline, |e| e.0),
        baseline,
        scores,
        ratio,
    }
}

/// Forecast paths (log price, steps 1..=30) of the local models at one origin.
#[derive(Debug, Clone, Default)]
pub struct LocalPaths {
    pub naive: Option<f64>,
    pub seasonal: Option<Vec<f64>>,
    pub hw: Option<Vec<f64>>,
    pub sarimax: Option<Vec<f64>>,
}

impl LocalPaths {
    pub fn path(&self, c: Candidate) -> Option<Vec<f64>> {
        match c {
            Candidate::Naive => self.naive.map(|v| vec![v; MAX_HORIZON]),
            Candidate::SeasonalNaive => self.seasonal.clone(),
            Candidate::HoltWinters => self.hw.clone(),
            Candidate::Sarimax => self.sarimax.clone(),
            _ => None,
        }
    }
}

fn to_log(values: &[f64]) -> Vec<f64> {
    values.iter().map(|v| v.max(1.0).ln()).collect()
}

/// Refit the local models on `prices` (oldest first, ending at the origin).
pub fn local_paths(prices: &[f64], exog: Option<&[Vec<f64>]>, future: Option<&[Vec<f64>]>) -> LocalPaths {
    let n = prices.len();
    let Some(&last) = prices.last() else {
        return LocalPaths::default();
    };
    let mut out = LocalPaths {
        naive: Some(last.max(1.0).ln()),
        ..LocalPaths::default()
    };
    let unit = ml_models::forecasting::SmoothingParams {
        alpha: 0.5,
        beta: 0.05,
        gamma: 0.0,
        phi: 0.95,
    };
    if n >= Candidate::SeasonalNaive
        .min_observations()
        .max(INFERENCE_SEASON_PERIOD)
    {
        out.seasonal = forecast_smoothing_path("seasonal_naive", prices, unit, MAX_HORIZON)
            .ok()
            .map(|t| to_log(&t.values));
    }
    if n >= Candidate::HoltWinters.min_observations() {
        out.hw = fit_smoothing_params(prices, true)
            .and_then(|p| forecast_smoothing_path("holt_winters", prices, p, MAX_HORIZON))
            .ok()
            .map(|t| to_log(&t.values));
    }
    if n >= Candidate::Sarimax.min_observations() {
        out.sarimax = fit_sarimax(prices, exog).ok().map(|p| {
            predict_sarimax(&p, MAX_HORIZON, future)
                .into_iter()
                .map(|q| q.1.max(1.0).ln())
                .collect()
        });
    }
    out
}

/// Feature columns a pooled model uses and the medians that fill their gaps.
#[derive(Debug, Clone, PartialEq)]
pub struct Design {
    pub cols: Vec<usize>,
    pub fill: Vec<f64>,
}

impl Design {
    /// Keep columns observed in training that vary once gaps are filled with the training median.
    fn from_rows(rows: &[[f64; N_FEATURES]], opts: &ModelOptions) -> Self {
        let mut cols = Vec::new();
        let mut fill = Vec::new();
        for (c, name) in FEATURE_NAMES.iter().enumerate() {
            let mut vals: Vec<f64> = rows.iter().map(|r| r[c]).filter(|v| v.is_finite()).collect();
            if vals.is_empty() || !opts.allows(name) {
                continue;
            }
            vals.sort_by(f64::total_cmp);
            let med = vals[vals.len() / 2];
            // Gaps are filled with the median, so only observed variation counts.
            if vals.iter().any(|v| (v - med).abs() > 1e-12) {
                cols.push(c);
                fill.push(med);
            }
        }
        Self { cols, fill }
    }

    pub fn row(&self, f: &[f64; N_FEATURES]) -> Vec<f64> {
        self.cols
            .iter()
            .zip(&self.fill)
            .map(|(&c, &m)| if f[c].is_finite() { f[c] } else { m })
            .collect()
    }
}

/// Pooled models of one horizon fitted on one training window.
#[derive(Debug, Clone)]
pub struct PooledFit {
    pub h: usize,
    pub n_rows: usize,
    pub design: Design,
    pub gbdt: Option<QuantileBooster>,
    pub gbdt_lo: Option<QuantileBooster>,
    pub gbdt_hi: Option<QuantileBooster>,
    pub ridge: Option<RidgeRegression>,
    pub sar: Option<SpatialSarModel>,
    /// Correlation of daily returns between series over the 30 days before the training end.
    pub corr: Vec<Vec<f64>>,
}

fn feat(f: &[f64; N_FEATURES], name: &str) -> f64 {
    feature_index(name)
        .map(|i| f[i])
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

fn correlation(a: &[Option<f64>], b: &[Option<f64>]) -> f64 {
    let pairs: Vec<(f64, f64)> = a
        .iter()
        .zip(b)
        .filter_map(|(x, y)| Some(((*x)?, (*y)?)))
        .collect();
    if pairs.len() < 10 {
        return 0.0;
    }
    let n = pairs.len() as f64;
    let (mx, my) = (
        pairs.iter().map(|p| p.0).sum::<f64>() / n,
        pairs.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let cov: f64 = pairs.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let vx: f64 = pairs.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let vy: f64 = pairs.iter().map(|p| (p.1 - my).powi(2)).sum();
    if vx <= 1e-18 || vy <= 1e-18 {
        0.0
    } else {
        (cov / (vx * vy).sqrt()).clamp(-1.0, 1.0)
    }
}

impl PooledFit {
    /// What the models see of series `s` at origin `t`: the same row, columns and gap filling in training,
    /// prediction and explanation.
    pub fn input(&self, panel: &CommodityPanel, s: usize, t: usize) -> Vec<f64> {
        self.design.row(&panel.row(s, t, self.h))
    }

    /// SAR inputs of series `s` at day `t`: own lags, neighbours' lags, neighbour surplus and disruptions.
    pub fn sar_row(&self, panel: &CommodityPanel, s: usize, t: usize) -> SarRow {
        let f = &panel.features[s][t];
        let neighbours = panel.neighbours[s][t]
            .iter()
            .map(|&(j, w)| {
                let g = &panel.features[j][t];
                SarNeighbour {
                    kode: panel.regencies[j].clone(),
                    weight: w,
                    correlation: self.corr.get(s).and_then(|r| r.get(j)).copied().unwrap_or(0.0),
                    lagged: vec![feat(g, "tren_r1"), feat(g, "tren_r7")],
                }
            })
            .collect();
        SarRow {
            own: vec![feat(f, "tren_r1"), feat(f, "tren_r7"), feat(f, "tren_r14")],
            neighbours,
            exog: vec![
                feat(f, "tet_surplus"),
                feat(f, "ner_surplus"),
                feat(f, "log_gangguan") + feat(f, "log_gangguan_tetangga"),
            ],
        }
    }

    pub fn gbdt_pred(&self, panel: &CommodityPanel, s: usize, t: usize) -> Option<f64> {
        Some(self.gbdt.as_ref()?.predict_one(&self.input(panel, s, t)))
    }

    pub fn ridge_pred(&self, panel: &CommodityPanel, s: usize, t: usize) -> Option<f64> {
        Some(self.ridge.as_ref()?.predict_one(&self.input(panel, s, t)))
    }

    pub fn sar_pred(&self, panel: &CommodityPanel, s: usize, t: usize) -> Option<f64> {
        Some(self.sar.as_ref()?.predict(&self.sar_row(panel, s, t)))
    }
}

/// Fit the pooled models of horizon `h` on every series' rows whose target day is at most `train_end`.
pub fn fit_pooled(
    panel: &CommodityPanel,
    h: usize,
    train_end: usize,
    quantiles: bool,
    opts: &ModelOptions,
) -> Option<PooledFit> {
    let hi = train_end.checked_sub(h)?;
    let lo = hi.saturating_sub(opts.window_days).max(1);
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    for s in 0..panel.regencies.len() {
        for t in lo..=hi {
            if let Some(y) = panel.target(s, t, h) {
                rows.push((s, t));
                targets.push(y);
            }
        }
    }
    let stride = rows.len().div_ceil(opts.max_rows).max(1);
    if opts.weighted() {
        let weights: Vec<f64> = rows
            .iter()
            .map(|&(s, t)| opts.weight(panel, s, t, h, hi))
            .collect();
        let kept = weighted_positions(&weights, opts.max_rows);
        rows = kept.iter().map(|&i| rows[i]).collect();
        targets = kept.iter().map(|&i| targets[i]).collect();
    } else if stride > 1 {
        rows = rows.into_iter().step_by(stride).collect();
        targets = targets.into_iter().step_by(stride).collect();
    }
    let min_rows = Candidate::Gbdt.min_observations();
    if rows.len() < min_rows.min(Candidate::SpatialSar.min_observations()) {
        return None;
    }
    let from = train_end.saturating_sub(CORRELATION_WINDOW_DAYS);
    let returns: Vec<Vec<Option<f64>>> = (0..panel.regencies.len())
        .map(|s| panel.returns(s, from, train_end))
        .collect();
    let corr: Vec<Vec<f64>> = returns
        .iter()
        .map(|a| returns.iter().map(|b| correlation(a, b)).collect())
        .collect();

    let full: Vec<[f64; N_FEATURES]> = rows.iter().map(|&(s, t)| panel.row(s, t, h)).collect();
    let design = Design::from_rows(&full, opts);
    let x: Vec<Vec<f64>> = full.iter().map(|f| design.row(f)).collect();
    let enough = rows.len() >= min_rows && !design.cols.is_empty();
    let boost = |q: f64| {
        enough
            .then(|| QuantileBooster::fit(&x, &targets, q, BOOSTER).ok())
            .flatten()
    };
    let gbdt = boost(0.5);
    let (gbdt_lo, gbdt_hi) = if quantiles && gbdt.is_some() {
        (boost(0.1), boost(0.9))
    } else {
        (None, None)
    };
    let ridge = (rows.len() >= Candidate::RidgeEts.min_observations() && !design.cols.is_empty())
        .then(|| RidgeRegression::fit(&x, &targets, RIDGE_LAMBDA).ok())
        .flatten();

    let mut fit = PooledFit {
        h,
        n_rows: rows.len(),
        design,
        gbdt,
        gbdt_lo,
        gbdt_hi,
        ridge,
        sar: None,
        corr,
    };
    let sar_rows: Vec<SarRow> = rows.iter().map(|&(s, t)| fit.sar_row(panel, s, t)).collect();
    let linked = sar_rows.iter().filter(|r| !r.neighbours.is_empty()).count();
    if rows.len() >= Candidate::SpatialSar.min_observations()
        && linked as f64 >= SAR_MIN_LINKED_SHARE * rows.len() as f64
    {
        fit.sar = SpatialSarModel::fit(&sar_rows, &targets, SAR_KAPPA, SAR_LAMBDA).ok();
    }
    Some(fit)
}

/// Calendar of `day` for SARIMAX, as known on `asof`.
fn sarimax_calendar(panel: &CommodityPanel, s: usize, day: usize, asof: usize) -> [f64; 3] {
    let (day, asof) = (panel.date(day), panel.date(asof));
    let v = &panel.calendar[s];
    let known = |x: f64| if x.is_finite() { x } else { 0.0 };
    [
        known(v.menjelang(day, asof)),
        known(v.sesudah(day, asof)),
        f64::from(v.ramadan(day, asof)),
    ]
}

/// Exogenous columns SARIMAX estimates against (rain anomaly, disruptions and, with the option, the calendar);
/// `None` when they never vary.
pub fn sarimax_exog(
    panel: &CommodityPanel,
    s: usize,
    from: usize,
    to: usize,
    calendar: bool,
) -> Option<Vec<Vec<f64>>> {
    let rows: Vec<Vec<f64>> = (from..=to)
        .map(|t| {
            let f = &panel.features[s][t];
            let mut row = vec![
                feat(f, "cuaca_hujan_anomali"),
                feat(f, "log_gangguan") + feat(f, "log_gangguan_tetangga"),
            ];
            if calendar {
                row.extend(sarimax_calendar(panel, s, t, t));
            }
            row
        })
        .collect();
    let first = rows.first()?.clone();
    rows.iter()
        .any(|r| r.iter().zip(&first).any(|(a, b)| (a - b).abs() > 1e-12))
        .then_some(rows)
}

/// Future exogenous rows from origin `o` for [`predict_sarimax`]. The model is fitted on daily changes, so a row is
/// the change of that day: known for the calendar, none for rain and disruptions.
pub fn sarimax_future(panel: &CommodityPanel, s: usize, o: usize) -> Vec<Vec<f64>> {
    let mut before = sarimax_calendar(panel, s, o, o);
    (1..=MAX_HORIZON)
        .map(|k| {
            let now = sarimax_calendar(panel, s, o + k, o);
            let mut row = vec![0.0, 0.0];
            row.extend(now.iter().zip(&before).map(|(a, b)| a - b));
            before = now;
            row
        })
        .collect()
}

/// First panel day of a series.
pub fn series_start(panel: &CommodityPanel, s: usize) -> Option<usize> {
    panel.log_price[s].iter().position(Option::is_some)
}

/// Local paths of series `s` refitted at origin `o`.
pub fn local_paths_at(panel: &CommodityPanel, s: usize, o: usize, calendar: bool) -> LocalPaths {
    let Some(start) = series_start(panel, s).filter(|st| *st <= o) else {
        return LocalPaths::default();
    };
    // A longer history is for the pooled models; a local model keeps the window it always had.
    let start = start.max((o + 1).saturating_sub(LOCAL_WINDOW_DAYS));
    let prices: Vec<f64> = (start..=o)
        .filter_map(|t| panel.log_price[s][t].map(f64::exp))
        .collect();
    let exog = sarimax_exog(panel, s, start, o, calendar).filter(|e| e.len() == prices.len());
    let future = (calendar && exog.is_some()).then(|| sarimax_future(panel, s, o));
    local_paths(&prices, exog.as_deref(), future.as_deref())
}

/// Backtest output of one commodity.
#[derive(Debug, Clone, Default)]
pub struct Backtest {
    /// Per evaluated series: points of every candidate.
    pub points: BTreeMap<usize, BTreeMap<Candidate, Vec<EvalPoint>>>,
    /// Points of the ridge component of the ensemble.
    pub ridge_points: BTreeMap<usize, Vec<EvalPoint>>,
    /// Final ensemble weights (ridge, Holt-Winters) per series.
    pub ensemble_weights: BTreeMap<usize, (f64, f64)>,
}

/// Ensemble weights ∝ 1 / MAPE of each component on `points` (equal when either is missing).
fn ensemble_weights(ridge: &[&EvalPoint], hw: &[&EvalPoint]) -> (f64, f64) {
    if ridge.is_empty() || hw.is_empty() {
        return (0.5, 0.5);
    }
    let (r, h) = (1.0 / mape_on(ridge).max(1e-6), 1.0 / mape_on(hw).max(1e-6));
    (r / (r + h), h / (r + h))
}

/// Fits already made on a panel. Replaying many anchors on one panel meets the same blocks and origins again.
#[derive(Debug, Default)]
pub struct FitCache {
    /// (horizon, training end) -> pooled fit without quantile models.
    pooled: BTreeMap<(usize, usize), Option<PooledFit>>,
    local: BTreeMap<(usize, usize), LocalPaths>,
}

/// Backtest every candidate on the publishable series `evaluate` of the commodity.
pub fn run_backtest(
    panel: &CommodityPanel,
    evaluate: &[usize],
    anchor: usize,
    opts: &ModelOptions,
) -> Backtest {
    run_backtest_cached(panel, evaluate, anchor, opts, &mut FitCache::default())
}

/// [`run_backtest`] with fits kept in `cache`, which must only be reused with the same panel and options.
pub fn run_backtest_cached(
    panel: &CommodityPanel,
    evaluate: &[usize],
    anchor: usize,
    opts: &ModelOptions,
    cache: &mut FitCache,
) -> Backtest {
    let blocks = fold_blocks(anchor);
    let mut bt = Backtest::default();
    let FitCache { pooled: pooled_cache, local: local_cache } = cache;
    let push = |bt: &mut Backtest, s: usize, c: Candidate, p: EvalPoint| {
        bt.points.entry(s).or_default().entry(c).or_default().push(p);
    };
    for block in &blocks {
        let pooled = &*pooled_cache
            .entry((block.h, block.train_end))
            .or_insert_with(|| fit_pooled(panel, block.h, block.train_end, false, opts));
        for &s in evaluate {
            for &o in &block.origins {
                let (Some(lp), Some(target)) = (panel.log_price[s][o], panel.target(s, o, block.h)) else {
                    continue;
                };
                let point = |pred_log: f64| EvalPoint {
                    h: block.h,
                    fold: block.fold,
                    origin: o,
                    pred_log,
                    actual_log: lp + target,
                };
                let local = local_cache
                    .entry((s, o))
                    .or_insert_with(|| local_paths_at(panel, s, o, opts.target_calendar))
                    .clone();
                for c in [
                    Candidate::Naive,
                    Candidate::SeasonalNaive,
                    Candidate::HoltWinters,
                    Candidate::Sarimax,
                ] {
                    if let Some(v) = local.path(c).and_then(|p| p.get(block.h - 1).copied()) {
                        push(&mut bt, s, c, point(v));
                    }
                }
                if let Some(fit) = pooled {
                    if let Some(v) = fit.gbdt_pred(panel, s, o) {
                        push(&mut bt, s, Candidate::Gbdt, point(lp + v));
                    }
                    if let Some(v) = fit.sar_pred(panel, s, o) {
                        push(&mut bt, s, Candidate::SpatialSar, point(lp + v));
                    }
                    if let Some(v) = fit.ridge_pred(panel, s, o) {
                        bt.ridge_points.entry(s).or_default().push(point(lp + v));
                    }
                }
            }
        }
    }
    // Ensemble: each point weighs its components by their errors on targets already observed at its origin.
    for &s in evaluate {
        let ridge: Vec<EvalPoint> = bt.ridge_points.get(&s).cloned().unwrap_or_default();
        let hw: BTreeMap<(usize, usize, usize), EvalPoint> = bt
            .points
            .get(&s)
            .and_then(|m| m.get(&Candidate::HoltWinters))
            .into_iter()
            .flatten()
            .map(|p| (p.key(), *p))
            .collect();
        let pairs: Vec<(EvalPoint, EvalPoint)> = ridge
            .iter()
            .filter_map(|r| Some((*r, *hw.get(&r.key())?)))
            .collect();
        for (r, w) in &pairs {
            let older: Vec<&(EvalPoint, EvalPoint)> =
                pairs.iter().filter(|(x, _)| x.origin + x.h <= r.origin).collect();
            let (wr, wh) = ensemble_weights(
                &older.iter().map(|p| &p.0).collect::<Vec<_>>(),
                &older.iter().map(|p| &p.1).collect::<Vec<_>>(),
            );
            push(
                &mut bt,
                s,
                Candidate::RidgeEts,
                EvalPoint {
                    pred_log: wr * r.pred_log + wh * w.pred_log,
                    ..*r
                },
            );
        }
        let (all_r, all_h): (Vec<&EvalPoint>, Vec<&EvalPoint>) = pairs.iter().map(|(a, b)| (a, b)).unzip();
        bt.ensemble_weights.insert(s, ensemble_weights(&all_r, &all_h));

        let Some(m) = bt.points.get(&s) else { continue };
        let of = |c: Candidate| -> BTreeMap<(usize, usize, usize), f64> {
            m.get(&c).into_iter().flatten().map(|p| (p.key(), p.pred_log)).collect()
        };
        let parts = BLENDED.map(of);
        let blended: Vec<EvalPoint> = m
            .get(&Candidate::Naive)
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let preds = [0, 1, 2].map(|i| parts[i].get(&p.key()).copied());
                Some(EvalPoint { pred_log: blend(p.pred_log, preds)?, ..*p })
            })
            .collect();
        for p in blended {
            push(&mut bt, s, Candidate::Gabungan, p);
        }
    }
    bt
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeDelta};
    use ml_domain::calendar::{CalendarEvent, CalendarSnapshot, DisasterPhase, DisasterStage};
    use ml_features::calendar_index::CalendarIndex;
    use ml_features::panel::{PanelContext, SeriesInput, WeatherIndex, build_commodity_panel};
    use ml_features::region_graph::RegionGraph;

    fn panel_of(series: &[(&'static str, Vec<f64>)]) -> CommodityPanel {
        panel_with(series, &CalendarSnapshot::default())
    }

    fn panel_with(series: &[(&'static str, Vec<f64>)], snapshot: &CalendarSnapshot) -> CommodityPanel {
        let start = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let graph = RegionGraph::new(&[], &[]);
        let weather = WeatherIndex::default();
        let balances = BTreeMap::new();
        let macro_points = BTreeMap::new();
        let ctx = PanelContext {
            graph: &graph,
            weather: &weather,
            balances: &balances,
            macro_points: &macro_points,
            production_centres: &[],
            calendar: &CalendarIndex::new(snapshot),
            commodity_codes: &[],
        };
        let ages: Vec<Vec<f64>> = series.iter().map(|(_, v)| vec![0.0; v.len()]).collect();
        let gaps: Vec<Vec<Option<f64>>> = series.iter().map(|(_, v)| vec![None; v.len()]).collect();
        let shares: Vec<Vec<f64>> = series.iter().map(|(_, v)| vec![0.0; v.len()]).collect();
        let inputs: Vec<SeriesInput<'_>> = series
            .iter()
            .enumerate()
            .map(|(i, (k, v))| SeriesInput {
                regency: k,
                start: start + TimeDelta::days(0),
                log_prices: v,
                ages: &ages[i],
                field_gap: &gaps[i],
                field_share: &shares[i],
            })
            .collect();
        build_commodity_panel(&inputs, &ctx)
    }

    fn weekly(n: usize, noise_seed: u64) -> Vec<f64> {
        let mut s = noise_seed;
        (0..n)
            .map(|i| {
                s = s
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let noise = ((s >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.004;
                let season = [0.0, 0.01, 0.03, 0.06, 0.03, -0.02, -0.04][i % 7];
                10_000.0_f64.ln() + season + noise
            })
            .collect()
    }

    fn day(i: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 1).unwrap() + TimeDelta::days(i)
    }

    /// A big day on day 100 announced on day `known`, and an emergency on days 90-95 known on day 90.
    fn snapshot(known: i64) -> CalendarSnapshot {
        CalendarSnapshot {
            events: vec![CalendarEvent {
                seri: "IDULFITRI".into(),
                nama: "Idulfitri".into(),
                kategori: "LIBUR_NASIONAL".into(),
                hari_libur: true,
                mulai: day(100),
                selesai: day(100),
                diketahui: day(known),
                kabupaten: vec![],
                komoditas: vec![],
            }],
            phases: vec![DisasterPhase {
                bencana: "BANJIR".into(),
                bencana_mulai: day(90),
                kabupaten: "1171".into(),
                fase: DisasterStage::TanggapDarurat,
                mulai: day(90),
                selesai: Some(day(95)),
                diketahui: day(90),
            }],
            ..CalendarSnapshot::default()
        }
    }

    const WITH_CALENDAR: ModelOptions = ModelOptions {
        window_days: 150,
        max_rows: 2_000,
        half_life_days: None,
        event_weight: 1.0,
        target_calendar: true,
        disaster: DisasterTreatment::Fitur,
    };

    #[test]
    fn a_row_only_holds_what_was_known_at_its_origin() {
        let series = [("1171", weekly(130, 3))];
        let at = |f: &[f64; N_FEATURES], n: &str| f[feature_index(n).unwrap()];
        let panel = panel_with(&series, &snapshot(80));
        // Scheduled holiday at t + h: visible once announced, not a day earlier.
        assert_eq!(at(&panel.row(0, 86, 14), "kal_t_menjelang"), 1.0);
        assert_eq!(at(&panel.row(0, 79, 21), "kal_t_menjelang"), 0.0);
        // The disaster of day 90 is not in any row before it, although the target lies inside it.
        for t in 60..90 {
            assert_eq!(at(&panel.row(0, t, 7), "ben_fase"), 0.0, "hari {t}");
        }
        assert_eq!(at(&panel.row(0, 90, 7), "ben_fase"), 1.0);
        // The same history without the later calendar entries gives the same rows.
        let before = panel_with(
            &series,
            &CalendarSnapshot {
                phases: vec![],
                ..snapshot(80)
            },
        );
        let bits = |r: [f64; N_FEATURES]| r.map(f64::to_bits);
        assert_eq!(bits(panel.row(0, 89, 7)), bits(before.row(0, 89, 7)));
    }

    #[test]
    fn training_and_prediction_read_the_same_columns() {
        let panel = panel_with(
            &[("1171", weekly(130, 3)), ("1106", weekly(130, 5))],
            &snapshot(1),
        );
        let fit = fit_pooled(&panel, 7, 125, false, &WITH_CALENDAR).unwrap();
        let used: Vec<&str> = fit.design.cols.iter().map(|&c| FEATURE_NAMES[c]).collect();
        assert!(
            used.contains(&"kal_t_menjelang") && used.contains(&"ben_fase"),
            "{used:?}"
        );
        let input = fit.input(&panel, 0, 118);
        let row = panel.row(0, 118, 7);
        for (value, (&c, &fill)) in input.iter().zip(fit.design.cols.iter().zip(&fit.design.fill)) {
            assert_eq!(
                *value,
                if row[c].is_finite() { row[c] } else { fill },
                "{}",
                FEATURE_NAMES[c]
            );
        }
        // Switched off, the same calendar changes nothing.
        let off = fit_pooled(&panel, 7, 125, false, &ModelOptions::default()).unwrap();
        assert!(
            off.design.cols.iter().all(|&c| {
                !FEATURE_NAMES[c].starts_with("kal_t_") && !FEATURE_NAMES[c].starts_with("ben_")
            })
        );
    }

    #[test]
    fn an_empty_calendar_still_trains() {
        let panel = panel_of(&[("1171", weekly(160, 3))]);
        let bt = run_backtest(&panel, &[0], 159, &WITH_CALENDAR);
        assert!(
            bt.points[&0].contains_key(&Candidate::Gbdt) && bt.points[&0].contains_key(&Candidate::Sarimax)
        );
    }

    #[test]
    fn heavy_rows_survive_thinning() {
        let weights: Vec<f64> = (0..1_000)
            .map(|i| if i % 100 == 0 { 50.0 } else { 1.0 })
            .collect();
        let kept = weighted_positions(&weights, 100);
        assert!((95..=100).contains(&kept.len()), "{}", kept.len());
        assert!(
            (0..1_000).step_by(100).all(|i| kept.contains(&i)),
            "semua baris berbobot besar tetap ada"
        );
        assert_eq!(kept, weighted_positions(&weights, 100), "deterministik");
        assert_eq!(weighted_positions(&[1.0; 5], 10), [0, 1, 2, 3, 4]);
        assert!(weighted_positions(&[], 10).is_empty());
    }

    #[test]
    fn sarimax_gets_daily_changes_of_the_known_calendar() {
        let panel = panel_with(&[("1171", weekly(130, 3))], &snapshot(1));
        let future = sarimax_future(&panel, 0, 95);
        // Rising by 1/14 a day up to day 100, then falling back.
        assert!(
            (future[0][2] - 1.0 / 14.0).abs() < 1e-9 && future[5][2] < 0.0,
            "{future:?}"
        );
        assert!(future.iter().all(|r| r[0] == 0.0 && r[1] == 0.0));
        let unknown = panel_with(&[("1171", weekly(130, 3))], &snapshot(99));
        assert!(
            sarimax_future(&unknown, 0, 95)
                .iter()
                .flatten()
                .all(|v| *v == 0.0)
        );
    }

    #[test]
    fn folds_never_reach_past_the_anchor() {
        let blocks = fold_blocks(120);
        assert_eq!(blocks.len(), HORIZONS.len() * N_FOLDS);
        for b in &blocks {
            assert_eq!(b.origins.len(), ORIGINS_PER_FOLD);
            assert!(b.origins.iter().all(|o| o + b.h <= 120));
            assert_eq!(b.train_end, b.origins[0]);
        }
        assert!(fold_blocks(20).iter().all(|b| b.origins[0] >= 1));
    }

    #[test]
    fn weekly_pattern_makes_a_seasonal_model_the_champion() {
        let panel = panel_of(&[("1171", weekly(160, 3))]);
        let bt = run_backtest(&panel, &[0], 159, &ModelOptions::default());
        let sel = select(&bt.points[&0], &commodity_ratios(bt.points.values()));
        assert!(
            matches!(sel.champion, Candidate::HoltWinters | Candidate::Sarimax),
            "champion {:?}, scores {:?}",
            sel.champion,
            sel.scores.iter().map(|(c, s)| (*c, s.mape)).collect::<Vec<_>>()
        );
        let champ = &sel.scores[&sel.champion];
        let naive = &sel.scores[&Candidate::Naive];
        assert!(champ.mape < naive.mape, "{} vs {}", champ.mape, naive.mape);
        // Every candidate was scored out of sample on several blocks.
        assert!(sel.scores[&Candidate::HoltWinters].n_fold >= MIN_BLOCKS);
    }

    /// Points of a candidate whose error is `err` (fraction) on every origin of the given blocks.
    fn pts(blocks: &[(usize, usize)], err: impl Fn(usize, usize) -> f64) -> Vec<EvalPoint> {
        let mut out = Vec::new();
        for &(h, fold) in blocks {
            for origin in 0..ORIGINS_PER_FOLD {
                let e = err(h, fold);
                out.push(EvalPoint {
                    h,
                    fold,
                    origin,
                    pred_log: (100.0 * (1.0 + e)).ln(),
                    actual_log: 100.0_f64.ln(),
                });
            }
        }
        out
    }

    #[test]
    fn selection_requires_margin_consistency_and_coverage() {
        let blocks: Vec<(usize, usize)> = HORIZONS
            .iter()
            .flat_map(|&h| (0..N_FOLDS).map(move |f| (h, f)))
            .collect();
        let base = pts(&blocks, |_, _| 0.10);
        let select = |p: &BTreeMap<Candidate, Vec<EvalPoint>>| select(p, &commodity_ratios(std::iter::once(p)));
        // 3% better everywhere: inside the 5% margin, so the baseline stays.
        let close = BTreeMap::from([
            (Candidate::Naive, base.clone()),
            (Candidate::HoltWinters, pts(&blocks, |_, _| 0.097)),
        ]);
        assert_eq!(select(&close).champion, Candidate::Naive);
        // 20% better everywhere: the challenger wins with ratio 0.8.
        let clear = BTreeMap::from([
            (Candidate::Naive, base.clone()),
            (Candidate::HoltWinters, pts(&blocks, |_, _| 0.08)),
        ]);
        let sel = select(&clear);
        assert_eq!(sel.champion, Candidate::HoltWinters);
        assert!((sel.ratio[&Candidate::HoltWinters] - 0.8).abs() < 0.01);
        // Much better on average but in a third of the blocks: not consistent, the baseline stays.
        let lucky = pts(&blocks, |_, f| if f < N_FOLDS / 3 { 0.0 } else { 0.11 });
        let mixed = BTreeMap::from([(Candidate::Naive, base.clone()), (Candidate::Gbdt, lucky)]);
        assert_eq!(select(&mixed).champion, Candidate::Naive);
        // Better, but scored on only half of the baseline's points: not enough coverage.
        let few = pts(&blocks[..MIN_BLOCKS], |_, _| 0.05);
        let sparse = BTreeMap::from([(Candidate::Naive, base.clone()), (Candidate::SpatialSar, few)]);
        assert_eq!(select(&sparse).champion, Candidate::Naive);
        // Of two winners the lower ratio wins; the last price stays the reference.
        let both = BTreeMap::from([
            (Candidate::Naive, base.clone()),
            (Candidate::SeasonalNaive, pts(&blocks, |_, _| 0.09)),
            (Candidate::HoltWinters, pts(&blocks, |_, _| 0.08)),
            (Candidate::Gbdt, pts(&blocks, |_, _| 0.06)),
        ]);
        let sel = select(&both);
        assert_eq!(
            (sel.champion, sel.baseline),
            (Candidate::Gbdt, Candidate::Naive)
        );
        // Four good weeks are not enough evidence.
        let month: Vec<(usize, usize)> = blocks.iter().copied().filter(|b| b.1 < 4).collect();
        let short = BTreeMap::from([
            (Candidate::Naive, pts(&month, |_, _| 0.10)),
            (Candidate::HoltWinters, pts(&month, |_, _| 0.05)),
        ]);
        assert_eq!(select(&short).champion, Candidate::Naive);
    }

    #[test]
    fn a_challenger_must_also_win_over_the_whole_commodity() {
        let blocks: Vec<(usize, usize)> = HORIZONS
            .iter()
            .flat_map(|&h| (0..N_FOLDS).map(move |f| (h, f)))
            .collect();
        let series = |err: f64| {
            BTreeMap::from([
                (Candidate::Naive, pts(&blocks, |_, _| 0.10)),
                (Candidate::SpatialSar, pts(&blocks, move |_, _| err)),
            ])
        };
        let (lucky, others) = (series(0.05), series(0.12));
        let ratios = commodity_ratios([&lucky, &others, &others].into_iter());
        assert!((ratios[&Candidate::SpatialSar] - 0.29 / 0.30).abs() < 1e-6);
        assert_eq!(select(&lucky, &ratios).champion, Candidate::Naive);
        let ratios = commodity_ratios([&lucky, &lucky, &others].into_iter());
        assert_eq!(select(&lucky, &ratios).champion, Candidate::SpatialSar);
        assert_eq!(select(&others, &ratios).champion, Candidate::Naive);
    }

    #[test]
    fn backtest_points_only_use_data_up_to_their_origin() {
        // Same history up to day 120; afterwards one copy jumps. Points with origin <= 120 must not change.
        let base = weekly(160, 5);
        let mut changed = base.clone();
        for v in changed.iter_mut().skip(121) {
            *v += 0.5;
        }
        let a = panel_of(&[
            ("1171", base.clone()),
            ("1108", base.iter().map(|v| v + 0.1).collect()),
        ]);
        let b = panel_of(&[
            ("1171", changed.clone()),
            ("1108", changed.iter().map(|v| v + 0.1).collect()),
        ]);
        let (pa, pb) = (
            run_backtest(&a, &[0], 159, &ModelOptions::default()),
            run_backtest(&b, &[0], 159, &ModelOptions::default()),
        );
        let mut compared = 0;
        for c in Candidate::ALL {
            let (xa, xb) = (pa.points[&0].get(&c), pb.points[&0].get(&c));
            for (p, q) in xa.into_iter().flatten().zip(xb.into_iter().flatten()) {
                assert_eq!(p.key(), q.key());
                if p.origin <= 120 {
                    assert!(
                        (p.pred_log - q.pred_log).abs() < 1e-12,
                        "{c:?} at origin {} leaked",
                        p.origin
                    );
                    compared += 1;
                }
            }
        }
        assert!(compared > 50, "compared {compared}");
    }

    #[test]
    fn the_blend_keeps_half_the_mean_change_and_needs_every_model() {
        let v = blend(1.0, [Some(1.3), Some(1.0), Some(1.0)]).unwrap();
        assert!((v - 1.05).abs() < 1e-12);
        assert_eq!(blend(1.0, [Some(1.3), None, Some(1.0)]), None);
    }

    #[test]
    fn scores_balance_horizons_and_report_r2() {
        let p = |h, pred: f64, act: f64| EvalPoint {
            h,
            fold: 0,
            origin: 1,
            pred_log: pred.ln(),
            actual_log: act.ln(),
        };
        let pts = [p(7, 110.0, 100.0), p(7, 100.0, 100.0), p(30, 100.0, 120.0)];
        let s = score(&pts).unwrap();
        // h=7: (10% + 0%) / 2 = 5%; h=30: 16.67%; balanced = 10.83%.
        assert!((s.mape - (5.0 + 100.0 * 20.0 / 120.0) / 2.0).abs() < 1e-9);
        assert_eq!((s.n_points, s.n_fold), (3, 2));
        assert!(s.r2.is_some());
    }
}

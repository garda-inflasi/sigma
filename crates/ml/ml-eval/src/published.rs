//! Accuracy of published forecasts against holding the last price, on exactly the same points.
//!
//! Every scope (all commodities or one, all days or big days) is kept as sums per origin week and horizon, so the
//! figures and their confidence interval come from the same numbers. Nothing is reported for an empty scope: a
//! missing figure is `None`, never 0.

use std::collections::BTreeMap;

use serde_json::{Value, json};

pub const HORIZONS: [u32; 3] = [7, 14, 30];
/// Weeks of origins drawn together. Longer than the longest horizon (30 days), so overlapping targets stay in one
/// block.
pub const BLOCK_WEEKS: usize = 6;
pub const REPLICATES: usize = 2_000;
pub const SEED: u64 = 20_261_224;
/// Weeks with points an interval needs: about four blocks.
pub const MIN_WEEKS: usize = 26;

/// One published forecast whose target day has a real price (Rp).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoredPoint {
    pub h: u32,
    /// Week of the origin, counted from the first evaluated origin.
    pub week: usize,
    pub actual: f64,
    pub model: f64,
    pub model_lo: f64,
    pub model_hi: f64,
    /// The last price known at the origin, and the interval it would be published with.
    pub last: f64,
    pub last_lo: f64,
    pub last_hi: f64,
}

/// Sums of one forecaster's errors.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Errors {
    ape: f64,
    abs: f64,
    sq: f64,
    signed: f64,
    hit: usize,
    width: f64,
    pin_lo: f64,
    pin_hi: f64,
}

fn pinball_pct(actual: f64, quantile_value: f64, q: f64) -> f64 {
    let e = actual - quantile_value;
    (q * e).max((q - 1.0) * e) / actual * 100.0
}

impl Errors {
    fn add(&mut self, actual: f64, pred: f64, lo: f64, hi: f64) {
        let e = pred - actual;
        self.ape += e.abs() / actual * 100.0;
        self.abs += e.abs();
        self.sq += e * e;
        self.signed += e / actual * 100.0;
        self.hit += usize::from((lo..=hi).contains(&actual));
        self.width += (hi - lo) / pred * 100.0;
        self.pin_lo += pinball_pct(actual, lo, 0.1);
        self.pin_hi += pinball_pct(actual, hi, 0.9);
    }

    fn merge(&mut self, o: &Self) {
        self.ape += o.ape;
        self.abs += o.abs;
        self.sq += o.sq;
        self.signed += o.signed;
        self.hit += o.hit;
        self.width += o.width;
        self.pin_lo += o.pin_lo;
        self.pin_hi += o.pin_hi;
    }

    fn figures(&self, n: usize) -> Figures {
        let k = n as f64;
        Figures {
            mape: self.ape / k,
            mae: self.abs / k,
            rmse: (self.sq / k).sqrt(),
            bias: self.signed / k,
            coverage: self.hit as f64 / k * 100.0,
            width: self.width / k,
            pinball_lo: self.pin_lo / k,
            pinball_hi: self.pin_hi / k,
        }
    }
}

/// Figures of one forecaster. MAE and RMSE are in Rp; everything else is in percent.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Figures {
    pub mape: f64,
    pub mae: f64,
    pub rmse: f64,
    /// Mean signed error; positive means the forecasts were too high.
    pub bias: f64,
    /// Share of actual prices inside the 80% interval.
    pub coverage: f64,
    /// Mean width of that interval against its median.
    pub width: f64,
    pub pinball_lo: f64,
    pub pinball_hi: f64,
}

impl Figures {
    fn mean(all: &[Self]) -> Self {
        let k = all.len() as f64;
        let m = |f: fn(&Self) -> f64| all.iter().map(f).sum::<f64>() / k;
        Self {
            mape: m(|f| f.mape),
            mae: m(|f| f.mae),
            rmse: m(|f| f.rmse),
            bias: m(|f| f.bias),
            coverage: m(|f| f.coverage),
            width: m(|f| f.width),
            pinball_lo: m(|f| f.pinball_lo),
            pinball_hi: m(|f| f.pinball_hi),
        }
    }
}

fn round(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn figures_json(f: &Figures, rupiah: bool) -> Value {
    json!({
        "mape": round(f.mape),
        // Commodities differ in price and unit, so an average in Rp only means something within one.
        "mae_rp": rupiah.then(|| round(f.mae)),
        "rmse_rp": rupiah.then(|| round(f.rmse)),
        "bias_pct": round(f.bias),
        "cakupan_80_pct": round(f.coverage),
        "lebar_rentang_pct": round(f.width),
        "pinball_p10_pct": round(f.pinball_lo),
        "pinball_p90_pct": round(f.pinball_hi),
    })
}

/// `model / reference`; `None` when the reference made no error at all.
pub fn error_ratio(model: f64, reference: f64) -> Option<f64> {
    (reference > 1e-12 && model.is_finite()).then(|| model / reference)
}

/// Both forecasters on the same points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Comparison {
    pub n: usize,
    pub model: Figures,
    pub last_price: Figures,
}

/// 95% intervals of the model's MAPE and of its difference to the last price (percentage points).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Intervals {
    pub mape: (f64, f64),
    pub difference: (f64, f64),
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Cell {
    n: usize,
    model: Errors,
    last: Errors,
}

/// Sums per (week, horizon) of one scope.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    cells: BTreeMap<(usize, u32), Cell>,
}

impl Scope {
    pub fn add(&mut self, p: &ScoredPoint) {
        let c = self.cells.entry((p.week, p.h)).or_default();
        c.n += 1;
        c.model.add(p.actual, p.model, p.model_lo, p.model_hi);
        c.last.add(p.actual, p.last, p.last_lo, p.last_hi);
    }

    pub fn merge(&mut self, o: &Self) {
        for (k, c) in &o.cells {
            let mine = self.cells.entry(*k).or_default();
            mine.n += c.n;
            mine.model.merge(&c.model);
            mine.last.merge(&c.last);
        }
    }

    /// Origin weeks with at least one point, of one horizon or of any.
    pub fn weeks(&self, horizon: Option<u32>) -> usize {
        let mut w: Vec<usize> = self
            .cells
            .keys()
            .filter(|k| horizon.is_none_or(|h| h == k.1))
            .map(|k| k.0)
            .collect();
        w.dedup();
        w.len()
    }

    /// Figures of one horizon; `None` without a point.
    pub fn horizon(&self, h: u32) -> Option<Comparison> {
        let mut sum = Cell::default();
        for (_, c) in self.cells.iter().filter(|(k, _)| k.1 == h) {
            sum.n += c.n;
            sum.model.merge(&c.model);
            sum.last.merge(&c.last);
        }
        (sum.n > 0).then(|| Comparison {
            n: sum.n,
            model: sum.model.figures(sum.n),
            last_price: sum.last.figures(sum.n),
        })
    }

    /// Mean over the horizons, each counting the same; `None` unless every horizon has points.
    pub fn balanced(&self) -> Option<Comparison> {
        let all: Vec<Comparison> = HORIZONS.iter().map(|&h| self.horizon(h)).collect::<Option<_>>()?;
        Some(Comparison {
            n: all.iter().map(|c| c.n).sum(),
            model: Figures::mean(&all.iter().map(|c| c.model).collect::<Vec<_>>()),
            last_price: Figures::mean(&all.iter().map(|c| c.last_price).collect::<Vec<_>>()),
        })
    }

    /// Points and the figures as stored and served; `None` without points. `horizon: None` is the balanced figure.
    /// The ratio compares MAE within one commodity and MAPE over several.
    pub fn json(&self, horizon: Option<u32>, one_commodity: bool) -> Option<(usize, Value)> {
        let c = horizon.map_or_else(|| self.balanced(), |h| self.horizon(h))?;
        let ratio = if one_commodity {
            error_ratio(c.model.mae, c.last_price.mae)
        } else {
            error_ratio(c.model.mape, c.last_price.mape)
        };
        let (interval, reason) = match self.intervals(horizon, SEED) {
            Ok(i) => (
                json!({
                    "mape": [round(i.mape.0), round(i.mape.1)],
                    "selisih_mape": [round(i.difference.0), round(i.difference.1)],
                }),
                Value::Null,
            ),
            Err(e) => (Value::Null, json!(e)),
        };
        let figures = json!({
            "model": figures_json(&c.model, one_commodity),
            "harga_terakhir": figures_json(&c.last_price, one_commodity),
            "rasio": ratio.map(round),
            "dasar_rasio": if one_commodity { "MAE" } else { "MAPE" },
            "ik95": interval,
            "ik95_alasan": reason,
        });
        Some((c.n, figures))
    }

    /// Moving block bootstrap over origin weeks. A drawn week brings the points of every series in it, so the
    /// correlation between regencies stays. `horizon: None` is the balanced figure.
    pub fn intervals(&self, horizon: Option<u32>, seed: u64) -> Result<Intervals, String> {
        let horizons: Vec<u32> = horizon.map_or_else(|| HORIZONS.to_vec(), |h| vec![h]);
        let used: Vec<usize> = self
            .cells
            .keys()
            .filter(|k| horizons.contains(&k.1))
            .map(|k| k.0)
            .collect();
        let (Some(&first), Some(&last)) = (used.iter().min(), used.iter().max()) else {
            return Err("belum ada titik uji".into());
        };
        let mut filled = used;
        filled.sort_unstable();
        filled.dedup();
        if filled.len() < MIN_WEEKS {
            return Err(format!(
                "hanya {} minggu yang berisi titik uji; perlu minimal {MIN_WEEKS}",
                filled.len()
            ));
        }
        // [week][horizon] = (points, model APE, last price APE)
        let weeks: Vec<Vec<(f64, f64, f64)>> = (first..=last)
            .map(|w| {
                horizons
                    .iter()
                    .map(|&h| {
                        self.cells
                            .get(&(w, h))
                            .map_or((0.0, 0.0, 0.0), |c| (c.n as f64, c.model.ape, c.last.ape))
                    })
                    .collect()
            })
            .collect();
        let mut rng = SplitMix(seed);
        let (mut mape, mut diff) = (Vec::with_capacity(REPLICATES), Vec::with_capacity(REPLICATES));
        for _ in 0..REPLICATES {
            let mut sums = vec![(0.0, 0.0, 0.0); horizons.len()];
            for w in draw_weeks(weeks.len(), &mut rng) {
                for (s, c) in sums.iter_mut().zip(&weeks[w]) {
                    s.0 += c.0;
                    s.1 += c.1;
                    s.2 += c.2;
                }
            }
            if sums.iter().any(|s| s.0 == 0.0) {
                continue;
            }
            let k = sums.len() as f64;
            let m = sums.iter().map(|s| s.1 / s.0).sum::<f64>() / k;
            let l = sums.iter().map(|s| s.2 / s.0).sum::<f64>() / k;
            mape.push(m);
            diff.push(m - l);
        }
        // Dropping many draws would make the interval too narrow.
        if mape.len() * 20 < REPLICATES * 19 {
            return Err("titik uji terlalu jarang untuk diambil ulang per blok".into());
        }
        Ok(Intervals {
            mape: middle_95(&mut mape),
            difference: middle_95(&mut diff),
        })
    }
}

/// Week positions of one bootstrap sample: whole blocks of consecutive weeks, cut to the original length.
fn draw_weeks(n: usize, rng: &mut SplitMix) -> Vec<usize> {
    let len = BLOCK_WEEKS.min(n);
    let starts = n - len + 1;
    let mut out = Vec::with_capacity(n + len);
    while out.len() < n {
        let start = rng.below(starts);
        out.extend(start..start + len);
    }
    out.truncate(n);
    out
}

fn middle_95(values: &mut [f64]) -> (f64, f64) {
    values.sort_by(f64::total_cmp);
    let at = |q: f64| {
        let x = q * (values.len() - 1) as f64;
        let (lo, hi) = (values[x.floor() as usize], values[x.ceil() as usize]);
        lo + (hi - lo) * x.fract()
    };
    (at(0.025), at(0.975))
}

/// SplitMix64: small, seeded and the same on every platform.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next()) * n as u128) >> 64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(h: u32, week: usize, actual: f64, model: f64, last: f64) -> ScoredPoint {
        ScoredPoint {
            h,
            week,
            actual,
            model,
            model_lo: model * 0.9,
            model_hi: model * 1.1,
            last,
            last_lo: last * 0.9,
            last_hi: last * 1.1,
        }
    }

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} != {b}");
    }

    #[test]
    fn figures_match_a_hand_calculation() {
        let mut s = Scope::default();
        s.add(&point(7, 0, 100.0, 110.0, 100.0)); // +10%, interval 99..121 holds 100
        s.add(&point(7, 0, 200.0, 160.0, 190.0)); // -20%, interval 144..176 misses 200
        let c = s.horizon(7).unwrap();
        assert_eq!(c.n, 2);
        close(c.model.mape, 15.0);
        close(c.model.mae, 25.0);
        close(c.model.rmse, 850.0_f64.sqrt());
        close(c.model.bias, -5.0);
        close(c.model.coverage, 50.0);
        close(c.model.width, 20.0);
        // P10: 0.1 × (100-99)/100 and 0.1 × (200-144)/200; P90: 0.1 × (121-100)/100 and 0.9 × (200-176)/200.
        close(c.model.pinball_lo, (0.1 + 2.8) / 2.0);
        close(c.model.pinball_hi, (2.1 + 10.8) / 2.0);
        close(c.last_price.mape, 2.5);
        close(c.last_price.mae, 5.0);
    }

    #[test]
    fn a_positive_bias_means_too_high() {
        let mut s = Scope::default();
        s.add(&point(7, 0, 100.0, 104.0, 98.0));
        let c = s.horizon(7).unwrap();
        assert!(c.model.bias > 0.0 && c.last_price.bias < 0.0);
    }

    #[test]
    fn the_edges_of_the_interval_count_as_covered() {
        let mut s = Scope::default();
        for actual in [90.0, 110.0, 89.999, 110.001] {
            let p = ScoredPoint {
                model_lo: 90.0,
                model_hi: 110.0,
                ..point(7, 0, actual, 100.0, 100.0)
            };
            s.add(&p);
        }
        close(s.horizon(7).unwrap().model.coverage, 50.0);
    }

    #[test]
    fn nothing_is_reported_without_points() {
        let mut s = Scope::default();
        assert!(s.horizon(7).is_none() && s.balanced().is_none());
        assert!(s.intervals(None, SEED).is_err());
        s.add(&point(7, 0, 100.0, 110.0, 100.0));
        assert!(s.balanced().is_none(), "14 dan 30 hari belum ada");
    }

    #[test]
    fn the_ratio_needs_a_reference_error() {
        assert_eq!(error_ratio(2.0, 4.0), Some(0.5));
        assert_eq!(error_ratio(2.0, 0.0), None);
        assert_eq!(error_ratio(0.0, 0.0), None);
    }

    #[test]
    fn horizons_weigh_the_same_whatever_their_points() {
        let mut s = Scope::default();
        for _ in 0..9 {
            s.add(&point(7, 0, 100.0, 101.0, 100.0));
        }
        s.add(&point(14, 0, 100.0, 104.0, 100.0));
        s.add(&point(30, 0, 100.0, 110.0, 100.0));
        close(s.balanced().unwrap().model.mape, 5.0);
    }

    fn noisy(weeks: usize, edge: f64) -> Scope {
        let mut rng = SplitMix(5);
        let mut s = Scope::default();
        for w in 0..weeks {
            for h in HORIZONS {
                for _ in 0..4 {
                    let e = 1.0 + (rng.below(1_000) as f64 / 1_000.0) * 0.1;
                    s.add(&point(h, w, 100.0, 100.0 * (e + edge), 100.0 * e));
                }
            }
        }
        s
    }

    #[test]
    fn the_same_seed_gives_the_same_interval_around_the_figure() {
        let s = noisy(60, 0.02);
        let a = s.intervals(None, SEED).unwrap();
        assert_eq!(a, s.intervals(None, SEED).unwrap());
        assert_ne!(a, s.intervals(None, SEED + 1).unwrap());
        let m = s.balanced().unwrap().model.mape;
        assert!(a.mape.0 < m && m < a.mape.1, "{a:?} {m}");
        // The model errs exactly two points more everywhere: the paired difference has no spread.
        close(a.difference.0, 2.0);
        close(a.difference.1, 2.0);
    }

    #[test]
    fn a_short_history_has_no_interval_but_a_reason() {
        let e = noisy(MIN_WEEKS - 1, 0.0).intervals(Some(7), SEED).unwrap_err();
        assert!(e.contains("minggu"), "{e}");
        assert!(noisy(MIN_WEEKS, 0.0).intervals(Some(7), SEED).is_ok());
    }

    #[test]
    fn blocks_are_consecutive_weeks_and_bring_every_series() {
        let mut rng = SplitMix(SEED);
        for _ in 0..50 {
            let w = draw_weeks(40, &mut rng);
            assert_eq!(w.len(), 40);
            assert!(
                w.chunks(BLOCK_WEEKS)
                    .all(|b| b.windows(2).all(|x| x[1] == x[0] + 1))
            );
        }
        // Doubling the series of every week changes neither the figure nor its interval: weeks are drawn, not points.
        let one = noisy(60, 0.02);
        let mut two = one.clone();
        two.merge(&one);
        let (a, b) = (
            one.intervals(None, SEED).unwrap(),
            two.intervals(None, SEED).unwrap(),
        );
        close(a.mape.0, b.mape.0);
        close(a.mape.1, b.mape.1);
    }
}

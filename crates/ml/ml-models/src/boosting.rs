//! Histogram gradient-boosted quantile trees (pinball loss), fast enough to refit on every backtest fold.
//!
//! Features are binned once per fit (at most `n_bins` quantile bins), every level of a tree is grown from
//! gradient histograms, and leaf values are renewed with the `quantile` of the residuals in the leaf (the
//! line search of quantile boosting). Trees use [`TreeNode`] with sample `cover`, so exact TreeSHAP applies.

use ml_domain::errors::DomainError;
use serde::{Deserialize, Serialize};

use crate::trees::{RegressionTree, TreeNode};

/// Hyperparameters of [`QuantileBooster`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoosterParams {
    pub n_trees: usize,
    pub learning_rate: f64,
    pub max_depth: usize,
    pub min_samples_leaf: usize,
    pub n_bins: usize,
}

impl Default for BoosterParams {
    fn default() -> Self {
        Self {
            n_trees: 40,
            learning_rate: 0.1,
            max_depth: 3,
            min_samples_leaf: 10,
            n_bins: 32,
        }
    }
}

/// Gradient-boosted quantile regression: `init + learning_rate * sum(tree(x))`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuantileBooster {
    pub quantile: f64,
    pub learning_rate: f64,
    pub init_value: f64,
    pub trees: Vec<RegressionTree>,
    pub n_features: usize,
}

fn quantile_of(values: &mut [f64], q: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let pos = q.clamp(0.0, 1.0) * (values.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f64;
    values[lo] * (1.0 - frac) + values[hi] * frac
}

/// Per-feature thresholds; `bin(x) = #thresholds < x`, so `x <= thresholds[k]` exactly when `bin(x) <= k`.
fn bin_edges(column: &mut [f64], n_bins: usize) -> Vec<f64> {
    column.sort_by(f64::total_cmp);
    let n = column.len();
    let mut edges: Vec<f64> = (1..n_bins.max(2))
        .map(|k| column[((k * n) / n_bins.max(2)).min(n - 1)])
        .collect();
    edges.dedup_by(|a, b| (*a - *b).abs() <= f64::EPSILON * a.abs().max(1.0));
    // The largest value can never split anything off to the right.
    if edges.last().is_some_and(|e| *e >= column[n - 1]) {
        edges.pop();
    }
    edges
}

struct Binned {
    /// Row-major bin index of every sample and feature.
    bins: Vec<u8>,
    edges: Vec<Vec<f64>>,
    n_features: usize,
}

impl Binned {
    fn new(x: &[Vec<f64>], n_features: usize, n_bins: usize) -> Self {
        let n_bins = n_bins.clamp(2, 256);
        let mut edges = Vec::with_capacity(n_features);
        let mut bins = vec![0u8; x.len() * n_features];
        for f in 0..n_features {
            let mut column: Vec<f64> = x.iter().map(|row| clean(row.get(f).copied())).collect();
            let e = bin_edges(&mut column, n_bins);
            for (i, row) in x.iter().enumerate() {
                let v = clean(row.get(f).copied());
                bins[i * n_features + f] = e.partition_point(|t| *t < v) as u8;
            }
            edges.push(e);
        }
        Self {
            bins,
            edges,
            n_features,
        }
    }

    fn bin(&self, sample: usize, feature: usize) -> usize {
        usize::from(self.bins[sample * self.n_features + feature])
    }
}

fn clean(v: Option<f64>) -> f64 {
    v.filter(|v| v.is_finite()).unwrap_or(0.0)
}

struct Split {
    feature: usize,
    bin: usize,
}

fn best_split(binned: &Binned, grads: &[f64], idx: &[usize], min_leaf: usize) -> Option<Split> {
    let n = idx.len();
    let total: f64 = idx.iter().map(|&i| grads[i]).sum();
    let parent = total * total / n as f64;
    let mut best: Option<(f64, Split)> = None;
    for f in 0..binned.n_features {
        let n_edges = binned.edges[f].len();
        if n_edges == 0 {
            continue;
        }
        let mut sum = vec![0.0_f64; n_edges + 1];
        let mut cnt = vec![0usize; n_edges + 1];
        for &i in idx {
            let b = binned.bin(i, f);
            sum[b] += grads[i];
            cnt[b] += 1;
        }
        let (mut sum_l, mut n_l) = (0.0, 0usize);
        for b in 0..n_edges {
            sum_l += sum[b];
            n_l += cnt[b];
            let n_r = n - n_l;
            if n_l < min_leaf {
                continue;
            }
            if n_r < min_leaf {
                break;
            }
            let sum_r = total - sum_l;
            let gain = sum_l * sum_l / n_l as f64 + sum_r * sum_r / n_r as f64 - parent;
            if gain > 1e-12 && best.as_ref().is_none_or(|(g, _)| gain > *g) {
                best = Some((gain, Split { feature: f, bin: b }));
            }
        }
    }
    best.map(|(_, s)| s)
}

struct GrowCtx<'a> {
    binned: &'a Binned,
    grads: &'a [f64],
    residuals: &'a [f64],
    quantile: f64,
    max_depth: usize,
    min_leaf: usize,
}

fn grow(ctx: &GrowCtx<'_>, idx: Vec<usize>, depth: usize, nodes: &mut Vec<TreeNode>) -> usize {
    let cover = idx.len() as f64;
    let split = (depth < ctx.max_depth && idx.len() >= 2 * ctx.min_leaf)
        .then(|| best_split(ctx.binned, ctx.grads, &idx, ctx.min_leaf))
        .flatten();
    let Some(split) = split else {
        let mut r: Vec<f64> = idx.iter().map(|&i| ctx.residuals[i]).collect();
        let id = nodes.len();
        nodes.push(TreeNode::Leaf {
            value: quantile_of(&mut r, ctx.quantile),
            cover,
        });
        return id;
    };
    let (left_idx, right_idx): (Vec<usize>, Vec<usize>) = idx
        .into_iter()
        .partition(|&i| ctx.binned.bin(i, split.feature) <= split.bin);
    let id = nodes.len();
    nodes.push(TreeNode::Leaf { value: 0.0, cover });
    let left = grow(ctx, left_idx, depth + 1, nodes);
    let right = grow(ctx, right_idx, depth + 1, nodes);
    nodes[id] = TreeNode::Split {
        feature: split.feature,
        threshold: ctx.binned.edges[split.feature][split.bin],
        left,
        right,
        cover,
    };
    id
}

impl QuantileBooster {
    /// Fit on finite rows (`x[i].len() == n_features`); non-finite inputs are read as 0, so impute first.
    pub fn fit(x: &[Vec<f64>], y: &[f64], quantile: f64, params: BoosterParams) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload(
                "dimensi x dan y booster kuantil tidak valid".into(),
            ));
        }
        if y.iter().any(|v| !v.is_finite()) {
            return Err(DomainError::InvalidPayload(
                "target booster kuantil mengandung NaN/Inf".into(),
            ));
        }
        let quantile = quantile.clamp(0.01, 0.99);
        let n_features = x[0].len();
        let binned = Binned::new(x, n_features, params.n_bins);
        let mut sorted = y.to_vec();
        let init_value = quantile_of(&mut sorted, quantile);
        let mut model = Self {
            quantile,
            learning_rate: params.learning_rate,
            init_value,
            trees: Vec::with_capacity(params.n_trees),
            n_features,
        };
        let mut pred = vec![init_value; y.len()];
        let all: Vec<usize> = (0..y.len()).collect();
        for _ in 0..params.n_trees {
            let residuals: Vec<f64> = y.iter().zip(&pred).map(|(a, p)| a - p).collect();
            // Negative pinball gradient.
            let grads: Vec<f64> = residuals
                .iter()
                .map(|&r| if r > 0.0 { quantile } else { quantile - 1.0 })
                .collect();
            let ctx = GrowCtx {
                binned: &binned,
                grads: &grads,
                residuals: &residuals,
                quantile,
                max_depth: params.max_depth,
                min_leaf: params.min_samples_leaf.max(1),
            };
            let mut nodes = Vec::new();
            grow(&ctx, all.clone(), 0, &mut nodes);
            let tree = RegressionTree { nodes, n_features };
            for (p, row) in pred.iter_mut().zip(x) {
                *p += params.learning_rate * tree.predict_one(row);
            }
            model.trees.push(tree);
        }
        Ok(model)
    }

    pub fn predict_one(&self, x: &[f64]) -> f64 {
        self.init_value + self.learning_rate * self.trees.iter().map(|t| t.predict_one(x)).sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(n: usize) -> (Vec<Vec<f64>>, Vec<f64>) {
        let x: Vec<Vec<f64>> = (0..n)
            .map(|i| vec![(i % 17) as f64, ((i * 7) % 11) as f64 / 11.0])
            .collect();
        let y = x
            .iter()
            .enumerate()
            .map(|(i, r)| 0.5 * r[0] - 2.0 * r[1] + if i % 3 == 0 { 0.4 } else { -0.2 })
            .collect();
        (x, y)
    }

    #[test]
    fn median_booster_learns_the_signal_and_quantiles_do_not_cross_on_average() {
        let (x, y) = data(400);
        let p = BoosterParams {
            n_trees: 60,
            ..BoosterParams::default()
        };
        let med = QuantileBooster::fit(&x, &y, 0.5, p).unwrap();
        let mae: f64 = x
            .iter()
            .zip(&y)
            .map(|(r, v)| (med.predict_one(r) - v).abs())
            .sum::<f64>()
            / 400.0;
        let base: f64 = y.iter().map(|v| (v - med.init_value).abs()).sum::<f64>() / 400.0;
        assert!(mae < 0.4 * base, "mae {mae} vs base {base}");

        let lo = QuantileBooster::fit(&x, &y, 0.1, p).unwrap();
        let hi = QuantileBooster::fit(&x, &y, 0.9, p).unwrap();
        let below = x.iter().zip(&y).filter(|(r, v)| **v < lo.predict_one(r)).count() as f64 / 400.0;
        let above = x.iter().zip(&y).filter(|(r, v)| **v > hi.predict_one(r)).count() as f64 / 400.0;
        assert!(below < 0.25 && above < 0.25, "below {below}, above {above}");
    }

    #[test]
    fn thresholds_reproduce_the_training_bins() {
        let mut col = vec![3.0, 1.0, 2.0, 2.0, 5.0, 4.0, 4.0, 9.0];
        let edges = bin_edges(&mut col, 4);
        for v in [1.0, 2.0, 3.0, 4.0, 5.0, 9.0] {
            let b = edges.partition_point(|t| *t < v);
            for (k, t) in edges.iter().enumerate() {
                assert_eq!(v <= *t, b <= k, "v={v} k={k}");
            }
        }
        assert!(QuantileBooster::fit(&[], &[], 0.5, BoosterParams::default()).is_err());
    }
}

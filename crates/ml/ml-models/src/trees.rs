//! Pure-Rust deterministic tree models (`25.3`, `25.4`):
//! - `RegressionTree` (node representation shared with `ml-post::tree_shap` exact TreeSHAP)
//! - `RandomForestQuantile` (`n_estimators`, `max_depth`, `min_samples_leaf`, non-crossing P10/P50/P90)
//! - `HgbQuantileModel` (pinball-loss gradient boosted trees + **warm continuation** `continue_fit`)
//! - `RandomForestClassifier` & `HistGradientBoostingClassifier` (binary log-loss boosting)

use ml_domain::errors::DomainError;
use serde::{Deserialize, Serialize};

/// Explicit binary tree node carrying sample `cover` for exact path-dependent TreeSHAP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TreeNode {
    Leaf {
        value: f64,
        cover: f64,
    },
    Split {
        feature: usize,
        threshold: f64,
        left: usize,
        right: usize,
        cover: f64,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegressionTree {
    pub nodes: Vec<TreeNode>,
    pub n_features: usize,
}

impl RegressionTree {
    pub fn predict_one(&self, x: &[f64]) -> f64 {
        let mut idx = 0;
        loop {
            match &self.nodes[idx] {
                TreeNode::Leaf { value, .. } => return *value,
                TreeNode::Split {
                    feature,
                    threshold,
                    left,
                    right,
                    ..
                } => {
                    let v = x.get(*feature).copied().unwrap_or(0.0);
                    idx = if v <= *threshold { *left } else { *right };
                }
            }
        }
    }

    /// Root expectation value (`sum(leaf.value * leaf.cover) / root.cover`) used as TreeSHAP base value.
    pub fn expected_value(&self) -> f64 {
        let root_cover = match self.nodes.first() {
            Some(TreeNode::Leaf { cover, .. } | TreeNode::Split { cover, .. }) => *cover,
            None => 0.0,
        };
        if root_cover <= 0.0 {
            return 0.0;
        }
        let weighted: f64 = self
            .nodes
            .iter()
            .filter_map(|n| match n {
                TreeNode::Leaf { value, cover } => Some(value * cover),
                TreeNode::Split { .. } => None,
            })
            .sum();
        weighted / root_cover
    }
}

/// Deterministic PRNG (xorshift64*) ensuring reproducible seed=42 forests across platforms.
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn gen_index(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper.max(1)
    }
}

fn build_tree(
    x: &[Vec<f64>],
    y: &[f64],
    indices: &[usize],
    depth: usize,
    max_depth: usize,
    min_samples_leaf: usize,
    nodes: &mut Vec<TreeNode>,
) -> usize {
    let cover = indices.len() as f64;
    let mean = if indices.is_empty() {
        0.0
    } else {
        indices.iter().map(|&i| y[i]).sum::<f64>() / cover
    };

    if depth >= max_depth || indices.len() < min_samples_leaf * 2 {
        let id = nodes.len();
        nodes.push(TreeNode::Leaf { value: mean, cover });
        return id;
    }

    let n_features = x.first().map_or(0, Vec::len);
    let total_sse: f64 = indices.iter().map(|&i| (y[i] - mean).powi(2)).sum();
    let mut best_gain = 1e-9_f64;
    let mut best_split: Option<(usize, f64, Vec<usize>, Vec<usize>)> = None;

    #[allow(clippy::needless_range_loop)]
    for f in 0..n_features {
        let mut vals: Vec<(f64, f64, usize)> = indices
            .iter()
            .map(|&i| (x[i][f], y[i], i))
            .collect();
        vals.sort_by(|a, b| a.0.total_cmp(&b.0));

        // Sample up to 16 evenly spaced candidate thresholds (histogram-like speed).
        let step = (vals.len() / 16).max(1);
        for split_pos in (min_samples_leaf..=(vals.len() - min_samples_leaf)).step_by(step) {
            if (vals[split_pos].0 - vals[split_pos - 1].0).abs() < 1e-12 {
                continue;
            }
            let thresh = 0.5 * (vals[split_pos - 1].0 + vals[split_pos].0);
            let n_l = split_pos as f64;
            let n_r = (vals.len() - split_pos) as f64;
            let sum_l: f64 = vals[..split_pos].iter().map(|v| v.1).sum();
            let sum_r: f64 = vals[split_pos..].iter().map(|v| v.1).sum();
            let mean_l = sum_l / n_l;
            let mean_r = sum_r / n_r;
            let sse_l: f64 = vals[..split_pos].iter().map(|v| (v.1 - mean_l).powi(2)).sum();
            let sse_r: f64 = vals[split_pos..].iter().map(|v| (v.1 - mean_r).powi(2)).sum();
            let gain = total_sse - (sse_l + sse_r);
            if gain > best_gain {
                best_gain = gain;
                let left_idx: Vec<usize> = vals[..split_pos].iter().map(|v| v.2).collect();
                let right_idx: Vec<usize> = vals[split_pos..].iter().map(|v| v.2).collect();
                best_split = Some((f, thresh, left_idx, right_idx));
            }
        }
    }

    let Some((feature, threshold, left_idx, right_idx)) = best_split else {
        let id = nodes.len();
        nodes.push(TreeNode::Leaf { value: mean, cover });
        return id;
    };

    let node_id = nodes.len();
    nodes.push(TreeNode::Leaf { value: mean, cover });
    let left = build_tree(x, y, &left_idx, depth + 1, max_depth, min_samples_leaf, nodes);
    let right = build_tree(x, y, &right_idx, depth + 1, max_depth, min_samples_leaf, nodes);
    nodes[node_id] = TreeNode::Split {
        feature,
        threshold,
        left,
        right,
        cover,
    };
    node_id
}

pub fn fit_regression_tree(
    x: &[Vec<f64>],
    y: &[f64],
    indices: &[usize],
    max_depth: usize,
    min_samples_leaf: usize,
) -> RegressionTree {
    let n_features = x.first().map_or(0, Vec::len);
    let mut nodes = Vec::new();
    build_tree(x, y, indices, 0, max_depth, min_samples_leaf, &mut nodes);
    RegressionTree { nodes, n_features }
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

// ── Random Forest Quantile Regressor ────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RandomForestQuantile {
    pub trees: Vec<RegressionTree>,
    pub n_features: usize,
}

impl RandomForestQuantile {
    pub fn fit(
        x: &[Vec<f64>],
        y: &[f64],
        n_estimators: usize,
        max_depth: usize,
        min_samples_leaf: usize,
        seed: u64,
    ) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi x dan y RandomForest tidak valid".into()));
        }
        let n_features = x[0].len();
        let mut rng = Rng::new(seed);
        let mut trees = Vec::with_capacity(n_estimators.max(1));
        for _ in 0..n_estimators.max(1) {
            let sample: Vec<usize> = (0..x.len()).map(|_| rng.gen_index(x.len())).collect();
            trees.push(fit_regression_tree(x, y, &sample, max_depth, min_samples_leaf.max(1)));
        }
        Ok(Self { trees, n_features })
    }

    pub fn predict_quantiles(&self, x: &[f64]) -> (f64, f64, f64) {
        let mut preds: Vec<f64> = self.trees.iter().map(|t| t.predict_one(x)).collect();
        preds.sort_by(f64::total_cmp);
        let p10 = quantile(&preds, 0.1);
        let p50 = quantile(&preds, 0.5).max(p10);
        let p90 = quantile(&preds, 0.9).max(p50);
        (p10, p50, p90)
    }
}

// ── HGB Quantile Booster (Pure-Rust fallback for LightGBM + warm continuation) ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HgbQuantileModel {
    pub alpha: f64,
    pub learning_rate: f64,
    pub init_value: f64,
    pub trees: Vec<RegressionTree>,
    pub max_depth: usize,
    pub min_samples_leaf: usize,
}

impl HgbQuantileModel {
    pub fn fit(
        x: &[Vec<f64>],
        y: &[f64],
        alpha: f64,
        n_estimators: usize,
        learning_rate: f64,
        max_depth: usize,
        min_samples_leaf: usize,
    ) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi x dan y HgbQuantile tidak valid".into()));
        }
        let mut ys = y.to_vec();
        ys.sort_by(f64::total_cmp);
        let mut model = Self {
            alpha: alpha.clamp(0.01, 0.99),
            learning_rate,
            init_value: quantile(&ys, alpha),
            trees: Vec::new(),
            max_depth,
            min_samples_leaf: min_samples_leaf.max(1),
        };
        model.continue_fit(x, y, n_estimators)?;
        Ok(model)
    }

    /// Incremental continuation (`init_model`-style): appends boosted trees fitted strictly
    /// on negative pinball-loss gradients of `(delta_x, delta_y)` without discarding prior trees.
    pub fn continue_fit(
        &mut self,
        x: &[Vec<f64>],
        y: &[f64],
        additional_rounds: usize,
    ) -> Result<(), DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi delta x/y continue_fit tidak valid".into()));
        }
        let all_idx: Vec<usize> = (0..x.len()).collect();
        let scale = (y.iter().map(|v| v.abs()).sum::<f64>() / y.len() as f64).max(1.0);
        let mut preds: Vec<f64> = x.iter().map(|row| self.predict_one(row)).collect();
        for _ in 0..additional_rounds {
            // Smooth pinball pseudo-residual scaled by series magnitude.
            let grads: Vec<f64> = y
                .iter()
                .zip(preds.iter())
                .map(|(&yi, &pi)| {
                    let r = yi - pi;
                    let sign = if r > 0.0 { self.alpha } else { self.alpha - 1.0 };
                    sign * r.abs().min(scale)
                })
                .collect();
            let tree = fit_regression_tree(x, &grads, &all_idx, self.max_depth, self.min_samples_leaf);
            for (p, row) in preds.iter_mut().zip(x.iter()) {
                *p += self.learning_rate * tree.predict_one(row);
            }
            self.trees.push(tree);
        }
        Ok(())
    }

    pub fn predict_one(&self, x: &[f64]) -> f64 {
        self.init_value
            + self
                .trees
                .iter()
                .map(|t| self.learning_rate * t.predict_one(x))
                .sum::<f64>()
    }
}

// ── Binary Classifiers (`random_forest_classifier` & `hist_gradient_boosting`) ──

fn sigmoid(z: f64) -> f64 {
    if z >= 0.0 {
        1.0 / (1.0 + (-z).exp())
    } else {
        let e = z.exp();
        e / (1.0 + e)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RandomForestClassifier {
    pub trees: Vec<RegressionTree>,
}

impl RandomForestClassifier {
    pub fn fit(
        x: &[Vec<f64>],
        y: &[f64],
        n_estimators: usize,
        max_depth: usize,
        min_samples_leaf: usize,
        seed: u64,
    ) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi x/y RandomForestClassifier tidak valid".into()));
        }
        let mut rng = Rng::new(seed);
        let mut trees = Vec::with_capacity(n_estimators.max(1));
        for _ in 0..n_estimators.max(1) {
            let sample: Vec<usize> = (0..x.len()).map(|_| rng.gen_index(x.len())).collect();
            trees.push(fit_regression_tree(x, y, &sample, max_depth, min_samples_leaf.max(1)));
        }
        Ok(Self { trees })
    }

    pub fn predict_proba(&self, x: &[f64]) -> f64 {
        let sum: f64 = self.trees.iter().map(|t| t.predict_one(x)).sum();
        (sum / self.trees.len() as f64).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistGradientBoostingClassifier {
    pub init_logit: f64,
    pub learning_rate: f64,
    pub trees: Vec<RegressionTree>,
}

impl HistGradientBoostingClassifier {
    pub fn fit(
        x: &[Vec<f64>],
        y: &[f64],
        n_estimators: usize,
        learning_rate: f64,
        max_depth: usize,
        min_samples_leaf: usize,
    ) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi x/y HGBClassifier tidak valid".into()));
        }
        let p_bar = (y.iter().sum::<f64>() / y.len() as f64).clamp(1e-4, 1.0 - 1e-4);
        let init_logit = (p_bar / (1.0 - p_bar)).ln();
        let all_idx: Vec<usize> = (0..x.len()).collect();
        let mut logits = vec![init_logit; x.len()];
        let mut trees = Vec::with_capacity(n_estimators);
        for _ in 0..n_estimators {
            let grads: Vec<f64> = y
                .iter()
                .zip(logits.iter())
                .map(|(&yi, &l)| yi - sigmoid(l))
                .collect();
            let tree = fit_regression_tree(x, &grads, &all_idx, max_depth, min_samples_leaf.max(1));
            for (l, row) in logits.iter_mut().zip(x.iter()) {
                *l += learning_rate * tree.predict_one(row);
            }
            trees.push(tree);
        }
        Ok(Self {
            init_logit,
            learning_rate,
            trees,
        })
    }

    pub fn predict_proba(&self, x: &[f64]) -> f64 {
        let logit = self.init_logit
            + self
                .trees
                .iter()
                .map(|t| self.learning_rate * t.predict_one(x))
                .sum::<f64>();
        sigmoid(logit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rf_quantile_and_hgb_warm_continuation_and_classifiers_work() {
        let x: Vec<Vec<f64>> = (0..100)
            .map(|i| vec![(i % 10) as f64, (i as f64) / 100.0])
            .collect();
        let y: Vec<f64> = x.iter().map(|r| 10000.0 + 300.0 * r[0] + 1500.0 * r[1]).collect();

        let rf = RandomForestQuantile::fit(&x, &y, 25, 6, 3, 42).unwrap();
        let (p10, p50, p90) = rf.predict_quantiles(&[5.0, 0.5]);
        assert!(p10 <= p50 && p50 <= p90);
        assert!((p50 - 12250.0).abs() < 1200.0, "got p50={p50}");

        let mut hgb = HgbQuantileModel::fit(&x[..70], &y[..70], 0.5, 10, 0.15, 4, 3).unwrap();
        let before = (hgb.predict_one(&x[85]) - y[85]).abs();
        hgb.continue_fit(&x[70..], &y[70..], 15).unwrap();
        let after = (hgb.predict_one(&x[85]) - y[85]).abs();
        assert_eq!(hgb.trees.len(), 25);
        assert!(after <= before + 1e-6, "warm continuation regressed: {before} -> {after}");

        let yb: Vec<f64> = x.iter().map(|r| if r[0] >= 5.0 { 1.0 } else { 0.0 }).collect();
        let rfc = RandomForestClassifier::fit(&x, &yb, 20, 4, 3, 42).unwrap();
        assert!(rfc.predict_proba(&[8.0, 0.5]) > rfc.predict_proba(&[1.0, 0.5]));
        let hgbc = HistGradientBoostingClassifier::fit(&x, &yb, 20, 0.2, 3, 3).unwrap();
        assert!(hgbc.predict_proba(&[8.0, 0.5]) > hgbc.predict_proba(&[1.0, 0.5]));
    }
}

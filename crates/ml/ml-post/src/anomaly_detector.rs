//! Seasonal robust Z-score & pure-Rust deterministic Isolation Forest anomaly detector.
//!
//! Mirrors `apps/ml/src/garda_ml/postprocessing/anomaly_detector.py` verbatim.

use ml_domain::enums::SeverityLevel;

/// Map Z-score, deviation percentage, and IsolationForest flag into EWS severity.
pub fn classify_anomaly_severity(z_score: f64, dev_pct: f64, is_if_outlier: bool) -> Option<SeverityLevel> {
    let az = z_score.abs();
    let ad = dev_pct.abs();
    if (az >= 3.5 && ad >= 25.0) || (az >= 6.0 && ad >= 15.0) {
        return Some(SeverityLevel::Critical);
    }
    if az >= 3.5 && ad >= 10.0 {
        return Some(SeverityLevel::Alert);
    }
    if (az >= 2.5 && ad >= 5.0) || (is_if_outlier && az >= 2.0 && ad >= 5.0) {
        return Some(SeverityLevel::Watch);
    }
    None
}

/// Deterministic XorShift64 PRNG (no external `rand` dependency needed for IsolationForest).
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper.max(1)
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() as f64) / (u64::MAX as f64)
    }
}

#[derive(Debug, Clone)]
enum IsoNode {
    Leaf { size: usize },
    Split {
        feature: usize,
        threshold: f64,
        left: Box<IsoNode>,
        right: Box<IsoNode>,
    },
}

fn c_factor(n: usize) -> f64 {
    if n <= 1 {
        return 0.0;
    }
    let nf = n as f64;
    2.0 * ((nf - 1.0).ln() + 0.577_215_664_9) - (2.0 * (nf - 1.0) / nf)
}

fn build_tree(rows: &[&[f64]], depth: usize, max_depth: usize, rng: &mut Rng) -> IsoNode {
    if depth >= max_depth || rows.len() <= 1 {
        return IsoNode::Leaf { size: rows.len() };
    }
    let d = rows[0].len();
    let feat = rng.next_usize(d);
    let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
    for r in rows {
        min_v = min_v.min(r[feat]);
        max_v = max_v.max(r[feat]);
    }
    if (max_v - min_v).abs() <= f64::EPSILON {
        return IsoNode::Leaf { size: rows.len() };
    }
    let threshold = min_v + rng.next_f64() * (max_v - min_v);
    let mut left = Vec::new();
    let mut right = Vec::new();
    for &r in rows {
        if r[feat] < threshold {
            left.push(r);
        } else {
            right.push(r);
        }
    }
    IsoNode::Split {
        feature: feat,
        threshold,
        left: Box::new(build_tree(&left, depth + 1, max_depth, rng)),
        right: Box::new(build_tree(&right, depth + 1, max_depth, rng)),
    }
}

fn path_length(node: &IsoNode, point: &[f64], depth: usize) -> f64 {
    match node {
        IsoNode::Leaf { size } => depth as f64 + c_factor(*size),
        IsoNode::Split {
            feature,
            threshold,
            left,
            right,
        } => {
            if point[*feature] < *threshold {
                path_length(left, point, depth + 1)
            } else {
                path_length(right, point, depth + 1)
            }
        }
    }
}

/// Pure-Rust deterministic Isolation Forest (Liu et al., 2008).
#[derive(Debug, Clone)]
pub struct IsolationForestModel {
    trees: Vec<IsoNode>,
    sample_size: usize,
    threshold: f64,
}

impl IsolationForestModel {
    pub fn fit(data: &[Vec<f64>], n_estimators: usize, contamination: f64, seed: u64) -> Self {
        let mut rng = Rng(seed.max(1));
        let sample_size = data.len().min(256);
        let max_depth = (sample_size as f64).log2().ceil() as usize;
        let mut trees = Vec::with_capacity(n_estimators);

        for _ in 0..n_estimators {
            let sample: Vec<&[f64]> = (0..sample_size)
                .map(|_| data[rng.next_usize(data.len())].as_slice())
                .collect();
            trees.push(build_tree(&sample, 0, max_depth, &mut rng));
        }

        let mut model = Self {
            trees,
            sample_size,
            threshold: 0.65,
        };
        if !data.is_empty() {
            let mut scores: Vec<f64> = data.iter().map(|r| model.score(r)).collect();
            scores.sort_by(|a, b| a.total_cmp(b));
            let idx = ((1.0 - contamination.clamp(0.001, 0.5)) * (scores.len() - 1) as f64).round() as usize;
            model.threshold = scores[idx.min(scores.len() - 1)];
        }
        model
    }

    pub fn score(&self, point: &[f64]) -> f64 {
        let avg_len: f64 = self.trees.iter().map(|t| path_length(t, point, 0)).sum::<f64>()
            / self.trees.len().max(1) as f64;
        let denom = c_factor(self.sample_size).max(1e-6);
        2.0_f64.powf(-avg_len / denom)
    }

    pub fn is_outlier(&self, point: &[f64]) -> bool {
        self.score(point) > self.threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolation_forest_flags_extreme_outlier_higher_than_normal_cluster() {
        let mut data: Vec<Vec<f64>> = (0..220)
            .map(|i| vec![(i % 10) as f64 * 0.01, (i % 7) as f64 * 0.01])
            .collect();
        data.push(vec![5.0, 5.0]);
        let forest = IsolationForestModel::fit(&data, 100, 0.01, 42);
        assert!(forest.is_outlier(&[5.0, 5.0]));
        assert!(forest.score(&[5.0, 5.0]) > forest.score(&[0.05, 0.03]));
    }
}

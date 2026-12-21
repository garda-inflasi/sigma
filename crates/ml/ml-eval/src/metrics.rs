//! Forecasting and classification evaluation metrics.
//!
//! Mirrors `apps/ml/src/garda_ml/evaluation/metrics.py` plus Brier, F1, and ROC-AUC.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegressionScores {
    pub rmse: f64,
    pub mape: f64,
}

/// Compute price-scale RMSE and MAPE (%) from `(pred_log, actual_log)` pairs.
pub fn price_pair_scores(pairs: &[(f64, f64)]) -> RegressionScores {
    if pairs.is_empty() {
        return RegressionScores { rmse: 0.0, mape: 0.0 };
    }
    let n = pairs.len() as f64;
    let mut sq_sum = 0.0;
    let mut ape_sum = 0.0;
    for &(pred_log, actual_log) in pairs {
        let p = pred_log.exp();
        let a = actual_log.exp();
        sq_sum += (p - a).powi(2);
        ape_sum += (p - a).abs() / a;
    }
    RegressionScores {
        rmse: (sq_sum / n).sqrt(),
        mape: (ape_sum / n) * 100.0,
    }
}

/// Average RMSE and MAPE equally per horizon so short horizons do not dominate.
pub fn horizon_balanced_scores(entries: &[(u32, f64, f64)]) -> RegressionScores {
    let mut by_h: BTreeMap<u32, Vec<(f64, f64)>> = BTreeMap::new();
    for &(h, pred_log, actual_log) in entries {
        by_h.entry(h).or_default().push((pred_log, actual_log));
    }
    if by_h.is_empty() {
        return RegressionScores { rmse: 0.0, mape: 0.0 };
    }
    let per_h: Vec<RegressionScores> = by_h.values().map(|p| price_pair_scores(p)).collect();
    let k = per_h.len() as f64;
    RegressionScores {
        rmse: per_h.iter().map(|s| s.rmse).sum::<f64>() / k,
        mape: per_h.iter().map(|s| s.mape).sum::<f64>() / k,
    }
}

/// Pinball (quantile) loss on aligned predictions.
pub fn pinball_loss(y_true: &[f64], y_pred: &[f64], quantile: f64) -> f64 {
    if y_true.is_empty() || y_true.len() != y_pred.len() {
        return 0.0;
    }
    let sum: f64 = y_true
        .iter()
        .zip(y_pred.iter())
        .map(|(&yt, &yp)| {
            let err = yt - yp;
            (quantile * err).max((quantile - 1.0) * err)
        })
        .sum();
    sum / y_true.len() as f64
}

/// Brier score for calibrated binary probabilities (`mean((p - y)^2)`).
pub fn brier_score(y_true: &[u8], probs: &[f64]) -> f64 {
    if y_true.is_empty() || y_true.len() != probs.len() {
        return 1.0;
    }
    let sum: f64 = y_true
        .iter()
        .zip(probs.iter())
        .map(|(&y, &p)| (p - f64::from(y)).powi(2))
        .sum();
    sum / y_true.len() as f64
}

/// Binary F1 score at probability threshold `threshold` (default 0.5).
pub fn f1_score(y_true: &[u8], probs: &[f64], threshold: f64) -> f64 {
    let (mut tp, mut fp, mut fn_) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (&y, &p) in y_true.iter().zip(probs.iter()) {
        let pred = u8::from(p >= threshold);
        match (pred, y) {
            (1, 1) => tp += 1.0,
            (1, 0) => fp += 1.0,
            (0, 1) => fn_ += 1.0,
            _ => {}
        }
    }
    let denom = 2.0 * tp + fp + fn_;
    if denom == 0.0 { 0.0 } else { 2.0 * tp / denom }
}

/// Exact ROC-AUC via Mann-Whitney U statistic with tie averaging.
pub fn roc_auc_score(y_true: &[u8], probs: &[f64]) -> Option<f64> {
    let pos: Vec<f64> = y_true.iter().zip(probs).filter(|(y, _)| **y == 1).map(|(_, &p)| p).collect();
    let neg: Vec<f64> = y_true.iter().zip(probs).filter(|(y, _)| **y == 0).map(|(_, &p)| p).collect();
    if pos.is_empty() || neg.is_empty() {
        return None;
    }
    let mut wins = 0.0_f64;
    for &p in &pos {
        for &n in &neg {
            if p > n {
                wins += 1.0;
            } else if (p - n).abs() <= f64::EPSILON {
                wins += 0.5;
            }
        }
    }
    Some(wins / (pos.len() * neg.len()) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_compute_exact_roc_auc_brier_and_f1() {
        let y = [0, 0, 1, 1];
        let p = [0.1, 0.2, 0.8, 0.9];
        assert_eq!(roc_auc_score(&y, &p), Some(1.0));
        assert_eq!(f1_score(&y, &p, 0.5), 1.0);
        assert!(brier_score(&y, &p) < 0.03);
    }
}

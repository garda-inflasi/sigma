//! Walk-forward champion tournament selector enforcing the 5% margin gate on every selection fold.
//!
//! Mirrors `apps/ml/src/garda_ml/evaluation/selector.py` verbatim.

use std::collections::{BTreeMap, BTreeSet};

use ml_domain::constants::{MIN_BASELINE_MARGIN, MIN_SELECTION_FOLDS};
use ml_domain::errors::DomainError;

use crate::metrics::RegressionScores;

pub const BASELINES: [&str; 2] = ["naive", "seasonal_naive"];

pub type FoldScores = BTreeMap<String, BTreeMap<usize, RegressionScores>>;

fn mean_metric(scores: &BTreeMap<usize, RegressionScores>, folds: &[usize], mape: bool) -> f64 {
    let sum: f64 = folds
        .iter()
        .map(|f| if mape { scores[f].mape } else { scores[f].rmse })
        .sum();
    sum / folds.len() as f64
}

/// Return baseline (`naive` vs `seasonal_naive`) with lowest mean MAPE across shared folds.
pub fn best_baseline(fold_scores: &FoldScores) -> Option<String> {
    let available: Vec<&str> = BASELINES
        .iter()
        .copied()
        .filter(|&b| fold_scores.get(b).is_some_and(|m| !m.is_empty()))
        .collect();
    if available.is_empty() {
        return None;
    }

    let mut shared: BTreeSet<usize> = fold_scores[available[0]].keys().copied().collect();
    for b in &available[1..] {
        let keys: BTreeSet<usize> = fold_scores[*b].keys().copied().collect();
        shared = shared.intersection(&keys).copied().collect();
    }
    let shared_vec: Vec<usize> = shared.into_iter().collect();
    if shared_vec.is_empty() {
        return Some(available[0].into());
    }

    available
        .into_iter()
        .min_by(|&a, &b| {
            let ma = mean_metric(&fold_scores[a], &shared_vec, true);
            let mb = mean_metric(&fold_scores[b], &shared_vec, true);
            ma.total_cmp(&mb).then_with(|| {
                mean_metric(&fold_scores[a], &shared_vec, false)
                    .total_cmp(&mean_metric(&fold_scores[b], &shared_vec, false))
            })
        })
        .map(String::from)
}

fn beats_baseline_ratio(
    candidate: &BTreeMap<usize, RegressionScores>,
    baseline: &BTreeMap<usize, RegressionScores>,
    margin: f64,
    min_folds: usize,
) -> Option<f64> {
    let shared: Vec<usize> = candidate
        .keys()
        .copied()
        .filter(|k| baseline.contains_key(k))
        .collect();
    if shared.len() < min_folds {
        return None;
    }
    if shared.iter().any(|f| candidate[f].mape >= baseline[f].mape) {
        return None;
    }
    let ratio = mean_metric(candidate, &shared, true) / mean_metric(baseline, &shared, true).max(1e-12);
    (ratio <= 1.0 - margin).then_some(ratio)
}

/// Select champion strictly beating best baseline across EVERY selection fold by `margin` (default 5%).
pub fn choose_champion(
    fold_scores: &FoldScores,
    margin: Option<f64>,
    min_folds: Option<usize>,
) -> Result<String, DomainError> {
    let m = margin.unwrap_or(MIN_BASELINE_MARGIN);
    let mf = min_folds.unwrap_or(MIN_SELECTION_FOLDS);
    let anchor = best_baseline(fold_scores)
        .ok_or_else(|| DomainError::InvalidPayload("seleksi membutuhkan minimal satu baseline".into()))?;

    let mut eligible: Vec<(&str, f64, f64)> = Vec::new();
    for (name, scores) in fold_scores {
        if BASELINES.contains(&name.as_str()) {
            continue;
        }
        if let Some(ratio) = beats_baseline_ratio(scores, &fold_scores[&anchor], m, mf) {
            let folds: Vec<usize> = scores.keys().copied().collect();
            let rmse = mean_metric(scores, &folds, false);
            eligible.push((name.as_str(), ratio, rmse));
        }
    }

    eligible.sort_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.2.total_cmp(&b.2)));
    Ok(eligible.first().map(|(name, _, _)| (*name).to_string()).unwrap_or(anchor))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(mapes: &[f64]) -> BTreeMap<usize, RegressionScores> {
        mapes
            .iter()
            .enumerate()
            .map(|(i, &m)| (i, RegressionScores { rmse: m, mape: m }))
            .collect()
    }

    #[test]
    fn champion_must_beat_baseline_by_5_pct_on_every_fold() {
        let mut s = FoldScores::new();
        s.insert("seasonal_naive".into(), mk(&[5.0, 5.0, 5.0, 5.0]));
        s.insert("sarimax".into(), mk(&[4.8, 4.8, 4.8, 4.8])); // only 4% better
        assert_eq!(choose_champion(&s, None, None).unwrap(), "seasonal_naive");

        s.insert("sarimax".into(), mk(&[4.7, 4.7, 4.7, 4.7])); // 6% better on all folds
        assert_eq!(choose_champion(&s, None, None).unwrap(), "sarimax");

        s.insert("sarimax".into(), mk(&[1.0, 1.0, 1.0, 5.0])); // fails last fold
        assert_eq!(choose_champion(&s, None, None).unwrap(), "seasonal_naive");
    }
}

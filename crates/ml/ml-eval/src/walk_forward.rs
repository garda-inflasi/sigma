//! Leakage-proof expanding walk-forward and embargoed time-series cross-validation splits.
//!
//! Mirrors `apps/ml/src/garda_ml/evaluation/walk_forward.py` verbatim.

use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::{
    MAX_LABEL_STALE_DAYS, N_HOLDOUT_FOLDS, N_ORIGINS_PER_FOLD, N_SELECTION_FOLDS,
    ORIGIN_STEP_DAYS, SELECTION_STEP_DAYS,
};
use ml_domain::entities::PriceSeries;

/// Build non-overlapping walk-forward origin blocks moving chronologically to `end_ts`.
pub fn build_walk_forward_folds(end_ts: NaiveDate) -> Vec<Vec<NaiveDate>> {
    build_walk_forward_folds_custom(
        end_ts,
        N_SELECTION_FOLDS + N_HOLDOUT_FOLDS,
        SELECTION_STEP_DAYS,
        N_ORIGINS_PER_FOLD,
        ORIGIN_STEP_DAYS,
    )
}

pub fn build_walk_forward_folds_custom(
    end_ts: NaiveDate,
    n_folds: usize,
    step_days: u32,
    n_origins: usize,
    origin_step_days: u32,
) -> Vec<Vec<NaiveDate>> {
    (1..=n_folds)
        .rev()
        .map(|k| {
            let start = end_ts - TimeDelta::days(i64::from(step_days) * k as i64);
            (0..n_origins)
                .map(|j| start + TimeDelta::days(i64::from(origin_step_days) * j as i64))
                .collect()
        })
        .collect()
}

/// Pair each fold block with the upper target boundary so folds never share future targets.
pub fn fold_boundaries(folds: &[Vec<NaiveDate>]) -> Vec<(usize, &[NaiveDate], Option<NaiveDate>)> {
    folds
        .iter()
        .enumerate()
        .map(|(i, block)| (i, block.as_slice(), folds.get(i + 1).and_then(|next| next.first().copied())))
        .collect()
}

/// Return observed log price at `pos + horizon` only when supported by a fresh genuine point.
pub fn actual_log_price(series: &PriceSeries, pos: usize, horizon: usize) -> Option<f64> {
    let target_idx = pos + horizon;
    let age = *series.ages.get(target_idx)?;
    if age > f64::from(MAX_LABEL_STALE_DAYS) || age >= horizon as f64 {
        return None;
    }
    series.log_prices.get(target_idx).copied()
}

/// Build forward time splits separated by at least `embargo_days` between train end and test start.
pub fn embargo_time_folds(dates: &[NaiveDate], n_folds: usize, embargo_days: u32) -> Vec<(Vec<usize>, Vec<usize>)> {
    let mut unique: Vec<NaiveDate> = dates.to_vec();
    unique.sort();
    unique.dedup();
    if unique.is_empty() || n_folds == 0 {
        return Vec::new();
    }
    let block_size = (unique.len() / (n_folds + 1)).max(1);
    let embargo = TimeDelta::days(i64::from(embargo_days));
    let mut folds = Vec::new();

    for idx in 0..n_folds {
        let offset = (n_folds - idx) * block_size;
        if unique.len() <= offset {
            continue;
        }
        let start_pos = unique.len() - offset;
        let fold_start = unique[start_pos];
        let fold_end = unique[(start_pos + block_size - 1).min(unique.len() - 1)];
        let train_cut = fold_start - embargo;

        let train_idx: Vec<usize> = dates
            .iter()
            .enumerate()
            .filter_map(|(i, &d)| (d < train_cut).then_some(i))
            .collect();
        let test_idx: Vec<usize> = dates
            .iter()
            .enumerate()
            .filter_map(|(i, &d)| (d >= fold_start && d <= fold_end).then_some(i))
            .collect();
        if !train_idx.is_empty() && !test_idx.is_empty() {
            folds.push((train_idx, test_idx));
        }
    }
    folds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embargo_folds_never_leak_within_embargo_window() {
        let base = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let dates: Vec<NaiveDate> = (0..120).map(|i| base + TimeDelta::days(i * 7)).collect();
        let folds = embargo_time_folds(&dates, 3, 30);
        assert_eq!(folds.len(), 3);
        for (tr, te) in folds {
            let max_tr = tr.iter().map(|&i| dates[i]).max().unwrap();
            let min_te = te.iter().map(|&i| dates[i]).min().unwrap();
            assert!(max_tr < min_te - TimeDelta::days(30));
        }
    }
}

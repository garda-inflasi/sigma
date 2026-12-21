//! Causal commodity price features (lags, rolling stats, volatility, field gap, forward labels).
//!
//! Mirrors `apps/ml/src/garda_ml/features/price_features.py`.

use ml_domain::constants::{DEFAULT_HORIZONS, DEFAULT_LAGS, MAX_LABEL_STALE_DAYS};
use ml_domain::entities::PriceSeries;

/// Causal price feature row + forward target labels (only valid when `future_age <= MAX_LABEL_STALE_DAYS`).
#[derive(Debug, Clone, PartialEq)]
pub struct PriceFeatureRow {
    pub lag_1: Option<f64>,
    pub lag_3: Option<f64>,
    pub lag_7: Option<f64>,
    pub lag_14: Option<f64>,
    pub lag_30: Option<f64>,
    pub ma_7: Option<f64>,
    pub ma_30: Option<f64>,
    pub vol_7: Option<f64>,
    pub vol_30: Option<f64>,
    pub umur_data: f64,
    pub target_h7: Option<f64>,
    pub target_h14: Option<f64>,
    pub target_h30: Option<f64>,
    pub bobot_h7: Option<f64>,
    pub bobot_h14: Option<f64>,
    pub bobot_h30: Option<f64>,
}

fn rolling_mean_causal(vals: &[f64], idx: usize, window: usize, min_periods: usize) -> Option<f64> {
    let start = idx.saturating_add(1).saturating_sub(window);
    let slice = &vals[start..=idx];
    let finite: Vec<f64> = slice.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.len() < min_periods {
        return None;
    }
    Some(finite.iter().sum::<f64>() / finite.len() as f64)
}

fn rolling_std_causal(vals: &[f64], idx: usize, window: usize, min_periods: usize) -> Option<f64> {
    let start = idx.saturating_add(1).saturating_sub(window);
    let finite: Vec<f64> = vals[start..=idx].iter().copied().filter(|v| v.is_finite()).collect();
    if finite.len() < min_periods || finite.len() < 2 {
        return None;
    }
    let mean = finite.iter().sum::<f64>() / finite.len() as f64;
    let var = finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (finite.len() - 1) as f64;
    Some(var.sqrt())
}

/// Extract strictly causal features and forward training labels for a regularized [`PriceSeries`].
pub fn extract_price_features(series: &PriceSeries) -> Vec<PriceFeatureRow> {
    let n = series.log_prices.len();
    let mut daily_ret = vec![f64::NAN; n];
    for i in 1..n {
        daily_ret[i] = series.log_prices[i] - series.log_prices[i - 1];
    }

    let lag_val = |i: usize, lag: u32| -> Option<f64> {
        let l = lag as usize;
        if i >= l {
            Some(series.log_prices[i] - series.log_prices[i - l])
        } else {
            None
        }
    };

    let target_for = |i: usize, h: u32| -> (Option<f64>, Option<f64>) {
        let ti = i + h as usize;
        if ti >= n {
            return (None, None);
        }
        let future_age = series.ages[ti];
        let valid = future_age <= f64::from(MAX_LABEL_STALE_DAYS) && future_age < f64::from(h);
        let t = valid.then(|| series.log_prices[ti] - series.log_prices[i]);
        let w = Some(series.weights[i].min(series.weights[ti]));
        (t, w)
    };

    let _ = DEFAULT_LAGS;
    let _ = DEFAULT_HORIZONS;

    (0..n)
        .map(|i| {
            let (t7, w7) = target_for(i, 7);
            let (t14, w14) = target_for(i, 14);
            let (t30, w30) = target_for(i, 30);
            PriceFeatureRow {
                lag_1: lag_val(i, 1),
                lag_3: lag_val(i, 3),
                lag_7: lag_val(i, 7),
                lag_14: lag_val(i, 14),
                lag_30: lag_val(i, 30),
                ma_7: rolling_mean_causal(&series.log_prices, i, 7, 3).map(|m| series.log_prices[i] - m),
                ma_30: rolling_mean_causal(&series.log_prices, i, 30, 7).map(|m| series.log_prices[i] - m),
                vol_7: rolling_std_causal(&daily_ret, i, 7, 3),
                vol_30: rolling_std_causal(&daily_ret, i, 30, 7),
                umur_data: series.ages[i],
                target_h7: t7,
                target_h14: t14,
                target_h30: t30,
                bobot_h7: w7,
                bobot_h14: w14,
                bobot_h30: w30,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeDelta};

    #[test]
    fn causal_features_are_invariant_to_future_mutations() {
        let base = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let make = |mutate_after: bool| PriceSeries {
            commodity_code: "CBM-KRT".into(),
            regency_code: "1171".into(),
            dates: (0..60).map(|i| base + TimeDelta::days(i)).collect(),
            log_prices: (0..60)
                .map(|i| {
                    let p = if mutate_after && i >= 40 { 99_999.0 } else { 40_000.0 + i as f64 * 100.0 };
                    p.ln()
                })
                .collect(),
            is_original: vec![true; 60],
            weights: vec![1.0; 60],
            ages: vec![0.0; 60],
            unit: "Rp/kg".into(),
            source_code: "PIHPS".into(),
        };

        let a = extract_price_features(&make(false));
        let b = extract_price_features(&make(true));
        for i in 0..40 {
            assert_eq!(a[i].lag_1, b[i].lag_1);
            assert_eq!(a[i].lag_7, b[i].lag_7);
            assert_eq!(a[i].lag_30, b[i].lag_30);
            assert_eq!(a[i].ma_7, b[i].ma_7);
            assert_eq!(a[i].vol_7, b[i].vol_7);
        }
    }
}

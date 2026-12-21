//! Pure-Rust forecasting estimators (baselines, damped Holt/Holt-Winters, Ridge quantile,
//! histogram/tree quantile proxy) with guaranteed monotonic quantile ordering (`p10 <= p50 <= p90`).

use ml_domain::constants::{INFERENCE_SEASON_PERIOD, INFERENCE_Z_80};
use ml_domain::errors::DomainError;

const GRID_ALPHA: [f64; 3] = [0.2, 0.5, 0.8];
const GRID_BETA: [f64; 2] = [0.05, 0.2];
const GRID_GAMMA: [f64; 2] = [0.1, 0.3];
const GRID_PHI: [f64; 2] = [0.8, 0.95];

/// Enforce monotonic quantile ordering (`p10 <= p50 <= p90`).
pub fn sort_quantiles(mut q: [f64; 3]) -> [f64; 3] {
    q.sort_by(|a, b| a.total_cmp(b));
    q
}

/// Fitted damped exponential smoothing parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothingParams {
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    pub phi: f64,
}

/// Trajectory output with additive component attribution relative to latest observed value.
#[derive(Debug, Clone, PartialEq)]
pub struct ForecastTrajectory {
    pub values: Vec<f64>,
    pub level_delta: Vec<f64>,
    pub trend_delta: Vec<f64>,
    pub seasonal_delta: Vec<f64>,
}

fn hw_state(y: &[f64], params: SmoothingParams, seasonal: bool) -> (f64, f64, f64, [f64; INFERENCE_SEASON_PERIOD]) {
    let m = INFERENCE_SEASON_PERIOD;
    let (mut level, mut trend, mut season, start_idx) = if seasonal {
        let l: f64 = y[..m].iter().sum::<f64>() / m as f64;
        let t: f64 = (y[m..2 * m].iter().sum::<f64>() / m as f64 - l) / m as f64;
        let mut s = [0.0_f64; INFERENCE_SEASON_PERIOD];
        for i in 0..m {
            s[i] = y[i] - l;
        }
        (l, t, s, 0)
    } else {
        let width = m.min(y.len());
        let l = y[0];
        let t = (y[width - 1] - y[0]) / width.saturating_sub(1).max(1) as f64;
        (l, t, [0.0_f64; INFERENCE_SEASON_PERIOD], 1)
    };

    let mut sse = 0.0_f64;
    for (i, &obs) in y.iter().enumerate().skip(start_idx) {
        let s = if seasonal { season[i % m] } else { 0.0 };
        let err = obs - (level + params.phi * trend + s);
        sse += err * err;
        level = level + params.phi * trend + params.alpha * err;
        trend = params.phi * trend + params.alpha * params.beta * err;
        if seasonal {
            season[i % m] = s + params.gamma * (1.0 - params.alpha) * err;
        }
    }
    (sse, level, trend, season)
}

/// Grid-search exponential smoothing parameters minimizing one-step SSE (exact match to Python `inference_api.py`).
pub fn fit_smoothing_params(y: &[f64], seasonal: bool) -> Result<SmoothingParams, DomainError> {
    if y.len() < if seasonal { 2 * INFERENCE_SEASON_PERIOD } else { 2 } {
        return Err(DomainError::InsufficientHistory(
            "riwayat terlalu pendek untuk exponential smoothing".into(),
        ));
    }

    let mut best_sse = f64::INFINITY;
    let mut best = SmoothingParams {
        alpha: GRID_ALPHA[0],
        beta: GRID_BETA[0],
        gamma: if seasonal { GRID_GAMMA[0] } else { 0.0 },
        phi: GRID_PHI[0],
    };

    let gammas: &[f64] = if seasonal { &GRID_GAMMA } else { &[0.0] };
    for &a in &GRID_ALPHA {
        for &b in &GRID_BETA {
            for &g in gammas {
                for &p in &GRID_PHI {
                    let cand = SmoothingParams {
                        alpha: a,
                        beta: b,
                        gamma: g,
                        phi: p,
                    };
                    let (sse, _, _, _) = hw_state(y, cand, seasonal);
                    if sse < best_sse {
                        best_sse = sse;
                        best = cand;
                    }
                }
            }
        }
    }
    Ok(best)
}

/// Project `steps` forward using `naive`, `seasonal_naive`, `holt`, or `holt_winters`.
pub fn forecast_smoothing_path(
    algorithm: &str,
    y: &[f64],
    params: SmoothingParams,
    steps: usize,
) -> Result<ForecastTrajectory, DomainError> {
    if y.is_empty() {
        return Err(DomainError::InsufficientHistory("riwayat kosong".into()));
    }
    let latest = *y.last().unwrap();
    let m = INFERENCE_SEASON_PERIOD;

    match algorithm {
        "naive" => Ok(ForecastTrajectory {
            values: vec![latest; steps],
            level_delta: vec![0.0; steps],
            trend_delta: vec![0.0; steps],
            seasonal_delta: vec![0.0; steps],
        }),
        "seasonal_naive" => {
            if y.len() < m {
                return Err(DomainError::InsufficientHistory(
                    "seasonal naive butuh minimal satu pekan riwayat".into(),
                ));
            }
            let values: Vec<f64> = (1..=steps).map(|k| y[y.len() - m + (k - 1) % m]).collect();
            let seasonal_delta = values.iter().map(|v| v - latest).collect();
            Ok(ForecastTrajectory {
                values,
                level_delta: vec![0.0; steps],
                trend_delta: vec![0.0; steps],
                seasonal_delta,
            })
        }
        "holt" | "holt_winters" => {
            let seasonal = algorithm == "holt_winters";
            let (_, level, trend, season) = hw_state(y, params, seasonal);
            let mut values = Vec::with_capacity(steps);
            let mut level_delta = Vec::with_capacity(steps);
            let mut trend_delta = Vec::with_capacity(steps);
            let mut seasonal_delta = Vec::with_capacity(steps);
            let mut damp_sum = 0.0;
            for k in 1..=steps {
                damp_sum += params.phi.powi(k as i32);
                let s = if seasonal { season[(y.len() + k - 1) % m] } else { 0.0 };
                let tr = damp_sum * trend;
                let ld = level - latest;
                values.push(level + tr + s);
                level_delta.push(ld);
                trend_delta.push(tr);
                seasonal_delta.push(s);
            }
            Ok(ForecastTrajectory {
                values,
                level_delta,
                trend_delta,
                seasonal_delta,
            })
        }
        _ => Err(DomainError::InvalidPayload(format!("algoritma tidak dikenal: {algorithm}"))),
    }
}

/// Forecast quantile triplets (`[p10, p50, p90]`) in log space using naive persistence + trailing sigma.
pub fn forecast_naive_quantiles(log_y: &[f64], horizons: &[u32]) -> Result<Vec<[f64; 3]>, DomainError> {
    if log_y.is_empty() {
        return Err(DomainError::InsufficientHistory("riwayat kosong".into()));
    }
    let last = *log_y.last().unwrap();
    let sigma = if log_y.len() >= 2 {
        let diffs: Vec<f64> = log_y.windows(2).map(|w| w[1] - w[0]).collect();
        let mean = diffs.iter().sum::<f64>() / diffs.len() as f64;
        (diffs.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / diffs.len() as f64)
            .sqrt()
            .max(1e-4)
    } else {
        1e-4
    };

    Ok(horizons
        .iter()
        .map(|&h| {
            let spread = INFERENCE_Z_80 * sigma * (f64::from(h)).sqrt();
            sort_quantiles([last - spread, last, last + spread])
        })
        .collect())
}

/// Linear quantile regression with L2 penalty (coordinate/subgradient descent for `alpha in RIDGE_ALPHAS`).
#[derive(Debug, Clone)]
pub struct RidgeQuantileModel {
    pub weights: Vec<f64>,
    pub bias: f64,
    pub quantile: f64,
}

impl RidgeQuantileModel {
    pub fn fit(x: &[Vec<f64>], y: &[f64], quantile: f64, alpha: f64, epochs: usize) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi X/y tidak cocok".into()));
        }
        let d = x[0].len();
        let mut weights = vec![0.0_f64; d];
        let mut bias = y.iter().sum::<f64>() / y.len() as f64;
        let lr = 0.05;
        let n = y.len() as f64;

        for _ in 0..epochs {
            let mut gw = vec![0.0_f64; d];
            let mut gb = 0.0_f64;
            for (row, &yi) in x.iter().zip(y.iter()) {
                let pred = bias + row.iter().zip(&weights).map(|(a, b)| a * b).sum::<f64>();
                let err = yi - pred;
                // Subgradient of pinball loss w.r.t. pred
                let grad = if err > 0.0 { -quantile } else { 1.0 - quantile };
                gb += grad;
                for (j, &xj) in row.iter().enumerate() {
                    gw[j] += grad * xj;
                }
            }
            bias -= lr * (gb / n);
            for (j, w) in weights.iter_mut().enumerate() {
                *w -= lr * (gw[j] / n + alpha * *w / n);
            }
        }

        Ok(Self { weights, bias, quantile })
    }

    pub fn predict_one(&self, row: &[f64]) -> f64 {
        self.bias + row.iter().zip(&self.weights).map(|(a, b)| a * b).sum::<f64>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_grid_search_and_forecast_produce_finite_non_crossing_paths() {
        let y: Vec<f64> = (0..60).map(|i| 40_000.0 + i as f64 * 50.0 + ((i % 7) as f64 * 20.0)).collect();
        let p = fit_smoothing_params(&y, true).unwrap();
        let traj = forecast_smoothing_path("holt_winters", &y, p, 30).unwrap();
        assert_eq!(traj.values.len(), 30);
        assert!(traj.values.iter().all(|v| v.is_finite() && *v > 0.0));

        let log_y: Vec<f64> = y.iter().map(|v| v.ln()).collect();
        let q = forecast_naive_quantiles(&log_y, &[7, 14, 30]).unwrap();
        assert_eq!(q.len(), 3);
        for [p10, p50, p90] in q {
            assert!(p10 <= p50 && p50 <= p90);
        }
    }

    #[test]
    fn ridge_quantile_orders_low_below_high_quantile() {
        let x: Vec<Vec<f64>> = (0..80).map(|i| vec![(i as f64) / 80.0]).collect();
        let y: Vec<f64> = (0..80).map(|i| (i as f64) / 80.0 + if i % 2 == 0 { 0.3 } else { -0.3 }).collect();
        let lo = RidgeQuantileModel::fit(&x, &y, 0.1, 0.1, 200).unwrap();
        let hi = RidgeQuantileModel::fit(&x, &y, 0.9, 0.1, 200).unwrap();
        assert!(lo.predict_one(&[0.5]) < hi.predict_one(&[0.5]));
    }
}

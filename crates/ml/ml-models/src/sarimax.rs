//! Pure-Rust SARIMAX `(1,1,1)(0,1,1,7)` state-space / conditional-sum-of-squares estimator
//! with optional exogenous covariates and non-crossing P10/P50/P90 quantiles (`25.2`).

use ml_domain::errors::DomainError;
use serde::{Deserialize, Serialize};

pub const Z_80: f64 = 1.2816;
pub const SEASON_PERIOD: usize = 7;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SarimaxParams {
    /// Non-seasonal AR(1) coefficient (`|phi| < 0.99`).
    pub phi: f64,
    /// Non-seasonal MA(1) coefficient (`|theta| < 0.99`).
    pub theta: f64,
    /// Weekly seasonal MA(7) coefficient (`|seasonal_theta| < 0.99`).
    pub seasonal_theta: f64,
    /// Optional linear coefficients for exogenous covariates.
    pub exog_betas: Vec<f64>,
    /// One-step residual standard deviation on differenced scale.
    pub residual_std: f64,
    pub last_diff_resid: f64,
    pub seasonal_resid_tail: Vec<f64>,
    pub history_tail: Vec<f64>,
}

/// Fit a regularized SARIMAX `(1,1,1)(0,1,1,7)` model via conditional sum of squares (CSS).
/// Uses seasonal + first differencing `w_t = (y_t - y_{t-1}) - (y_{t-7} - y_{t-8})`.
pub fn fit_sarimax(
    y: &[f64],
    exog: Option<&[Vec<f64>]>,
) -> Result<SarimaxParams, DomainError> {
    if y.len() < 30 {
        return Err(DomainError::InvalidPayload(format!(
            "sarimax membutuhkan minimal 30 observasi (diterima {})",
            y.len()
        )));
    }
    if y.iter().any(|v| !v.is_finite()) {
        return Err(DomainError::InvalidPayload("deret sarimax mengandung NaN/Inf".into()));
    }

    let n_exog = exog.and_then(|rows| rows.first()).map_or(0, Vec::len);
    if let Some(rows) = exog
        && rows.len() != y.len()
    {
        return Err(DomainError::InvalidPayload("panjang exog harus sama dengan y".into()));
    }

    // Seasonal + first difference: w[t] = (y[t] - y[t-1]) - (y[t-7] - y[t-8])
    let start = SEASON_PERIOD + 1;
    let w: Vec<f64> = (start..y.len())
        .map(|t| (y[t] - y[t - 1]) - (y[t - SEASON_PERIOD] - y[t - SEASON_PERIOD - 1]))
        .collect();

    // Estimate regularized exogenous betas on w[t] if provided.
    let mut exog_betas = vec![0.0; n_exog];
    if let Some(rows) = exog
        && n_exog > 0
    {
        let mut xtx = vec![vec![0.0; n_exog]; n_exog];
        let mut xty = vec![0.0; n_exog];
        for (idx, &wt) in w.iter().enumerate() {
            let t = idx + start;
            for i in 0..n_exog {
                let xi = rows[t][i] - rows[t - 1][i];
                xty[i] += xi * wt;
                for j in 0..n_exog {
                    let xj = rows[t][j] - rows[t - 1][j];
                    xtx[i][j] += xi * xj;
                }
            }
        }
        for (i, row) in xtx.iter_mut().enumerate() {
            row[i] += 1.0; // ridge stabilizer
        }
        exog_betas = solve_linear_system(&xtx, &xty).unwrap_or_else(|| vec![0.0; n_exog]);
    }

    // Remove exogenous contribution before CSS grid search on (phi, theta, seasonal_theta).
    let w_adj: Vec<f64> = w
        .iter()
        .enumerate()
        .map(|(idx, &wt)| {
            let mut adj = wt;
            if let Some(rows) = exog {
                let t = idx + start;
                for (j, &b) in exog_betas.iter().enumerate() {
                    adj -= b * (rows[t][j] - rows[t - 1][j]);
                }
            }
            adj
        })
        .collect();

    let grid = [-0.6_f64, -0.3, 0.0, 0.3, 0.6];
    let mut best = (0.0, 0.0, 0.0);
    let mut best_sse = f64::INFINITY;
    let mut best_resids = vec![0.0; w_adj.len()];

    for &phi in &grid {
        for &theta in &grid {
            for &stheta in &grid {
                let mut e = vec![0.0; w_adj.len()];
                let mut sse = 0.0;
                for t in 1..w_adj.len() {
                    let e_prev = e[t - 1];
                    let e_seas = if t >= SEASON_PERIOD {
                        e[t - SEASON_PERIOD]
                    } else {
                        0.0
                    };
                    let pred = phi * w_adj[t - 1] + theta * e_prev + stheta * e_seas;
                    let r = w_adj[t] - pred;
                    if !r.is_finite() {
                        sse = f64::INFINITY;
                        break;
                    }
                    e[t] = r.clamp(-1e6, 1e6);
                    sse += e[t] * e[t];
                }
                // Slight L2 shrinkage toward parsimonious zero coefficients.
                sse *= 1.0 + 0.01 * (phi * phi + theta * theta + stheta * stheta);
                if sse < best_sse {
                    best_sse = sse;
                    best = (phi, theta, stheta);
                    best_resids = e;
                }
            }
        }
    }

    let dof = best_resids.len().saturating_sub(3).max(1) as f64;
    let var = best_resids.iter().map(|r| r * r).sum::<f64>() / dof;
    let std = var.sqrt().max(1.0);
    let last_diff_resid = best_resids.last().copied().unwrap_or(0.0);
    let s_start = best_resids.len().saturating_sub(SEASON_PERIOD);
    let seasonal_resid_tail = best_resids[s_start..].to_vec();
    let h_start = y.len().saturating_sub(SEASON_PERIOD + 1);
    let history_tail = y[h_start..].to_vec();

    Ok(SarimaxParams {
        phi: best.0,
        theta: best.1,
        seasonal_theta: best.2,
        exog_betas,
        residual_std: std,
        last_diff_resid,
        seasonal_resid_tail,
        history_tail,
    })
}

/// Forecast non-crossing `(p10, p50, p90)` quantiles for `horizon` steps ahead.
pub fn predict_sarimax(
    params: &SarimaxParams,
    horizon: usize,
    future_exog: Option<&[Vec<f64>]>,
) -> Vec<(f64, f64, f64)> {
    let mut hist = params.history_tail.clone();
    let mut resids = params.seasonal_resid_tail.clone();
    let mut out = Vec::with_capacity(horizon);

    for h in 0..horizon {
        let len = hist.len();
        let w_prev = if len >= SEASON_PERIOD + 2 {
            (hist[len - 1] - hist[len - 2]) - (hist[len - 1 - SEASON_PERIOD] - hist[len - 2 - SEASON_PERIOD])
        } else {
            0.0
        };
        let e_prev = if h == 0 { params.last_diff_resid } else { 0.0 };
        let e_seas = if h < resids.len() { resids[h] } else { 0.0 };
        let mut w_hat = params.phi * w_prev + params.theta * e_prev + params.seasonal_theta * e_seas;
        if let Some(rows) = future_exog
            && let Some(row) = rows.get(h)
        {
            for (b, x) in params.exog_betas.iter().zip(row.iter()) {
                w_hat += b * x;
            }
        }
        let y_prev = hist[len - 1];
        let y_s = if len >= SEASON_PERIOD { hist[len - SEASON_PERIOD] } else { y_prev };
        let y_s1 = if len > SEASON_PERIOD { hist[len - SEASON_PERIOD - 1] } else { y_s };
        let p50 = (y_prev + (y_s - y_s1) + w_hat).max(1.0);
        let spread = Z_80 * params.residual_std * ((h + 1) as f64).sqrt();
        let p10 = (p50 - spread).max(1.0);
        let p90 = (p50 + spread).max(p50);
        hist.push(p50);
        resids.push(0.0);
        out.push((p10, p50, p90));
    }
    out
}

fn solve_linear_system(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut r = row.clone();
            r.push(b[i]);
            r
        })
        .collect();
    for i in 0..n {
        let mut pivot = i;
        for row in (i + 1)..n {
            if m[row][i].abs() > m[pivot][i].abs() {
                pivot = row;
            }
        }
        if m[pivot][i].abs() < 1e-12 {
            return None;
        }
        m.swap(i, pivot);
        let div = m[i][i];
        for cell in m[i].iter_mut().take(n + 1).skip(i) {
            *cell /= div;
        }
        for row in 0..n {
            if row != i {
                let factor = m[row][i];
                for col in i..=n {
                    m[row][col] -= factor * m[i][col];
                }
            }
        }
    }
    Some(m.into_iter().map(|r| r[n]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sarimax_fits_seasonal_series_and_outputs_non_crossing_quantiles() {
        let y: Vec<f64> = (0..120)
            .map(|t| 14000.0 + 15.0 * (t as f64) + 300.0 * ((t % 7) as f64 - 3.0))
            .collect();
        let params = fit_sarimax(&y, None).expect("fit sarimax");
        let preds = predict_sarimax(&params, 14, None);
        assert_eq!(preds.len(), 14);
        for (p10, p50, p90) in preds {
            assert!(p10 <= p50 && p50 <= p90, "crossing quantile: {p10} {p50} {p90}");
            assert!(p50.is_finite() && p50 > 0.0);
        }
    }
}

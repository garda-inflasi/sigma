//! Closed-form ridge regression on standardized features, with linear SHAP contributions.

use ml_domain::errors::DomainError;
use serde::{Deserialize, Serialize};

/// `y = intercept + sum(coef_k * (x_k - mean_k) / scale_k)`, fitted by `(Z'Z + lambda * n * I) b = Z'(y - mean_y)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RidgeRegression {
    pub intercept: f64,
    pub coef: Vec<f64>,
    pub means: Vec<f64>,
    pub scales: Vec<f64>,
    pub lambda: f64,
}

/// Solve `a x = b` for a symmetric positive-definite `a` (Cholesky); `None` when `a` is not SPD.
pub fn solve_spd(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if a.len() != n || a.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut l = vec![vec![0.0_f64; n]; n];
    for i in 0..n {
        for j in 0..=i {
            let s: f64 = (0..j).map(|k| l[i][k] * l[j][k]).sum();
            if i == j {
                let d = a[i][i] - s;
                if d.is_nan() || d <= 1e-14 {
                    return None;
                }
                l[i][j] = d.sqrt();
            } else {
                l[i][j] = (a[i][j] - s) / l[j][j];
            }
        }
    }
    let mut z = vec![0.0_f64; n];
    for i in 0..n {
        let s: f64 = (0..i).map(|k| l[i][k] * z[k]).sum();
        z[i] = (b[i] - s) / l[i][i];
    }
    let mut x = vec![0.0_f64; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|k| l[k][i] * x[k]).sum();
        x[i] = (z[i] - s) / l[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

impl RidgeRegression {
    pub fn fit(x: &[Vec<f64>], y: &[f64], lambda: f64) -> Result<Self, DomainError> {
        let n = x.len();
        if n == 0 || n != y.len() {
            return Err(DomainError::InvalidPayload(
                "dimensi x dan y ridge tidak valid".into(),
            ));
        }
        let d = x[0].len();
        if x.iter().any(|r| r.len() != d) || x.iter().flatten().chain(y).any(|v| !v.is_finite()) {
            return Err(DomainError::InvalidPayload(
                "data ridge tidak lengkap atau mengandung NaN/Inf".into(),
            ));
        }
        let nf = n as f64;
        let means: Vec<f64> = (0..d).map(|k| x.iter().map(|r| r[k]).sum::<f64>() / nf).collect();
        let scales: Vec<f64> = (0..d)
            .map(|k| {
                let var = x.iter().map(|r| (r[k] - means[k]).powi(2)).sum::<f64>() / nf;
                if var.sqrt() > 1e-12 { var.sqrt() } else { 1.0 }
            })
            .collect();
        let y_mean = y.iter().sum::<f64>() / nf;
        let z: Vec<Vec<f64>> = x
            .iter()
            .map(|r| (0..d).map(|k| (r[k] - means[k]) / scales[k]).collect())
            .collect();
        let mut a = vec![vec![0.0_f64; d]; d];
        let mut b = vec![0.0_f64; d];
        for (row, &yi) in z.iter().zip(y) {
            for i in 0..d {
                b[i] += row[i] * (yi - y_mean);
                for j in 0..=i {
                    a[i][j] += row[i] * row[j];
                }
            }
        }
        let penalty = lambda.max(1e-8) * nf;
        for i in 0..d {
            for j in 0..i {
                a[j][i] = a[i][j];
            }
            a[i][i] += penalty;
        }
        let coef = if d == 0 {
            Vec::new()
        } else {
            solve_spd(&a, &b)
                .ok_or_else(|| DomainError::InvalidPayload("sistem ridge tidak dapat diselesaikan".into()))?
        };
        Ok(Self {
            intercept: y_mean,
            coef,
            means,
            scales,
            lambda,
        })
    }

    /// Contribution of every feature relative to the training mean (exact linear SHAP).
    pub fn contributions(&self, x: &[f64]) -> Vec<f64> {
        self.coef
            .iter()
            .enumerate()
            .map(|(k, c)| c * (x.get(k).copied().unwrap_or(self.means[k]) - self.means[k]) / self.scales[k])
            .collect()
    }

    pub fn predict_one(&self, x: &[f64]) -> f64 {
        self.intercept + self.contributions(x).iter().sum::<f64>()
    }

    /// Coefficients on the original feature scale.
    pub fn raw_coefficients(&self) -> Vec<f64> {
        self.coef.iter().zip(&self.scales).map(|(c, s)| c / s).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ridge_recovers_coefficients_and_contributions_sum_to_the_prediction() {
        let x: Vec<Vec<f64>> = (0..200)
            .map(|i| vec![(i % 13) as f64, ((i * 5) % 7) as f64 * 10.0])
            .collect();
        let y: Vec<f64> = x.iter().map(|r| 3.0 + 0.7 * r[0] - 0.05 * r[1]).collect();
        let m = RidgeRegression::fit(&x, &y, 1e-6).unwrap();
        let raw = m.raw_coefficients();
        assert!(
            (raw[0] - 0.7).abs() < 1e-3 && (raw[1] + 0.05).abs() < 1e-3,
            "{raw:?}"
        );
        let row = [4.0, 30.0];
        let pred = m.predict_one(&row);
        assert!((pred - (3.0 + 2.8 - 1.5)).abs() < 1e-3);
        assert!((m.intercept + m.contributions(&row).iter().sum::<f64>() - pred).abs() < 1e-12);
        // A constant column gets no weight instead of breaking the solve.
        let flat: Vec<Vec<f64>> = x.iter().map(|r| vec![r[0], 1.0]).collect();
        let m = RidgeRegression::fit(&flat, &y, 0.1).unwrap();
        assert_eq!(m.coef[1], 0.0);
        assert!(solve_spd(&[vec![0.0]], &[1.0]).is_none());
    }
}

//! Pure-Rust binary risk classifier (L2-regularized Logistic Regression + auxiliary label rule).

use ml_domain::errors::DomainError;

pub fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z.clamp(-50.0, 50.0)).exp())
}

/// Binary risk label helper for `INDEKS_PANGAN`: `MA7(index)[t + horizon] > index[t]`.
pub fn auxiliary_pressure_label(index_series: &[f64], t: usize, horizon: usize) -> Option<u8> {
    let target = t + horizon;
    if target >= index_series.len() || target < 6 {
        return None;
    }
    let ma7 = index_series[target - 6..=target].iter().sum::<f64>() / 7.0;
    Some(u8::from(ma7 > index_series[t]))
}

/// L2-regularized binary logistic regression (`C = 1.0` default matching `logistic.py`).
#[derive(Debug, Clone)]
pub struct LogisticRiskModel {
    pub weights: Vec<f64>,
    pub bias: f64,
    pub means: Vec<f64>,
    pub stds: Vec<f64>,
}

impl LogisticRiskModel {
    pub fn fit(x: &[Vec<f64>], y: &[u8], c_reg: f64, epochs: usize) -> Result<Self, DomainError> {
        if x.is_empty() || x.len() != y.len() {
            return Err(DomainError::InvalidPayload("dimensi X/y tidak cocok".into()));
        }
        let n = x.len();
        let d = x[0].len();
        let mut means = vec![0.0; d];
        let mut stds = vec![1.0; d];
        for j in 0..d {
            let m = x.iter().map(|r| r[j]).sum::<f64>() / n as f64;
            let s = (x.iter().map(|r| (r[j] - m).powi(2)).sum::<f64>() / n as f64)
                .sqrt()
                .max(1e-6);
            means[j] = m;
            stds[j] = s;
        }

        let mut weights = vec![0.0; d];
        let mut bias = 0.0;
        let lambda = 1.0 / c_reg.max(1e-6);
        let lr = 0.1;

        for _ in 0..epochs {
            let mut gw = vec![0.0; d];
            let mut gb = 0.0;
            for (row, &yi) in x.iter().zip(y.iter()) {
                let mut z = bias;
                for j in 0..d {
                    z += weights[j] * ((row[j] - means[j]) / stds[j]);
                }
                let err = sigmoid(z) - f64::from(yi);
                gb += err;
                for j in 0..d {
                    gw[j] += err * ((row[j] - means[j]) / stds[j]);
                }
            }
            bias -= lr * (gb / n as f64);
            for j in 0..d {
                weights[j] -= lr * (gw[j] / n as f64 + lambda * weights[j] / n as f64);
            }
        }

        Ok(Self {
            weights,
            bias,
            means,
            stds,
        })
    }

    pub fn predict_proba_one(&self, row: &[f64]) -> f64 {
        let mut z = self.bias;
        for j in 0..self.weights.len() {
            z += self.weights[j] * ((row[j] - self.means[j]) / self.stds[j]);
        }
        sigmoid(z)
    }

    pub fn predict_proba(&self, rows: &[Vec<f64>]) -> Vec<f64> {
        rows.iter().map(|r| self.predict_proba_one(r)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logistic_classifier_separates_linearly_separable_risk_data() {
        let x: Vec<Vec<f64>> = (0..40).map(|i| vec![(i as f64) - 20.0]).collect();
        let y: Vec<u8> = (0..40).map(|i| u8::from(i >= 20)).collect();
        let m = LogisticRiskModel::fit(&x, &y, 1.0, 300).unwrap();
        assert!(m.predict_proba_one(&[-10.0]) < 0.2);
        assert!(m.predict_proba_one(&[10.0]) > 0.8);
    }
}

//! Native spatial models over the regency graph:
//!
//! * [`SpatialSarModel`]: a spatial autoregressive lag model for the h-step log return of a commodity in one
//!   regency, from its own lags, the attention-weighted lagged returns of its neighbours and exogenous
//!   pressure (neighbour surplus, road disruptions). Attention is a softmax over neighbours of
//!   `ln(w_ij) + kappa * corr_ij`, so closer neighbours whose prices move together count more. The
//!   coefficients are a ridge closed form, and the neighbour block is reported as its own contribution.
//! * [`global_morans_i`]: global Moran's I with its normal-approximation z-score.

use ml_domain::errors::DomainError;
use serde::{Deserialize, Serialize};

use crate::linear::RidgeRegression;

/// One neighbour of a regency at the forecast origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SarNeighbour {
    pub kode: String,
    /// Row-normalized graph weight (travel time, disruptions).
    pub weight: f64,
    /// Correlation of recent daily returns with the regency itself.
    pub correlation: f64,
    /// Lagged returns of the neighbour, in the same order for every neighbour.
    pub lagged: Vec<f64>,
}

/// Inputs of one regency at one origin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SarRow {
    pub own: Vec<f64>,
    pub neighbours: Vec<SarNeighbour>,
    pub exog: Vec<f64>,
}

/// Softmax attention over neighbours with a positive weight.
pub fn attention_weights(neighbours: &[SarNeighbour], kappa: f64) -> Vec<f64> {
    let scores: Vec<Option<f64>> = neighbours
        .iter()
        .map(|n| {
            (n.weight > 0.0 && n.weight.is_finite())
                .then(|| n.weight.ln() + kappa * n.correlation.clamp(-1.0, 1.0))
        })
        .collect();
    let max = scores.iter().flatten().copied().fold(f64::NEG_INFINITY, f64::max);
    if !max.is_finite() {
        return vec![0.0; neighbours.len()];
    }
    let exp: Vec<f64> = scores
        .iter()
        .map(|s| s.map_or(0.0, |v| (v - max).exp()))
        .collect();
    let total: f64 = exp.iter().sum();
    exp.iter().map(|e| e / total).collect()
}

/// Spatial autoregressive lag model with graph attention, fitted in closed form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpatialSarModel {
    pub kappa: f64,
    pub n_own: usize,
    pub n_lag: usize,
    pub n_exog: usize,
    pub ridge: RidgeRegression,
}

impl SpatialSarModel {
    /// Design vector: own lags, attention-weighted neighbour lags, exogenous terms.
    pub fn design(row: &SarRow, kappa: f64, n_lag: usize) -> Vec<f64> {
        let alpha = attention_weights(&row.neighbours, kappa);
        let mut spatial = vec![0.0_f64; n_lag];
        for (a, n) in alpha.iter().zip(&row.neighbours) {
            for (k, s) in spatial.iter_mut().enumerate() {
                *s += a * n.lagged.get(k).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            }
        }
        row.own
            .iter()
            .copied()
            .chain(spatial)
            .chain(row.exog.iter().copied())
            .collect()
    }

    pub fn fit(rows: &[SarRow], targets: &[f64], kappa: f64, lambda: f64) -> Result<Self, DomainError> {
        let first = rows
            .first()
            .ok_or_else(|| DomainError::InvalidPayload("baris SAR kosong".into()))?;
        let (n_own, n_exog) = (first.own.len(), first.exog.len());
        let n_lag = rows
            .iter()
            .flat_map(|r| r.neighbours.iter().map(|n| n.lagged.len()))
            .max()
            .unwrap_or(0);
        if rows
            .iter()
            .any(|r| r.own.len() != n_own || r.exog.len() != n_exog)
        {
            return Err(DomainError::InvalidPayload(
                "dimensi baris SAR tidak seragam".into(),
            ));
        }
        let x: Vec<Vec<f64>> = rows.iter().map(|r| Self::design(r, kappa, n_lag)).collect();
        let ridge = RidgeRegression::fit(&x, targets, lambda)?;
        Ok(Self {
            kappa,
            n_own,
            n_lag,
            n_exog,
            ridge,
        })
    }

    pub fn predict(&self, row: &SarRow) -> f64 {
        self.ridge.predict_one(&Self::design(row, self.kappa, self.n_lag))
    }

    /// Contribution of the neighbour block to the prediction, relative to average training conditions.
    pub fn neighbour_contribution(&self, row: &SarRow) -> f64 {
        let c = self
            .ridge
            .contributions(&Self::design(row, self.kappa, self.n_lag));
        c.iter().skip(self.n_own).take(self.n_lag).sum()
    }

    /// Raw-scale spillover coefficients of the attention-weighted neighbour lags.
    pub fn spillover_coefficients(&self) -> Vec<f64> {
        self.ridge
            .raw_coefficients()
            .into_iter()
            .skip(self.n_own)
            .take(self.n_lag)
            .collect()
    }
}

/// Global Moran's I under the normality assumption.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MoranResult {
    pub i: f64,
    pub expected: f64,
    pub variance: f64,
    pub z: f64,
    /// Two-sided p-value from the normal approximation.
    pub p_value: f64,
    pub n: usize,
}

/// Standard normal CDF (Abramowitz & Stegun 7.1.26, |error| < 1.5e-7).
pub fn normal_cdf(z: f64) -> f64 {
    let x = z.abs() / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736 + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let erf = 1.0 - poly * (-x * x).exp();
    if z >= 0.0 {
        0.5 * (1.0 + erf)
    } else {
        0.5 * (1.0 - erf)
    }
}

/// Global Moran's I of `values` under spatial weights `weights[i][j]` (diagonal ignored).
/// `None` with fewer than 3 regions, no links, or no variation.
pub fn global_morans_i(values: &[f64], weights: &[Vec<f64>]) -> Option<MoranResult> {
    let n = values.len();
    if n < 3 || weights.len() != n || weights.iter().any(|r| r.len() != n) {
        return None;
    }
    let w = |i: usize, j: usize| if i == j { 0.0 } else { weights[i][j] };
    let mean = values.iter().sum::<f64>() / n as f64;
    let z: Vec<f64> = values.iter().map(|v| v - mean).collect();
    let m2: f64 = z.iter().map(|v| v * v).sum();
    let (mut s0, mut cross, mut s1) = (0.0, 0.0, 0.0);
    let mut s2 = 0.0;
    for i in 0..n {
        let (mut out, mut inc) = (0.0, 0.0);
        for j in 0..n {
            s0 += w(i, j);
            cross += w(i, j) * z[i] * z[j];
            s1 += 0.5 * (w(i, j) + w(j, i)).powi(2);
            out += w(i, j);
            inc += w(j, i);
        }
        s2 += (out + inc).powi(2);
    }
    if s0 <= 0.0 || m2 <= 1e-18 {
        return None;
    }
    let nf = n as f64;
    let i_stat = nf / s0 * cross / m2;
    let expected = -1.0 / (nf - 1.0);
    let variance =
        (nf * nf * s1 - nf * s2 + 3.0 * s0 * s0) / ((nf * nf - 1.0) * s0 * s0) - expected * expected;
    let z_score = if variance > 0.0 {
        (i_stat - expected) / variance.sqrt()
    } else {
        0.0
    };
    Some(MoranResult {
        i: i_stat,
        expected,
        variance,
        z: z_score,
        p_value: (2.0 * (1.0 - normal_cdf(z_score.abs()))).clamp(0.0, 1.0),
        n,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morans_i_matches_a_hand_computed_line_graph() {
        // 1-2-3-4 in a line, binary links: I = 1/3, E[I] = -1/3, Var = 4/27, z = sqrt(3).
        let w = vec![
            vec![0.0, 1.0, 0.0, 0.0],
            vec![1.0, 0.0, 1.0, 0.0],
            vec![0.0, 1.0, 0.0, 1.0],
            vec![0.0, 0.0, 1.0, 0.0],
        ];
        let m = global_morans_i(&[1.0, 2.0, 3.0, 4.0], &w).unwrap();
        assert!((m.i - 1.0 / 3.0).abs() < 1e-12);
        assert!((m.expected + 1.0 / 3.0).abs() < 1e-12);
        assert!((m.variance - 4.0 / 27.0).abs() < 1e-12);
        assert!((m.z - 3.0_f64.sqrt()).abs() < 1e-12);
        assert!((m.p_value - 0.0833).abs() < 1e-3, "{}", m.p_value);
        // Alternating values are negatively autocorrelated.
        assert!(global_morans_i(&[1.0, 4.0, 1.0, 4.0], &w).unwrap().i < 0.0);
        assert!(global_morans_i(&[2.0, 2.0, 2.0, 2.0], &w).is_none());
        assert!((normal_cdf(1.96) - 0.975).abs() < 1e-4);
    }

    #[test]
    fn sar_recovers_a_planted_spillover_coefficient() {
        // Ring of 8 regencies; each target loads 0.6 on the weighted neighbour return and 0.2 on its own.
        let n_reg = 8;
        let mut state = 7_u64;
        let mut noise = || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((state >> 11) as f64 / (1u64 << 53) as f64) - 0.5
        };
        let mut rows = Vec::new();
        let mut targets = Vec::new();
        for _t in 0..150 {
            let r: Vec<f64> = (0..n_reg).map(|_| noise() * 0.1).collect();
            for i in 0..n_reg {
                let (a, b) = ((i + n_reg - 1) % n_reg, (i + 1) % n_reg);
                let neighbours = vec![
                    SarNeighbour {
                        kode: a.to_string(),
                        weight: 0.7,
                        correlation: 0.0,
                        lagged: vec![r[a]],
                    },
                    SarNeighbour {
                        kode: b.to_string(),
                        weight: 0.3,
                        correlation: 0.0,
                        lagged: vec![r[b]],
                    },
                ];
                let spill = 0.7 * r[a] + 0.3 * r[b];
                targets.push(0.6 * spill + 0.2 * r[i] + noise() * 0.002);
                rows.push(SarRow {
                    own: vec![r[i]],
                    neighbours,
                    exog: vec![0.0],
                });
            }
        }
        let m = SpatialSarModel::fit(&rows, &targets, 0.0, 1e-6).unwrap();
        let beta = m.spillover_coefficients();
        assert_eq!(beta.len(), 1);
        assert!((beta[0] - 0.6).abs() < 0.02, "spillover {beta:?}");
        let pred = m.predict(&rows[0]);
        assert!((pred - targets[0]).abs() < 0.01);
        // Kappa favours correlated neighbours.
        let nb = vec![
            SarNeighbour {
                kode: "a".into(),
                weight: 0.5,
                correlation: 0.9,
                lagged: vec![],
            },
            SarNeighbour {
                kode: "b".into(),
                weight: 0.5,
                correlation: -0.5,
                lagged: vec![],
            },
            SarNeighbour {
                kode: "c".into(),
                weight: 0.0,
                correlation: 1.0,
                lagged: vec![],
            },
        ];
        let a = attention_weights(&nb, 2.0);
        assert!(a[0] > a[1] && a[2] == 0.0 && (a.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }
}

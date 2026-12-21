//! Concept drift detection (`PSI` & `Page-Hinkley`) and Reconciliation Gate.
//!
//! Decides whether incoming delta data can safely be served via incremental update or requires
//! a full rebuild from `gold/snapshots/`.

/// Decision produced by the reconciliation & drift gate after an incremental update.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateDecision {
    /// Promote updated incremental model/state into `manifests/active.json` and serving tables.
    PromoteIncremental { psi: f64, mape_delta: f64 },
    /// Reject candidate update; keep currently active version untouched.
    RejectRegression { reason: String },
    /// Promote or hold and schedule a full rebuild from `gold/snapshots/`.
    TriggerFullRetrain { reason: String, psi: f64 },
}

/// Compute Population Stability Index (PSI) between reference and incoming delta distributions.
///
/// Typical interpretation: `< 0.10` stable, `0.10–0.25` moderate shift, `>= 0.25` major drift.
pub fn population_stability_index(reference: &[f64], current: &[f64], bins: usize) -> f64 {
    if reference.is_empty() || current.is_empty() || bins < 2 {
        return 0.0;
    }
    let min_v = reference
        .iter()
        .chain(current.iter())
        .copied()
        .fold(f64::INFINITY, f64::min);
    let max_v = reference
        .iter()
        .chain(current.iter())
        .copied()
        .fold(f64::NEG_INFINITY, f64::max);
    let span = (max_v - min_v).max(1e-9);
    let width = span / bins as f64;

    let mut ref_cnt = vec![0.0_f64; bins];
    let mut cur_cnt = vec![0.0_f64; bins];
    let bucket = |v: f64| -> usize { ((v - min_v) / width).floor().clamp(0.0, (bins - 1) as f64) as usize };

    for &v in reference {
        ref_cnt[bucket(v)] += 1.0;
    }
    for &v in current {
        cur_cnt[bucket(v)] += 1.0;
    }

    let eps = 1e-6;
    let rn = reference.len() as f64;
    let cn = current.len() as f64;
    (0..bins)
        .map(|i| {
            let p = (ref_cnt[i] / rn).max(eps);
            let q = (cur_cnt[i] / cn).max(eps);
            (q - p) * (q / p).ln()
        })
        .sum()
}

/// Streaming Page-Hinkley drift detector monitoring residual/error shifts.
#[derive(Debug, Clone)]
pub struct PageHinkley {
    delta: f64,
    threshold: f64,
    mean: f64,
    cum_sum: f64,
    min_cum: f64,
    count: u64,
}

impl PageHinkley {
    pub fn new(delta: f64, threshold: f64) -> Self {
        Self {
            delta,
            threshold,
            mean: 0.0,
            cum_sum: 0.0,
            min_cum: 0.0,
            count: 0,
        }
    }

    /// Feed a new residual/error metric; returns `true` when sustained drift is detected.
    pub fn update(&mut self, value: f64) -> bool {
        self.count += 1;
        self.mean += (value - self.mean) / self.count as f64;
        self.cum_sum += value - self.mean - self.delta;
        if self.cum_sum < self.min_cum {
            self.min_cum = self.cum_sum;
        }
        (self.cum_sum - self.min_cum) > self.threshold
    }
}

/// Reconciliation Gate checking candidate incremental update against active baseline & PSI drift.
pub fn evaluate_reconciliation_gate(
    active_mape: f64,
    candidate_mape: f64,
    max_regression_pp: f64,
    psi: f64,
    psi_retrain_threshold: f64,
) -> UpdateDecision {
    if !candidate_mape.is_finite() {
        return UpdateDecision::RejectRegression {
            reason: "MAPE kandidat tidak hingga".into(),
        };
    }
    let delta = candidate_mape - active_mape;
    if delta > max_regression_pp {
        return UpdateDecision::RejectRegression {
            reason: format!(
                "regresi MAPE +{delta:.2} pp melebihi batas +{max_regression_pp:.2} pp"
            ),
        };
    }
    if psi >= psi_retrain_threshold {
        return UpdateDecision::TriggerFullRetrain {
            reason: format!("drift distribusi terdeteksi (PSI {psi:.3} >= {psi_retrain_threshold:.3})"),
            psi,
        };
    }
    UpdateDecision::PromoteIncremental {
        psi,
        mape_delta: delta,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drift_detector_and_reconciliation_gate_behave_accurately() {
        let ref_dist: Vec<f64> = (0..100).map(|i| i as f64).collect();
        let same = ref_dist.clone();
        let shifted: Vec<f64> = (0..100).map(|i| (i + 200) as f64).collect();

        assert!(population_stability_index(&ref_dist, &same, 10) < 0.01);
        assert!(population_stability_index(&ref_dist, &shifted, 10) > 0.25);

        assert!(matches!(
            evaluate_reconciliation_gate(5.0, 4.9, 0.5, 0.05, 0.25),
            UpdateDecision::PromoteIncremental { .. }
        ));
        assert!(matches!(
            evaluate_reconciliation_gate(5.0, 6.2, 0.5, 0.05, 0.25),
            UpdateDecision::RejectRegression { .. }
        ));
        assert!(matches!(
            evaluate_reconciliation_gate(5.0, 5.1, 0.5, 0.40, 0.25),
            UpdateDecision::TriggerFullRetrain { .. }
        ));

        let mut ph = PageHinkley::new(0.05, 5.0);
        for _ in 0..20 {
            assert!(!ph.update(1.0));
        }
        let mut drifted = false;
        for _ in 0..20 {
            if ph.update(4.0) {
                drifted = true;
                break;
            }
        }
        assert!(drifted);
    }
}

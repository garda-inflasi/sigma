//! Optional MLflow experiment tracking hook (`26.1`).
//! Failures or absent `MLFLOW_TRACKING_URI` MUST NEVER abort a training cycle.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MlflowConfig {
    pub tracking_uri: Option<String>,
    pub experiment_name: String,
}

impl MlflowConfig {
    pub fn from_env() -> Self {
        let uri = std::env::var("MLFLOW_TRACKING_URI")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let experiment_name = std::env::var("MLFLOW_EXPERIMENT_NAME")
            .unwrap_or_else(|_| "garda-inflasi-mlv2".into());
        Self {
            tracking_uri: uri,
            experiment_name,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.tracking_uri.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunLogPayload {
    pub cycle_id: String,
    pub model_name: String,
    pub params: BTreeMap<String, String>,
    pub metrics: BTreeMap<String, f64>,
    pub tags: BTreeMap<String, String>,
}

/// Non-fatal experiment tracker port; implementations swallow/warn transport errors.
pub trait ExperimentTracker: Send + Sync {
    fn log_run_best_effort(&self, payload: &RunLogPayload) -> bool;
}

/// Default tracker when `MLFLOW_TRACKING_URI` is unset (zero network calls).
#[derive(Debug, Default)]
pub struct NoopTracker;

impl ExperimentTracker for NoopTracker {
    fn log_run_best_effort(&self, _payload: &RunLogPayload) -> bool {
        false
    }
}

/// Build an experiment tracker without failing startup if MLflow is unconfigured.
pub fn build_tracker(_cfg: &MlflowConfig) -> Box<dyn ExperimentTracker> {
    Box::new(NoopTracker)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_never_fails_training_when_unconfigured() {
        let cfg = MlflowConfig {
            tracking_uri: None,
            experiment_name: "test".into(),
        };
        assert!(!cfg.is_enabled());
        let tracker = build_tracker(&cfg);
        let ok = tracker.log_run_best_effort(&RunLogPayload {
            cycle_id: "C-TEST".into(),
            model_name: "hgb_quantile".into(),
            params: BTreeMap::new(),
            metrics: BTreeMap::from([("mape".into(), 4.2)]),
            tags: BTreeMap::new(),
        });
        assert!(!ok);
    }
}

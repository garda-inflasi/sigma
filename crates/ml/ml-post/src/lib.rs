//! Post-processing crate for `mlv2` (milestone M4):
//! anomaly detection (robust seasonal Z-score + pure-Rust IsolationForest), XAI attributions,
//! and EWS signal builder (never suppressing `KRITIS` signals by cooldown).

pub mod anomaly_detector;
pub mod explainability;
pub mod signal_builder;
pub mod tree_shap;

pub use ml_domain;

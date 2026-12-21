//! Incremental learning, `.safetensors` state persistence, drift detection, and reconciliation gate (M6).
//!
//! Enables fast **delta-only** updates without retraining the entire dataset unless drift is
//! detected, historical data is revised, or scheduled compaction/full rebuild runs.

pub mod cache_gc;
pub mod drift;
pub mod state;

pub use ml_domain;

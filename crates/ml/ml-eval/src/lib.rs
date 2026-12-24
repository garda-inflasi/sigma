//! Evaluation, walk-forward CV, calibration, and champion selection crate (M4).

pub mod calibration;
pub mod metrics;
pub mod mlflow_tracker;
pub mod published;
pub mod selector;
pub mod walk_forward;

pub use ml_domain;

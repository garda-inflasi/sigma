//! Library surface of `apps/mlv2` so integration tests can exercise config, ops, and readiness directly.

pub mod config;
pub mod control;
pub mod inference;
pub mod ops;
pub mod series;
pub mod telemetry;
pub mod worker;

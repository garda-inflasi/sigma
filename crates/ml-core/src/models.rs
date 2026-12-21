//! Pluggable ML models (`#25`). `gnn` is isolated behind `#[cfg(feature = "gnn")]`.

#[cfg(feature = "gnn")]
pub mod gnn;
pub mod holt_winters;
pub mod kmeans;
pub mod naive;
pub mod registry;

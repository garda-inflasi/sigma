//! Zero-leakage feature engineering crate for `mlv2` (milestone M2).
//!
//! Covers all 6 feature groups from `apps/ml/src/garda_ml/features/`:
//! price, weather (`t-2`), calendar/Hijriah, macro (`asof_release`), cluster, and spatial graph.

pub mod builder;
pub mod calendar_features;
pub mod cluster_features;
pub mod graph_builder;
pub mod macro_features;
pub mod panel;
pub mod price_features;
pub mod region_graph;
pub mod weather_features;

pub use ml_domain;

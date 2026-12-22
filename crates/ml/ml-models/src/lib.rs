//! Model registry, backend resolver, forecasting, classification, and clustering crate (M3).

pub mod boosting;
pub mod classification;
pub mod clustering;
pub mod forecasting;
pub mod linear;
pub mod registry;
pub mod sarimax;
pub mod spatial;
pub mod trees;

pub use ml_domain;

/// Reports whether the optional `lightgbm` C FFI backend feature was compiled in.
pub const HAS_LIGHTGBM_FEATURE: bool = cfg!(feature = "lightgbm");

/// Reports whether the optional `deep` (GNN) backend feature was compiled in.
pub const HAS_DEEP_FEATURE: bool = cfg!(feature = "deep");

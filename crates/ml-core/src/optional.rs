//! Optional AI extensions (`#28`), strictly isolated behind Cargo feature flags (`default = []`).

#[cfg(feature = "incremental")]
pub mod incremental;
#[cfg(feature = "rag")]
pub mod memory;
#[cfg(feature = "tsfm")]
pub mod tsfm;

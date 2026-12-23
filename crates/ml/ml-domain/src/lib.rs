//! Pure domain layer for `garda-ml` (`mlv2`).
//!
//! Boundary rule: this crate MUST NOT depend on any I/O, HTTP, database, object store,
//! or native C/FFI ML backend. All external interactions are expressed as traits in [`protocols`].

pub mod calendar;
pub mod constants;
pub mod context;
pub mod entities;
pub mod enums;
pub mod errors;
pub mod indicators;
pub mod model_specs;
pub mod protocols;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PIPELINE_VERSION: &str = "1";

//! Contract of `api-mobile`, generated from `openapi/mobile.json` (`make app/contract`).

#[rustfmt::skip]
pub(crate) mod error_codes;
mod names;
#[rustfmt::skip]
#[allow(clippy::all, clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_debug_implementations)]
pub mod types;

pub use error_codes::AppScreen;

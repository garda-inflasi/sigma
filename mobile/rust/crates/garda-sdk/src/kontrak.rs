//! Kontrak `api-mobile`, dihasilkan dari `openapi/mobile.json` (`make app/kontrak`).

#[rustfmt::skip]
pub(crate) mod kode_galat;
#[rustfmt::skip]
#[allow(clippy::all, clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_debug_implementations)]
pub mod tipe;

pub use kode_galat::Layar;

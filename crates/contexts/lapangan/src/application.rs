//! Use cases of field work and the ports they need.

pub mod error;
pub mod ports;
pub mod usecases;

pub use error::LapanganError;
pub use usecases::{HasilHapusFoto, LapanganDeps, LapanganUseCases, build, hapus_foto_lama};

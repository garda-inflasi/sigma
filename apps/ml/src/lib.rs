//! Library surface of `apps/mlv2` so integration tests can exercise config, ops, and readiness directly.

pub mod backtest;
pub mod cards;
pub mod config;
pub mod control;
pub mod evaluasi;
pub mod evaluasi_jadwal;
pub mod evaluasi_terbit;
pub mod fusion;
pub mod inference;
pub mod macro_ihk;
pub mod ops;
pub mod pipeline;
pub mod publish;
pub mod riwayat;
pub mod series;
pub mod telemetry;
pub mod worker;

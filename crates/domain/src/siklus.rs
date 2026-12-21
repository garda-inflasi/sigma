//! Siklus ekonomi & ML integration bounded context (#17, #18).
//! Single source of truth state machine shared across HTTP, worker, and ML callbacks.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{
    Alasan, AturanSiklus, HasilAturan, Indikator, Keputusan, KodeSiklus, PemicuAlasan, SiklusAktif, format_angka,
    putuskan,
};
pub use ports::{MlFreshnessSnapshot, MlTriggerPort};
pub use service::SiklusService;

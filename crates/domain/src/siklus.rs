//! Siklus ekonomi & ML integration bounded context (#17, #18).
//! Single source of truth state machine shared across HTTP, worker, and ML callbacks.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{
    AturanSiklus, EvaluationOutcome, KodeSiklus, SinyalSiklus, evaluate_cycle,
};
pub use ports::{MlFreshnessSnapshot, MlTriggerPort, SiklusRepository};
pub use service::SiklusService;

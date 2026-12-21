//! Early Warning System (EWS) bounded context (#10).
//! Deterministic threshold evaluator & alert lifecycle shared by HTTP and worker.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{AlertEws, AlertLevel, AlertStatus, AturanEws, EwsAlertTriggered, event_visible_to_scope};
pub use ports::{AlertStreamBus, EwsRepository, WebPushSender};
pub use service::EwsService;

//! Core of the field app SDK: rules and workflows, no I/O. The outside world enters through [`application::ports`].

pub mod application;
pub mod contract;
pub mod domain;

// Types of these crates appear in the interface of the use cases.
pub use chrono::Duration;
pub use uuid::Uuid;

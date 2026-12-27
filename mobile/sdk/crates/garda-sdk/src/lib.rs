//! Core of the field app SDK: rules and workflows, no I/O. The outside world enters through [`application::ports`].

pub mod application;
pub mod contract;
pub mod domain;

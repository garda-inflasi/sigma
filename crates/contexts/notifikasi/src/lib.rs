//! Push notifications to the phones of officers: which device belongs to which session, and what is sent when.
//!
//! What happened reaches this context through the outbox; nothing here is called while a price or task changes.

pub mod application;
pub mod domain;

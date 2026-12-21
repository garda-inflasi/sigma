//! Pure bounded contexts (8 write contexts + CQRS-lite `read_models`).
//! STRICT ISOLATION: zero `axum`, zero `sqlx`, zero `redis`, zero `object_store`.

pub mod cold_storage;
pub mod ews;
pub mod harga;
pub mod iam;
pub mod ingestion;
pub mod intervensi;
pub mod master;
pub mod read_models;
pub mod siklus;

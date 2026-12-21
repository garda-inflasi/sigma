//! Harga & Lapangan bounded context (#06, #07 — Golden Slice).
//! Zero `axum`, `sqlx`, `redis`, or `object_store` dependencies.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{
    BulkHargaAction, EntriHarga, EntriHargaVersi, LineageNode, SodViolation, StatusHarga,
};
pub use ports::{HargaRepository, HargaScopeRepository, LapanganRepository, ObjectStorePort};
pub use service::HargaService;

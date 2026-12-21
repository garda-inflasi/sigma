//! Cold storage bounded context (#13) — stock movement validation, idempotency,
//! temperature telemetry alerts, and archival retention policies.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{
    JenisTransaksiStok, TelemetriPoint, TransaksiStok, is_out_of_temp_range,
    validate_transaksi_stok,
};
pub use ports::ColdStorageRepository;
pub use service::ColdStorageService;

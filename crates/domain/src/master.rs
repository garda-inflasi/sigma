//! Master data bounded context (#04) — SoD change proposals, safe FK delete, and ETag locking.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{UsulanPerubahan, UsulanStatus, ensure_usulan_sod, validate_etag_match};
pub use ports::MasterRepository;
pub use service::MasterService;

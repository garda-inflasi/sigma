//! Shared cross-context error enum.

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum KernelError {
    #[error("input tidak valid: {0}")]
    Validation(String),

    #[error("tidak terautentikasi: {0}")]
    Unauthorized(String),

    #[error("akses ditolak: {0}")]
    Forbidden(String),

    #[error("data tidak ditemukan: {0}")]
    NotFound(String),

    #[error("konflik: {0}")]
    Conflict(String),

    #[error("terlalu banyak permintaan: {0}")]
    RateLimited(String),

    #[error("kegagalan internal: {0}")]
    Internal(String),
}

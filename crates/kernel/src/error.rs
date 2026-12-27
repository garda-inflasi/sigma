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

/// One field of a command that breaks a rule of its value object.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{field}: {violation}")]
pub struct ValidationError {
    /// Name of the field as the client sent it.
    pub field: &'static str,
    /// What is wrong, in words the client may show.
    pub violation: String,
}

impl ValidationError {
    pub fn new(field: &'static str, violation: impl Into<String>) -> Self {
        Self { field, violation: violation.into() }
    }
}

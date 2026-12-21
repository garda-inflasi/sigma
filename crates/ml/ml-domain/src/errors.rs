//! Domain error hierarchy cleanly separated from infrastructure implementations.
//!
//! Mirrors `apps/ml/src/garda_ml/domain/errors.py`.

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    #[error("riwayat tidak mencukupi: {0}")]
    InsufficientHistory(String),

    #[error("kunci siklus gagal diperoleh atau hilang: {0}")]
    CycleLock(String),

    #[error("artefak model gagal dimuat atau korup: {0}")]
    ArtifactLoad(String),

    #[error("payload tidak valid: {0}")]
    InvalidPayload(String),

    #[error("akses penyimpanan gagal: {0}")]
    Storage(String),
}

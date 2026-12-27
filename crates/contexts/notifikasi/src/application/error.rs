use kernel::{RepoError, ValidationError};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NotifikasiError {
    #[error("{}", .0.violation)]
    Validasi(#[from] ValidationError),
    /// Signed out in the meantime, or a token without a session.
    #[error("sesi tidak valid atau telah berakhir")]
    SesiBerakhir,
    #[error("perangkat tidak ditemukan")]
    PerangkatTidakAda,
    #[error(transparent)]
    Repo(#[from] RepoError),
}

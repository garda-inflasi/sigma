//! Failure of a driven port (database, cache, storage), without naming the technology.

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RepoError {
    /// Out of reach or too busy; the same call may succeed later (HTTP 503).
    #[error("penyimpanan tidak tersedia: {0}")]
    Unavailable(String),
    /// A bug or data that breaks an invariant; repeating the call does not help (HTTP 500).
    #[error("kegagalan penyimpanan: {0}")]
    Internal(String),
}

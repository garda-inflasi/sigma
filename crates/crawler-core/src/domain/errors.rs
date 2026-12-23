//! Domain error hierarchy with zero third-party transport coupling.

use thiserror::Error;

/// Canonical error variants produced by crawler domain, validation, parsing, and adapters.
#[derive(Debug, Error)]
pub enum CrawlerError {
    #[error("konfigurasi tidak valid: {0}")]
    Config(String),

    #[error("gagal mengambil HTTP: {0}")]
    HttpFetch(String),

    #[error("gagal transien HTTP (eligible retry): {0}")]
    TransientFetch(String),

    #[error("robots.txt melarang jalur {0}")]
    RobotsDisallowed(String),

    #[error("situs meminta verifikasi anti-bot dan tidak ditembus: {0}")]
    AntiBotChallenge(String),
    /// The page is reachable, but its layout cannot be read without guessing.
    #[error("tata letak belum didukung: {0}")]
    UnsupportedLayout(String),

    #[error("SSRF guard menolak URL: {0}")]
    SsrfBlocked(String),

    #[error("circuit breaker terbuka untuk host {0}")]
    CircuitOpen(String),

    /// The site wants a new login: the session is unknown to it, used up or expired.
    #[error("sesi ditolak: {0}")]
    SessionRejected(String),

    #[error("skema respons tidak valid: {0}")]
    SchemaValidation(String),

    #[error("gagal serialisasi Parquet/manifest: {0}")]
    Serialization(String),

    #[error("operasi dibatalkan")]
    Cancelled,
}

impl CrawlerError {
    pub fn is_retryable(&self) -> bool {
        matches!(self, Self::TransientFetch(_))
    }
}

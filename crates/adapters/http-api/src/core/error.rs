//! Re-exported RFC 9457 error contracts (`AppError` alias to `http_core::ApiError`).

pub use http_core::{ApiError as AppError, ProblemCode};

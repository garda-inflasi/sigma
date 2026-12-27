//! Extractors whose rejection is an [`ApiError`]. JSON bodies use [`http_core::LimitedJson`].

use axum::extract::{FromRequest, FromRequestParts, Multipart, Path, Query, Request};
use http::HeaderMap;
use http::request::Parts;
use http_core::{ApiError, ProblemCode};
use serde::de::DeserializeOwned;
use serde_json::json;
use uuid::Uuid;

fn tidak_valid(e: impl std::fmt::Display) -> ApiError {
    ApiError::new(ProblemCode::ValidationFailed, e.to_string())
}

#[derive(Debug)]
pub struct Kueri<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for Kueri<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        Query::from_request_parts(parts, state)
            .await
            .map(|Query(v)| Self(v))
            .map_err(tidak_valid)
    }
}

/// A path that cannot be an id names nothing, so it answers `404`.
#[derive(Debug)]
pub struct Jalur<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Jalur<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        Path::from_request_parts(parts, state)
            .await
            .map(|Path(v)| Self(v))
            .map_err(|_| ApiError::new(ProblemCode::NotFound, "data tidak ditemukan"))
    }
}

#[derive(Debug)]
pub struct Formulir(pub Multipart);

impl<S: Send + Sync> FromRequest<S> for Formulir {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        Multipart::from_request(req, state).await.map(Self).map_err(|_| {
            ApiError::new(
                ProblemCode::UnsupportedMediaType,
                "kiriman harus berupa multipart/form-data",
            )
        })
    }
}

pub(crate) fn tanpa_kunci() -> ApiError {
    ApiError::new(
        ProblemCode::ValidationFailed,
        "header Idempotency-Key wajib berisi UUID",
    )
    .dengan_kode("HEADER_WAJIB")
    .dengan_rincian(json!({ "header": "Idempotency-Key" }))
}

/// Version the client saw, from `If-Match: "<versi>"`.
pub(crate) fn versi_if_match(headers: &HeaderMap) -> Result<i32, ApiError> {
    let versi = headers.get("if-match").and_then(|v| v.to_str().ok());
    let versi = versi.map(|v| v.trim().trim_start_matches("W/").trim_matches('"'));
    versi
        .and_then(|v| v.parse().ok())
        .filter(|v| *v > 0)
        .ok_or_else(|| {
            ApiError::new(
                ProblemCode::ValidationFailed,
                "header If-Match wajib berisi versi entri",
            )
            .dengan_kode("HEADER_WAJIB")
            .dengan_rincian(json!({ "header": "If-Match" }))
        })
}

/// `Idempotency-Key`, which is a UUID when it is there.
pub(crate) fn kunci_idempotensi(headers: &HeaderMap) -> Result<Option<Uuid>, ApiError> {
    let Some(v) = headers.get("idempotency-key") else {
        return Ok(None);
    };
    let kunci = v.to_str().ok().and_then(|v| Uuid::parse_str(v.trim()).ok());
    kunci.map(Some).ok_or_else(tanpa_kunci)
}

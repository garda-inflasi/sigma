//! RFC 9457 `application/problem+json` error model + optional v1 compatibility envelope
//! and exact HTTP 429 `RATE_LIMITED` contract.

use std::borrow::Cow;

use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use http::{HeaderValue, StatusCode, header};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProblemCode {
    ValidationFailed,
    Unauthorized,
    PermissionsChanged,
    Forbidden,
    PasswordChangeRequired,
    MfaSetupRequired,
    ImpersonationRestricted,
    MfaCodeInvalid,
    MfaChallengeExpired,
    InvalidCredentials,
    AccountLocked,
    NotFound,
    MethodNotAllowed,
    Conflict,
    /// Well-formed input that a business rule refuses.
    BusinessRule,
    /// The application is older than the server still supports.
    UpgradeRequired,
    PayloadTooLarge,
    UnsupportedMediaType,
    RateLimited,
    Timeout,
    ServiceUnavailable,
    InternalError,
}

impl ProblemCode {
    pub fn status(self) -> StatusCode {
        match self {
            Self::ValidationFailed => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::PermissionsChanged => StatusCode::UNAUTHORIZED,
            Self::Forbidden
            | Self::PasswordChangeRequired
            | Self::MfaSetupRequired
            | Self::ImpersonationRestricted => StatusCode::FORBIDDEN,
            Self::MfaCodeInvalid | Self::MfaChallengeExpired | Self::InvalidCredentials => {
                StatusCode::UNAUTHORIZED
            }
            Self::AccountLocked => StatusCode::LOCKED,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::Conflict => StatusCode::CONFLICT,
            Self::BusinessRule => StatusCode::UNPROCESSABLE_ENTITY,
            Self::UpgradeRequired => StatusCode::UPGRADE_REQUIRED,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::Timeout => StatusCode::GATEWAY_TIMEOUT,
            Self::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::InternalError => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::ValidationFailed => "Input Tidak Valid",
            Self::Unauthorized => "Tidak Terautentikasi",
            Self::PermissionsChanged => "Izin Berubah",
            Self::Forbidden => "Akses Ditolak",
            Self::PasswordChangeRequired => "Wajib Ganti Kata Sandi",
            Self::MfaSetupRequired => "Wajib Mengaktifkan MFA",
            Self::ImpersonationRestricted => "Tidak Tersedia Selama Impersonasi",
            Self::MfaCodeInvalid => "Kode Verifikasi Tidak Valid",
            Self::MfaChallengeExpired => "Sesi Verifikasi Berakhir",
            Self::InvalidCredentials => "Email atau Password Salah",
            Self::AccountLocked => "Akun Terkunci",
            Self::NotFound => "Tidak Ditemukan",
            Self::MethodNotAllowed => "Metode Tidak Didukung",
            Self::Conflict => "Konflik Data",
            Self::BusinessRule => "Tidak Memenuhi Aturan",
            Self::UpgradeRequired => "Versi Aplikasi Kedaluwarsa",
            Self::PayloadTooLarge => "Payload Terlalu Besar",
            Self::UnsupportedMediaType => "Tipe Media Tidak Didukung",
            Self::RateLimited => "Terlalu Banyak Permintaan",
            Self::Timeout => "Batas Waktu Terlampaui",
            Self::ServiceUnavailable => "Layanan Tidak Tersedia",
            Self::InternalError => "Kesalahan Internal",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ValidationFailed => "VALIDATION_FAILED",
            Self::Unauthorized => "UNAUTHORIZED",
            Self::PermissionsChanged => "PERMISSIONS_CHANGED",
            Self::Forbidden => "FORBIDDEN",
            Self::PasswordChangeRequired => "PASSWORD_CHANGE_REQUIRED",
            Self::MfaSetupRequired => "MFA_SETUP_REQUIRED",
            Self::ImpersonationRestricted => "IMPERSONATION_RESTRICTED",
            Self::MfaCodeInvalid => "MFA_CODE_INVALID",
            Self::MfaChallengeExpired => "MFA_CHALLENGE_EXPIRED",
            Self::InvalidCredentials => "INVALID_CREDENTIALS",
            Self::AccountLocked => "ACCOUNT_LOCKED",
            Self::NotFound => "NOT_FOUND",
            Self::MethodNotAllowed => "METHOD_NOT_ALLOWED",
            Self::Conflict => "CONFLICT",
            Self::BusinessRule => "BUSINESS_RULE",
            Self::UpgradeRequired => "UPGRADE_REQUIRED",
            Self::PayloadTooLarge => "PAYLOAD_TOO_LARGE",
            Self::UnsupportedMediaType => "UNSUPPORTED_MEDIA_TYPE",
            Self::RateLimited => "RATE_LIMITED",
            Self::Timeout => "TIMEOUT",
            Self::ServiceUnavailable => "SERVICE_UNAVAILABLE",
            Self::InternalError => "INTERNAL_ERROR",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProblemBody {
    #[serde(rename = "type")]
    pub problem_type: String,
    pub title: String,
    pub status: u16,
    pub detail: String,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

/// Optional Go v1 compatibility envelope (`{ code, message, data?, data_env? }`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct V1CompatEnvelope<T: Serialize> {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_env: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub code: ProblemCode,
    pub detail: String,
    pub request_id: Option<String>,
    pub retry_after_secs: Option<u64>,
    /// Code of one feature that the client acts on; without it the code of `code` is sent.
    pub kode: Option<Cow<'static, str>>,
    /// Extra data for the client, such as the field that is wrong.
    pub rincian: Option<Box<serde_json::Value>>,
}

impl ApiError {
    pub fn new(code: ProblemCode, detail: impl Into<String>) -> Self {
        Self {
            code,
            detail: detail.into(),
            request_id: None,
            retry_after_secs: None,
            kode: None,
            rincian: None,
        }
    }

    pub fn dengan_kode(mut self, kode: impl Into<Cow<'static, str>>) -> Self {
        self.kode = Some(kode.into());
        self
    }

    pub fn dengan_rincian(mut self, rincian: serde_json::Value) -> Self {
        self.rincian = Some(Box::new(rincian));
        self
    }

    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    pub fn rate_limited(retry_after_secs: u64) -> Self {
        Self {
            code: ProblemCode::RateLimited,
            detail: format!("terlalu banyak permintaan, coba lagi dalam {retry_after_secs} detik"),
            request_id: None,
            retry_after_secs: Some(retry_after_secs),
            kode: None,
            rincian: None,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.code.status();
        let asal = self.clone();
        let body = ProblemBody {
            problem_type: format!(
                "https://gardainflasi.id/problems/{}",
                self.code.as_str().to_lowercase()
            ),
            title: self.code.title().to_string(),
            status: status.as_u16(),
            detail: self.detail,
            code: self
                .kode
                .as_deref()
                .unwrap_or_else(|| self.code.as_str())
                .to_string(),
            request_id: self.request_id,
        };
        let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
        let mut resp = Response::new(axum::body::Body::from(bytes));
        *resp.status_mut() = status;
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        if let Some(secs) = self.retry_after_secs
            && let Ok(v) = HeaderValue::from_str(&secs.to_string())
        {
            resp.headers_mut().insert(header::RETRY_AFTER, v);
        }
        // An application with another error format rewrites the answer from this, see `StackConfig::tulis_galat`.
        resp.extensions_mut().insert(asal);
        resp
    }
}

/// Error of one feature: the status and title of `kind`, a `code` the client acts on, and optional `data`.
pub fn coded_error(kind: ProblemCode, code: &str, detail: &str, data: Option<serde_json::Value>) -> Response {
    let mut body = serde_json::json!({
        "type": format!("https://gardainflasi.id/problems/{}", code.to_lowercase()),
        "title": kind.title(),
        "status": kind.status().as_u16(),
        "detail": detail,
        "code": code,
    });
    let mut asal = ApiError::new(kind, detail).dengan_kode(code.to_string());
    if let Some(data) = data {
        asal = asal.dengan_rincian(data.clone());
        body["data"] = data;
    }
    let mut resp = (kind.status(), body.to_string()).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    resp.extensions_mut().insert(asal);
    resp
}

/// Generic Indonesian message returned for `ProblemCode::InternalError` so internal/SQL details
/// never leak to HTTP callers.
pub const INTERNAL_ERROR_DETAIL: &str = "Terjadi kesalahan internal server.";

/// Log an internal error server-side and return a sanitized HTTP 500 RFC 9457 response.
pub fn internal_error(context: &str, err: impl std::fmt::Display) -> Response {
    tracing::error!(context, error = %err, "internal HTTP handler error");
    ApiError::new(ProblemCode::InternalError, INTERNAL_ERROR_DETAIL).into_response()
}

/// Map a domain/repository `KernelError` into an RFC 9457 HTTP response.
/// `KernelError::Internal` is always logged server-side and sanitized before responding.
pub fn map_kernel_error(err: kernel::KernelError) -> Response {
    match err {
        kernel::KernelError::Validation(m) => ApiError::new(ProblemCode::ValidationFailed, m).into_response(),
        kernel::KernelError::Unauthorized(m) => ApiError::new(ProblemCode::Unauthorized, m).into_response(),
        kernel::KernelError::Forbidden(m) => ApiError::new(ProblemCode::Forbidden, m).into_response(),
        kernel::KernelError::NotFound(m) => ApiError::new(ProblemCode::NotFound, m).into_response(),
        kernel::KernelError::Conflict(m) => ApiError::new(ProblemCode::Conflict, m).into_response(),
        kernel::KernelError::RateLimited(m) => ApiError::new(ProblemCode::RateLimited, m).into_response(),
        kernel::KernelError::Internal(m) => {
            tracing::error!(error = %m, "sanitized KernelError::Internal");
            ApiError::new(ProblemCode::InternalError, INTERNAL_ERROR_DETAIL).into_response()
        }
    }
}

/// Seconds until `sampai`, rounded up: the value of `Retry-After`.
pub fn sisa_detik(sampai: DateTime<Utc>) -> u64 {
    let ms = (sampai - Utc::now()).num_milliseconds().max(1) as u64;
    ms.div_ceil(1000)
}

/// Build v1-compatible 429 `RATE_LIMITED` response with `Retry-After` and `data.sisa_detik`.
pub fn rate_limited_response(retry_after_secs: u64) -> Response {
    let payload = serde_json::json!({
        "code": "RATE_LIMITED",
        "message": format!("terlalu banyak permintaan, coba lagi dalam {retry_after_secs} detik"),
        "data": { "sisa_detik": retry_after_secs }
    });
    let mut resp = Response::new(axum::body::Body::from(payload.to_string()));
    *resp.status_mut() = StatusCode::TOO_MANY_REQUESTS;
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Ok(v) = HeaderValue::from_str(&retry_after_secs.to_string()) {
        resp.headers_mut().insert(header::RETRY_AFTER, v);
    }
    resp.extensions_mut()
        .insert(ApiError::rate_limited(retry_after_secs));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn map_kernel_error_sanitizes_internal_details() {
        let resp = map_kernel_error(kernel::KernelError::Internal(
            "sqlx error: relation secret_table does not exist".into(),
        ));
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = to_bytes(resp.into_body(), 4096).await.unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(!text.contains("secret_table"));
        assert!(!text.contains("sqlx"));
        assert!(text.contains(INTERNAL_ERROR_DETAIL));

        let resp_val = map_kernel_error(kernel::KernelError::Validation("nama wajib diisi".into()));
        assert_eq!(resp_val.status(), StatusCode::BAD_REQUEST);
        let body = to_bytes(resp_val.into_body(), 4096).await.unwrap();
        assert!(
            String::from_utf8(body.to_vec())
                .unwrap()
                .contains("nama wajib diisi")
        );
    }
}

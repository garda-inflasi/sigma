//! The one error format of the mobile API: `{ "error": { code, message, details, request_id } }`.
//!
//! Layers and handlers answer with [`ApiError`]; [`tulis`] turns that into this format at the edge of the stack.
//! Errors that axum itself writes as plain text are recognised by their status.

use axum::body::Body;
use axum::response::Response;
use http::{HeaderValue, StatusCode, header};
use http_core::{ApiError, ProblemCode, SISA_HEADER};
use kernel::RepoError;
use serde::Serialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct Galat {
    pub error: IsiGalat,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct IsiGalat {
    /// Kode tetap yang dibaca aplikasi, mis. `HARGA_KONFLIK`.
    #[schema(example = "VALIDASI_GAGAL")]
    pub code: String,
    /// Penjelasan yang boleh ditampilkan ke pengguna.
    pub message: String,
    /// Data tambahan per kode; objek kosong bila tidak ada.
    #[schema(value_type = Object)]
    pub details: Value,
    pub request_id: String,
}

impl IsiGalat {
    pub(crate) fn baru(e: &ApiError, request_id: &str) -> Self {
        Self {
            code: e.kode.as_deref().unwrap_or_else(|| kode(e.code)).to_string(),
            message: pesan(e).to_string(),
            details: e.rincian.as_deref().cloned().unwrap_or_else(|| json!({})),
            request_id: request_id.to_string(),
        }
    }
}

/// Code sent when the feature did not give one of its own. No wildcard: a new kind must choose its code here.
pub fn kode(jenis: ProblemCode) -> &'static str {
    match jenis {
        ProblemCode::ValidationFailed => "VALIDASI_GAGAL",
        ProblemCode::Unauthorized => "TOKEN_TIDAK_VALID",
        ProblemCode::PermissionsChanged => "IZIN_BERUBAH",
        ProblemCode::Forbidden | ProblemCode::ImpersonationRestricted => "TIDAK_BERIZIN",
        ProblemCode::PasswordChangeRequired => "WAJIB_GANTI_PASSWORD",
        ProblemCode::MfaSetupRequired => "WAJIB_SETUP_MFA",
        ProblemCode::MfaCodeInvalid => "MFA_KODE_SALAH",
        ProblemCode::MfaChallengeExpired => "MFA_KEDALUWARSA",
        ProblemCode::InvalidCredentials => "KREDENSIAL_SALAH",
        ProblemCode::AccountLocked => "AKUN_TERKUNCI",
        ProblemCode::NotFound => "TIDAK_DITEMUKAN",
        ProblemCode::MethodNotAllowed => "METODE_TIDAK_DIDUKUNG",
        ProblemCode::Conflict => "KONFLIK",
        ProblemCode::BusinessRule => "ATURAN_TIDAK_TERPENUHI",
        ProblemCode::UpgradeRequired => "VERSI_KEDALUWARSA",
        ProblemCode::PayloadTooLarge => "BODY_TERLALU_BESAR",
        ProblemCode::UnsupportedMediaType => "FORMAT_TIDAK_DIDUKUNG",
        ProblemCode::RateLimited => "TERLALU_BANYAK_PERMINTAAN",
        ProblemCode::Timeout => "WAKTU_HABIS",
        ProblemCode::ServiceUnavailable => "LAYANAN_TIDAK_TERSEDIA",
        ProblemCode::InternalError => "KESALAHAN_SERVER",
    }
}

pub fn dari_repo(e: &RepoError) -> ApiError {
    let jenis = match e {
        RepoError::Unavailable(_) => ProblemCode::ServiceUnavailable,
        RepoError::Internal(_) => ProblemCode::InternalError,
    };
    ApiError::new(jenis, e.to_string())
}

/// Server faults get a fixed text, so nothing internal can leak through a message.
fn pesan(e: &ApiError) -> &str {
    match e.code {
        ProblemCode::InternalError => "Terjadi kesalahan di server.",
        ProblemCode::ServiceUnavailable => "Layanan sedang tidak tersedia. Coba lagi nanti.",
        ProblemCode::Timeout => "Server terlalu lama menjawab. Coba lagi.",
        _ => &e.detail,
    }
}

fn dari_status(status: StatusCode) -> ApiError {
    let (jenis, pesan) = match status {
        StatusCode::UNAUTHORIZED => (ProblemCode::Unauthorized, "Sesi tidak valid."),
        StatusCode::FORBIDDEN => (ProblemCode::Forbidden, "Akses ditolak."),
        StatusCode::NOT_FOUND => (ProblemCode::NotFound, "Data tidak ditemukan."),
        StatusCode::METHOD_NOT_ALLOWED => (ProblemCode::MethodNotAllowed, "Metode tidak didukung."),
        StatusCode::CONFLICT => (ProblemCode::Conflict, "Data bentrok."),
        StatusCode::PAYLOAD_TOO_LARGE => (ProblemCode::PayloadTooLarge, "Ukuran kiriman terlalu besar."),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => (
            ProblemCode::UnsupportedMediaType,
            "Format kiriman tidak didukung.",
        ),
        StatusCode::SERVICE_UNAVAILABLE => (ProblemCode::ServiceUnavailable, ""),
        StatusCode::GATEWAY_TIMEOUT => (ProblemCode::Timeout, ""),
        s if s.is_client_error() => (ProblemCode::ValidationFailed, "Permintaan tidak valid."),
        _ => (ProblemCode::InternalError, ""),
    };
    ApiError::new(jenis, pesan)
}

fn is_json(resp: &Response) -> bool {
    resp.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("json"))
}

pub fn tulis(mut resp: Response, request_id: &str) -> Response {
    let status = resp.status();
    if !status.is_client_error() && !status.is_server_error() {
        return resp;
    }
    let e = match resp.extensions_mut().remove::<ApiError>() {
        Some(e) => e,
        // A web handler that is still borrowed wrote its own body; its route is not in the contract yet.
        None if is_json(&resp) => return resp,
        None => dari_status(status),
    };
    let isi = Galat {
        error: IsiGalat::baru(&e, request_id),
    };
    let (mut bagian, _) = resp.into_parts();
    bagian.status = e.code.status();
    bagian.headers.remove(header::CONTENT_LENGTH);
    bagian
        .headers
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Some(metode) = isi.error.details["metode"]
        .as_str()
        .and_then(|m| HeaderValue::from_str(m).ok())
        && e.code == ProblemCode::MethodNotAllowed
    {
        bagian.headers.insert(header::ALLOW, metode);
    }
    if e.code == ProblemCode::RateLimited {
        bagian.headers.insert(SISA_HEADER, HeaderValue::from_static("0"));
    }
    // Plain strings and a JSON value always serialize.
    let badan = serde_json::to_vec(&isi).unwrap_or_default();
    Response::from_parts(bagian, Body::from(badan))
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::response::IntoResponse;
    use http_core::{coded_error, rate_limited_response};

    use super::*;

    async fn baca(resp: Response) -> (StatusCode, http::HeaderMap, Value) {
        let resp = tulis(resp, "req-1");
        let (status, headers) = (resp.status(), resp.headers().clone());
        let isi = to_bytes(resp.into_body(), 1 << 16).await.unwrap();
        (status, headers, serde_json::from_slice(&isi).unwrap())
    }

    #[tokio::test]
    async fn every_error_has_the_same_shape() {
        let coded = coded_error(ProblemCode::Conflict, "SESUATU", "pesan", Some(json!({ "a": 1 })));
        for (resp, status, kode) in [
            (
                ApiError::new(ProblemCode::NotFound, "x").into_response(),
                404,
                "TIDAK_DITEMUKAN",
            ),
            (rate_limited_response(7), 429, "TERLALU_BANYAK_PERMINTAAN"),
            (coded, 409, "SESUATU"),
            (
                (StatusCode::UNPROCESSABLE_ENTITY, "teks axum").into_response(),
                400,
                "VALIDASI_GAGAL",
            ),
            (
                StatusCode::METHOD_NOT_ALLOWED.into_response(),
                405,
                "METODE_TIDAK_DIDUKUNG",
            ),
        ] {
            let (s, h, b) = baca(resp).await;
            assert_eq!((s.as_u16(), b["error"]["code"].as_str()), (status, Some(kode)));
            assert_eq!(h[header::CONTENT_TYPE], "application/json");
            assert!(
                b["error"]["details"].is_object() && b["error"]["request_id"] == "req-1",
                "{b}"
            );
            assert!(
                b["error"]["message"].as_str().is_some_and(|m| !m.is_empty()),
                "{b}"
            );
        }
        assert_eq!(baca(rate_limited_response(7)).await.1[header::RETRY_AFTER], "7");
    }

    #[tokio::test]
    async fn server_faults_hide_their_cause() {
        for jenis in [
            ProblemCode::InternalError,
            ProblemCode::ServiceUnavailable,
            ProblemCode::Timeout,
        ] {
            let (_, _, b) =
                baca(ApiError::new(jenis, "sqlx: relation pengguna /srv/x").into_response()).await;
            assert!(
                !b.to_string().contains("sqlx") && !b.to_string().contains("/srv"),
                "{b}"
            );
        }
    }

    #[test]
    fn success_is_left_alone() {
        assert_eq!(
            tulis(StatusCode::NOT_MODIFIED.into_response(), "r").status(),
            StatusCode::NOT_MODIFIED
        );
    }
}

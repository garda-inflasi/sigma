//! Success envelopes: `{ data, meta }` and, for lists, `{ data: […], next_cursor, meta }`.

use axum::Json;
use axum::extract::FromRequestParts;
use axum::response::{IntoResponse, Response};
use http::request::Parts;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use http_core::{ApiError, ProblemCode};
use identity::application::ports::inbound::SesiPemanggil;
use kernel::Principal;
use security::sha256_hex;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct Meta {
    pub request_id: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Data<T: ToSchema> {
    pub data: T,
    pub meta: Meta,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Halaman<T: ToSchema> {
    pub data: Vec<T>,
    /// Kirim kembali sebagai `cursor` untuk halaman berikutnya; `null` di halaman terakhir.
    pub next_cursor: Option<String>,
    pub meta: Meta,
}

pub fn jawab<T: Serialize + ToSchema>(id: &str, data: T) -> Response {
    Json(Data {
        data,
        meta: Meta {
            request_id: id.into(),
        },
    })
    .into_response()
}

/// Fingerprint of an answer, without what differs on every call.
pub fn versi_isi<T: Serialize>(isi: &T) -> Result<String, ApiError> {
    let teks =
        serde_json::to_vec(isi).map_err(|e| ApiError::new(ProblemCode::InternalError, e.to_string()))?;
    let mut hash = sha256_hex(&teks);
    hash.truncate(16);
    Ok(hash)
}

/// Versions the client already has, from `If-None-Match`. A proxy that compresses may have made a tag weak.
pub(crate) fn tag_klien(headers: &HeaderMap) -> Vec<String> {
    let polos = |tag: &str| tag.trim().trim_start_matches("W/").trim_matches('"').to_owned();
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(',').map(polos))
        .collect()
}

fn is_cocok(headers: &HeaderMap, versi: &str) -> bool {
    tag_klien(headers).iter().any(|t| t == versi || t == "*")
}

/// `304` without a body when the client already has `versi`, otherwise `data`; both with the `ETag`.
pub fn jawab_bersyarat<T: Serialize + ToSchema>(
    headers: &HeaderMap,
    id: &str,
    versi: &str,
    data: T,
) -> Response {
    let mut resp = if is_cocok(headers, versi) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        jawab(id, data)
    };
    if let Ok(v) = HeaderValue::from_str(&format!("\"{versi}\"")) {
        resp.headers_mut().insert(header::ETAG, v);
    }
    resp
}

/// Id of this request, as in the `X-Request-Id` answer header and the log.
#[derive(Debug, Clone)]
pub struct IdPermintaan(pub String);

impl<S: Send + Sync> FromRequestParts<S> for IdPermintaan {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(
            parts.extensions.get::<String>().cloned().unwrap_or_default(),
        ))
    }
}

/// The signed-in caller. The id always comes from the token, never from the body.
#[derive(Debug, Clone)]
pub struct Pemanggil {
    pub id: Uuid,
    pub principal: Principal,
}

impl Pemanggil {
    pub(crate) fn sesi(&self) -> SesiPemanggil {
        let uuid = |v: &str| Uuid::parse_str(v).ok();
        SesiPemanggil {
            pengguna_id: self.id,
            sesi_id: self.principal.session_id.as_deref().and_then(uuid),
            impersonasi_id: self.principal.impersonation.as_ref().and_then(|i| uuid(&i.id)),
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Pemanggil {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Principal>()
            .and_then(|p| {
                Some(Self {
                    id: Uuid::parse_str(&p.user_id).ok()?,
                    principal: p.clone(),
                })
            })
            .ok_or_else(|| ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi"))
    }
}

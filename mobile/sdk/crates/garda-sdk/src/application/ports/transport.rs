use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use zeroize::Zeroizing;

use crate::domain::error::ErrorKind;
use crate::domain::secret::Secret;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Patch,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeoutPolicy {
    Standard,
    PhotoUpload,
}

/// Sent as `multipart/form-data` in the field `foto`.
#[derive(Clone)]
pub struct PhotoUpload {
    pub bytes: Arc<Vec<u8>>,
}

impl std::fmt::Debug for PhotoUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PhotoUpload({} bytes)", self.bytes.len())
    }
}

/// `Debug` shows only the method and path.
#[derive(Clone)]
pub struct ApiRequest {
    pub method: HttpMethod,
    /// Path without query, starting with `/v1/`.
    pub path: String,
    pub query: Vec<(&'static str, String)>,
    pub access_token: Option<Secret>,
    pub idempotency_key: Option<String>,
    pub etag: Option<String>,
    pub entry_version: Option<i32>,
    /// Wiped from memory on drop: it may hold a password.
    pub json: Option<Zeroizing<Vec<u8>>>,
    pub photo: Option<PhotoUpload>,
    /// Repeating it changes nothing on the server, although it is not a `GET`.
    pub is_repeatable: bool,
    /// The answer is a picture and not JSON. Errors are JSON all the same.
    pub expects_photo: bool,
    pub timeout_policy: TimeoutPolicy,
    pub max_response_bytes: usize,
}

impl std::fmt::Debug for ApiRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {}", self.method, self.path)
    }
}

/// HTTP response of any status; [`ApiClient`](crate::application::api_client::ApiClient) opens its envelope.
pub struct ApiResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub server_time: Option<DateTime<Utc>>,
    pub retry_after_seconds: Option<u32>,
}

impl std::fmt::Debug for ApiResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({} bytes)", self.status, self.body.len())
    }
}

#[async_trait]
pub trait Transport: Send + Sync {
    /// `Err` only when there is no complete response: network, timeout, certificate, or a body above the limit.
    async fn send(&self, request: &ApiRequest) -> Result<ApiResponse, ErrorKind>;
}

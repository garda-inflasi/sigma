//! HTTPS to `api-mobile`. Required headers are set here, so no request can miss them.

use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use garda_sdk::application::ports::{ApiRequest, ApiResponse, HttpMethod, TimeoutPolicy, Transport};
use garda_sdk::domain::error::{ErrorKind, SdkError};
use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::multipart::{Form, Part};
use reqwest::{Client, Method, Response, Url, redirect};
use uuid::Uuid;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const STANDARD_TIMEOUT: Duration = Duration::from_secs(30);
const PHOTO_UPLOAD_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct HttpConfig {
    /// E.g. `https://api-mobile.gardainflasi.id`.
    pub base_url: String,
    pub app_version: String,
    pub platform: &'static str,
    /// Random UUID per install.
    pub device_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct HttpTransport {
    client: Client,
    base_url: Url,
}

fn address_rejected() -> SdkError {
    SdkError::local(ErrorKind::AddressRejected)
}

/// Release builds accept only `https`. Debug builds also accept a server on the developer's machine.
fn parse_base_url(base_url: &str) -> Result<Url, SdkError> {
    let url = Url::parse(base_url).map_err(|_| address_rejected())?;
    let is_local =
        cfg!(debug_assertions) && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "10.0.2.2"));
    match url.scheme() {
        "https" => Ok(url),
        "http" if is_local => Ok(url),
        _ => Err(address_rejected()),
    }
}

#[expect(
    deprecated,
    reason = "not post-quantum; its replacement, aws-lc-rs, is not yet tested on Android and iOS"
)]
fn crypto_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Only the bundled Mozilla roots: a CA installed on the phone by the user or a company is never trusted.
fn bundled_roots() -> Result<Vec<reqwest::Certificate>, SdkError> {
    let roots = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter();
    roots
        .map(|der| reqwest::Certificate::from_der(der).map_err(|_| address_rejected()))
        .collect()
}

fn headers(config: &HttpConfig) -> Result<HeaderMap, SdkError> {
    let value = |text: &str| HeaderValue::from_str(text).map_err(|_| address_rejected());
    Ok(HeaderMap::from_iter([
        (
            header::HeaderName::from_static("x-app-version"),
            value(&config.app_version)?,
        ),
        (
            header::HeaderName::from_static("x-platform"),
            HeaderValue::from_static(config.platform),
        ),
        (
            header::HeaderName::from_static("x-device-id"),
            value(&config.device_id.to_string())?,
        ),
        (header::ACCEPT_LANGUAGE, HeaderValue::from_static("id")),
        (header::ACCEPT, HeaderValue::from_static("application/json")),
    ]))
}

impl HttpTransport {
    pub fn new(config: &HttpConfig) -> Result<Self, SdkError> {
        Self::with_roots(config, bundled_roots()?)
    }

    fn with_roots(config: &HttpConfig, roots: Vec<reqwest::Certificate>) -> Result<Self, SdkError> {
        let base_url = parse_base_url(&config.base_url)?;
        // Fails only when a provider is already installed, which is what we want.
        let _ = crypto_provider().install_default();
        let client = Client::builder()
            .tls_certs_only(roots)
            .https_only(base_url.scheme() == "https")
            // The token must not follow a redirect to another address.
            .redirect(redirect::Policy::none())
            .default_headers(headers(config)?)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|_| address_rejected())?;
        Ok(Self { client, base_url })
    }

    fn build_request(&self, request: &ApiRequest) -> Result<reqwest::RequestBuilder, ErrorKind> {
        let method = match request.method {
            HttpMethod::Get => Method::GET,
            HttpMethod::Post => Method::POST,
            HttpMethod::Patch => Method::PATCH,
            HttpMethod::Delete => Method::DELETE,
        };
        if !request.path.starts_with("/v1/")
            || request.path.contains(['?', '#', '\\'])
            || request.path.contains("..")
        {
            return Err(ErrorKind::AddressRejected);
        }
        let mut url = self.base_url.clone();
        url.set_path(&request.path);
        let timeout = match request.timeout_policy {
            TimeoutPolicy::Standard => STANDARD_TIMEOUT,
            TimeoutPolicy::PhotoUpload => PHOTO_UPLOAD_TIMEOUT,
        };
        let mut builder = self.client.request(method, url).timeout(timeout);
        if !request.query.is_empty() {
            builder = builder.query(&request.query);
        }
        if let Some(token) = &request.access_token {
            // reqwest marks it sensitive, so the libraries below do not print it.
            builder = builder.bearer_auth(token.expose());
        }
        if let Some(key) = &request.idempotency_key {
            builder = builder.header("idempotency-key", key);
        }
        if let Some(etag) = &request.etag {
            builder = builder.header(header::IF_NONE_MATCH, etag);
        }
        if let Some(version) = request.entry_version {
            builder = builder.header(header::IF_MATCH, format!("\"{version}\""));
        }
        if let Some(json) = &request.json {
            builder = builder
                .header(header::CONTENT_TYPE, "application/json")
                .body(json.to_vec());
        }
        if let Some(photo) = &request.photo {
            // The server judges the content, not this name or type.
            let part = Part::bytes(photo.bytes.to_vec())
                .file_name("foto.jpg")
                .mime_str("image/jpeg")
                .map_err(|_| ErrorKind::AddressRejected)?;
            builder = builder.multipart(Form::new().part("foto", part));
        }
        Ok(builder)
    }
}

fn is_certificate_error(error: &(dyn Error + 'static)) -> bool {
    if let Some(tls_error) = error.downcast_ref::<rustls::Error>() {
        return matches!(
            tls_error,
            rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented
        );
    }
    // io::Error hides its inner error from `source()`.
    let inner = error
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::get_ref);
    inner.is_some_and(|inner| is_certificate_error(inner)) || error.source().is_some_and(is_certificate_error)
}

fn error_kind(error: &reqwest::Error) -> ErrorKind {
    if is_certificate_error(error) {
        ErrorKind::Certificate
    } else if error.is_timeout() {
        ErrorKind::Timeout
    } else if error.is_builder() {
        ErrorKind::AddressRejected
    } else {
        ErrorKind::Network
    }
}

/// Read in chunks, so a huge response stops at the limit and not in the phone's memory.
async fn read_body(mut response: Response, limit: usize) -> Result<Vec<u8>, ErrorKind> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| error_kind(&e))? {
        if body.len() + chunk.len() > limit {
            return Err(ErrorKind::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[async_trait]
impl Transport for HttpTransport {
    async fn send(&self, request: &ApiRequest) -> Result<ApiResponse, ErrorKind> {
        let response = self
            .build_request(request)?
            .send()
            .await
            .map_err(|e| error_kind(&e))?;
        let header_text = |name: header::HeaderName| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let date = header_text(header::DATE).and_then(|d| DateTime::parse_from_rfc2822(&d).ok());
        Ok(ApiResponse {
            status: response.status().as_u16(),
            etag: header_text(header::ETAG),
            server_time: date.map(|date| date.with_timezone(&Utc)),
            retry_after_seconds: header_text(header::RETRY_AFTER).and_then(|d| d.trim().parse().ok()),
            body: read_body(response, request.max_response_bytes).await?,
        })
    }
}

#[cfg(test)]
mod tests;

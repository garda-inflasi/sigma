//! The single path of every request: retries, opens the envelope and turns errors into actions.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::application::ports::{
    ApiRequest, ApiResponse, Clock, EventPublisher, HttpMethod, RandomSource, SdkEvent, TimeoutPolicy,
    Transport,
};
use crate::contract::AppScreen;
use crate::domain::error::{ErrorKind, RecoveryAction, SdkError};

const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_ATTEMPTS: u32 = 3;
const INITIAL_DELAY_MS: u64 = 500;
/// Longer delays are not waited out here; the caller decides from `retry_after_seconds`.
const MAX_DELAY: Duration = Duration::from_secs(10);

impl ApiRequest {
    pub fn new(method: HttpMethod, path: impl Into<String>) -> Self {
        Self {
            method,
            path: path.into(),
            query: Vec::new(),
            access_token: None,
            idempotency_key: None,
            etag: None,
            entry_version: None,
            json: None,
            photo: None,
            is_repeatable: false,
            expects_photo: false,
            timeout_policy: TimeoutPolicy::Standard,
            max_response_bytes: MAX_RESPONSE_BYTES,
        }
    }

    pub fn with_json(self, body: &impl Serialize) -> Result<Self, SdkError> {
        // Large enough for every body with a secret, so growing leaves no copy behind.
        let mut json = Zeroizing::new(Vec::with_capacity(4096));
        serde_json::to_writer(&mut *json, body).map_err(|_| SdkError::local(ErrorKind::Storage))?;
        Ok(Self {
            json: Some(json),
            ..self
        })
    }

    /// Sending it again duplicates nothing on the server.
    fn is_safe_to_repeat(&self) -> bool {
        self.method == HttpMethod::Get || self.idempotency_key.is_some() || self.is_repeatable
    }
}

/// `data` of a successful response, not decoded yet.
pub struct ApiPayload {
    pub status: u16,
    pub data: Value,
    /// Only for [`ApiRequest::expects_photo`].
    pub photo: Vec<u8>,
    pub next_cursor: Option<String>,
    pub request_id: Option<String>,
    pub etag: Option<String>,
    pub server_time: Option<chrono::DateTime<chrono::Utc>>,
}

impl std::fmt::Debug for ApiPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ApiPayload({}, {:?})", self.status, self.request_id)
    }
}

impl ApiPayload {
    pub fn decode<T: DeserializeOwned>(&self) -> Result<T, SdkError> {
        T::deserialize(&self.data).map_err(|_| {
            let malformed = SdkError::local(ErrorKind::MalformedResponse { status: self.status });
            SdkError {
                request_id: self.request_id.clone(),
                ..malformed
            }
        })
    }
}

pub struct ApiClient {
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    random: Arc<dyn RandomSource>,
    events: Arc<dyn EventPublisher>,
    is_online: AtomicBool,
}

impl std::fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiClient")
    }
}

impl ApiClient {
    pub fn new(
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Clock>,
        random: Arc<dyn RandomSource>,
        events: Arc<dyn EventPublisher>,
    ) -> Self {
        Self {
            transport,
            clock,
            random,
            events,
            is_online: AtomicBool::new(true),
        }
    }

    /// Whether the last request reached `api-mobile`.
    pub fn is_online(&self) -> bool {
        self.is_online.load(Ordering::Relaxed)
    }

    fn note_connection(&self, is_online: bool) {
        if self.is_online.swap(is_online, Ordering::Relaxed) != is_online {
            self.events.publish(SdkEvent::ConnectionChanged { is_online });
        }
    }

    pub async fn request(&self, request: &ApiRequest) -> Result<ApiPayload, SdkError> {
        let mut attempt = 1;
        loop {
            let started_at = self.clock.now();
            let result = match self.transport.send(request).await {
                Ok(response) if request.expects_photo => open_photo(response),
                Ok(response) => open_envelope(response),
                Err(kind) => Err(SdkError::local(kind)),
            };
            let elapsed_ms = (self.clock.now() - started_at).num_milliseconds();
            let is_answer = matches!(
                &result,
                Ok(_)
                    | Err(SdkError {
                        kind: ErrorKind::Server { .. },
                        ..
                    })
            );
            self.note_connection(is_answer);
            let error = match result {
                Ok(payload) => {
                    tracing::debug!(request = ?request, status = payload.status, elapsed_ms, request_id = ?payload.request_id, "request finished");
                    return Ok(payload);
                }
                Err(error) => error,
            };
            tracing::warn!(request = ?request, attempt, elapsed_ms, error = ?error, "request failed");
            if error.action == RecoveryAction::OpenScreen(AppScreen::UpdateApp) {
                self.events.publish(SdkEvent::UpdateRequired);
            }
            let delay = self.delay(attempt, error.retry_after_seconds);
            if error.action != RecoveryAction::Retry
                || !request.is_safe_to_repeat()
                || attempt == MAX_ATTEMPTS
                || delay > MAX_DELAY
            {
                return Err(error);
            }
            self.clock.sleep(delay).await;
            attempt += 1;
        }
    }

    /// 0.5 s, then 1 s, plus a random part of up to the same length, so many phones do not retry together. `Retry-After` is
    /// the lower bound.
    fn delay(&self, attempt: u32, retry_after_seconds: Option<u32>) -> Duration {
        let base_ms = match retry_after_seconds {
            Some(seconds) => u64::from(seconds) * 1000,
            None => INITIAL_DELAY_MS << (attempt - 1),
        };
        let spread_ms = if retry_after_seconds.is_some() {
            INITIAL_DELAY_MS
        } else {
            base_ms
        };
        Duration::from_millis(base_ms + self.random.random_below(spread_ms))
    }
}

#[derive(Deserialize)]
struct Meta {
    request_id: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    data: Value,
    next_cursor: Option<String>,
    meta: Option<Meta>,
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Deserialize)]
struct ErrorBody {
    code: String,
    #[serde(default)]
    details: Value,
    request_id: Option<String>,
}

/// JPEG, PNG or WebP by its first bytes. A login page of a Wi-Fi network is not a photo.
fn is_photo(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

fn open_photo(response: ApiResponse) -> Result<ApiPayload, SdkError> {
    if !(200..300).contains(&response.status) {
        return open_envelope(response);
    }
    if !is_photo(&response.body) {
        return Err(SdkError::local(ErrorKind::MalformedResponse {
            status: response.status,
        }));
    }
    Ok(ApiPayload {
        status: response.status,
        data: Value::Null,
        photo: response.body,
        next_cursor: None,
        request_id: None,
        etag: response.etag,
        server_time: response.server_time,
    })
}

/// The only place where `{data, meta}` and `{error}` are opened.
fn open_envelope(response: ApiResponse) -> Result<ApiPayload, SdkError> {
    let status = response.status;
    let mut payload = ApiPayload {
        status,
        data: Value::Null,
        photo: Vec::new(),
        next_cursor: None,
        request_id: None,
        etag: response.etag,
        server_time: response.server_time,
    };
    // 204 and 304 have no body.
    if status == 304 || (status == 204 && response.body.is_empty()) {
        return Ok(payload);
    }
    let malformed = || SdkError {
        retry_after_seconds: response.retry_after_seconds,
        ..SdkError::local(ErrorKind::MalformedResponse { status })
    };
    if (200..300).contains(&status) {
        let envelope: Envelope = serde_json::from_slice(&response.body).map_err(|_| malformed())?;
        payload.data = envelope.data;
        payload.next_cursor = envelope.next_cursor;
        payload.request_id = envelope.meta.and_then(|m| m.request_id);
        return Ok(payload);
    }
    let error = serde_json::from_slice::<ErrorEnvelope>(&response.body)
        .map_err(|_| malformed())?
        .error;
    Err(SdkError {
        details: Box::new(error.details),
        request_id: error.request_id,
        retry_after_seconds: response.retry_after_seconds,
        ..SdkError::server(status, &error.code)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{TestEnvironment, error, response};

    fn submit_price() -> ApiRequest {
        ApiRequest {
            idempotency_key: Some("k".into()),
            ..ApiRequest::new(HttpMethod::Post, "/v1/lapangan/harga")
        }
    }

    #[tokio::test]
    async fn the_envelope_is_opened_and_unknown_fields_are_ignored() {
        let body =
            json!({"data": {"a": 1}, "next_cursor": "n", "meta": {"request_id": "r", "baru": 1}, "lain": []});
        let env = TestEnvironment::new([Ok(response(200, &body))]);
        let payload = env
            .client
            .request(&ApiRequest::new(HttpMethod::Get, "/v1/x"))
            .await
            .unwrap();
        assert_eq!(
            (
                payload.data,
                payload.next_cursor.as_deref(),
                payload.request_id.as_deref()
            ),
            (json!({"a": 1}), Some("n"), Some("r"))
        );
    }

    #[tokio::test]
    async fn an_error_keeps_its_request_id_and_details() {
        let env = TestEnvironment::new([Ok(error(409, "HARGA_KONFLIK"))]);
        let failure = env.client.request(&submit_price()).await.unwrap_err();
        assert_eq!(
            failure.action,
            RecoveryAction::OpenScreen(crate::contract::AppScreen::ResolveConflict)
        );
        assert_eq!(
            (failure.request_id.as_deref(), &failure.details["field"]),
            (Some("r-1"), &json!("x"))
        );
        assert_eq!(env.transport.count(), 1);
    }

    #[tokio::test]
    async fn broken_truncated_and_foreign_answers_are_typed_errors() {
        for (status, body) in [
            (200, &b""[..]),
            (200, b"{\"data\": {\"a\": "),
            (200, b"{\"meta\": {}}"),
            (200, b"<html>login wifi</html>"),
            (200, b"\xff\xfe\x00"),
            (404, b"[]"),
            (404, b"{\"error\": \"teks\"}"),
        ] {
            let env = TestEnvironment::new([Ok(ApiResponse {
                body: body.to_vec(),
                ..response(status, &json!(null))
            })]);
            let failure = env
                .client
                .request(&ApiRequest::new(HttpMethod::Get, "/v1/x"))
                .await
                .unwrap_err();
            assert_eq!(failure.kind, ErrorKind::MalformedResponse { status });
        }
        // Every prefix of a valid response, and very deep nesting.
        let intact = json!({"data": {"a": [1, "é"]}, "meta": {"request_id": "r"}})
            .to_string()
            .into_bytes();
        let nested = [b"{\"data\":".to_vec(), vec![b'['; 200_000]].concat();
        for body in (0..intact.len())
            .map(|length| intact[..length].to_vec())
            .chain([nested])
        {
            assert!(
                open_envelope(ApiResponse {
                    body,
                    ..response(200, &json!(null))
                })
                .is_err()
            );
        }
    }

    #[tokio::test]
    async fn only_get_and_idempotent_requests_are_repeated() {
        for (request, count) in [
            (ApiRequest::new(HttpMethod::Get, "/v1/x"), 3),
            (submit_price(), 3),
            (ApiRequest::new(HttpMethod::Post, "/v1/auth/login"), 1),
            (ApiRequest::new(HttpMethod::Patch, "/v1/auth/me"), 1),
        ] {
            let env = TestEnvironment::new([
                Err(ErrorKind::Network),
                Ok(error(503, "LAYANAN_TIDAK_TERSEDIA")),
                Err(ErrorKind::Timeout),
            ]);
            assert!(env.client.request(&request).await.is_err());
            assert_eq!(env.transport.count(), count, "{request:?}");
        }
    }

    #[tokio::test]
    async fn pauses_grow_with_jitter_and_respect_retry_after() {
        let env = TestEnvironment::new([
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Ok(response(200, &json!({"data": 1}))),
        ]);
        env.client.request(&submit_price()).await.unwrap();
        // The fake always returns the largest random number.
        assert_eq!(env.clock.sleeps_ms(), [999, 1999]);

        let busy = |seconds| {
            Ok(ApiResponse {
                retry_after_seconds: Some(seconds),
                ..error(429, "TERLALU_BANYAK_PERMINTAAN")
            })
        };
        let env = TestEnvironment::new([busy(3), Ok(response(200, &json!({"data": 1})))]);
        env.client.request(&submit_price()).await.unwrap();
        assert!(env.clock.sleeps_ms()[0] >= 3000);

        let env = TestEnvironment::new([busy(60)]);
        let failure = env.client.request(&submit_price()).await.unwrap_err();
        assert_eq!(
            (failure.retry_after_seconds, env.clock.sleeps_ms().len()),
            (Some(60), 0)
        );
    }

    #[tokio::test]
    async fn any_request_can_reveal_that_the_app_is_too_old() {
        for reply in [error(426, "VERSI_KEDALUWARSA"), error(426, "MADE_UP_CODE")] {
            let env = TestEnvironment::new([Ok(reply)]);
            env.client.request(&submit_price()).await.unwrap_err();
            assert_eq!(env.events.all(), [SdkEvent::UpdateRequired]);
        }
    }

    #[tokio::test]
    async fn a_bad_certificate_is_never_retried() {
        let env = TestEnvironment::new([Err(ErrorKind::Certificate)]);
        assert_eq!(
            env.client.request(&submit_price()).await.unwrap_err().kind,
            ErrorKind::Certificate
        );
        assert_eq!(env.transport.count(), 1);
    }

    #[tokio::test]
    async fn online_means_that_our_server_answers() {
        let login_page = ApiResponse {
            body: b"<html>login wifi</html>".to_vec(),
            ..response(200, &json!(null))
        };
        let env = TestEnvironment::new([
            Ok(error(404, "TIDAK_DITEMUKAN")),
            Ok(login_page),
            Err(ErrorKind::Certificate),
            Ok(response(200, &json!({"data": 1}))),
        ]);
        for _ in 0..4 {
            let _ = env
                .client
                .request(&ApiRequest::new(HttpMethod::Get, "/v1/x"))
                .await;
        }
        assert_eq!(env.events.connections(), [false, true]);
    }
}

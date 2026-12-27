//! Read data: from the server when possible, from the cache when offline, always with the time of the data.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;

use crate::application::api_client::ApiClient;
use crate::application::ports::{ApiRequest, CacheEntry, Clock, LocalStorage};
use crate::domain::error::{ErrorKind, RecoveryAction, SdkError};

#[derive(Clone, PartialEq, Eq)]
pub struct Timestamped<T> {
    pub value: T,
    /// Server time when this value was last known to be right.
    pub server_time: DateTime<Utc>,
    pub is_from_cache: bool,
}

impl<T> std::fmt::Debug for Timestamped<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Timestamped({}, from cache: {})",
            self.server_time, self.is_from_cache
        )
    }
}

#[derive(Debug, Clone)]
pub struct CachedFetch {
    pub client: Arc<ApiClient>,
    pub clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for dyn Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clock")
    }
}

impl CachedFetch {
    /// `source` identifies the cache entry; include the query when the content depends on it.
    pub async fn execute<T: DeserializeOwned>(
        &self,
        storage: &dyn LocalStorage,
        source: &str,
        request: ApiRequest,
    ) -> Result<Timestamped<T>, SdkError> {
        // A cache entry of an older app version that no longer decodes counts as missing.
        let entry = storage.read_cache(source)?;
        let cached = entry.and_then(|entry| {
            serde_json::from_slice::<T>(&entry.body)
                .ok()
                .map(|value| (value, entry))
        });
        let request = ApiRequest {
            etag: cached.as_ref().and_then(|(_, entry)| entry.etag.clone()),
            ..request
        };
        let payload = match (self.client.request(&request).await, cached) {
            (Ok(payload), Some((value, entry))) if payload.status == 304 => {
                let server_time = payload.server_time.unwrap_or_else(|| self.clock.now());
                storage.write_cache(source, &CacheEntry { server_time, ..entry })?;
                return Ok(Timestamped {
                    value,
                    server_time,
                    is_from_cache: false,
                });
            }
            (Err(error), Some((value, entry))) if error.action == RecoveryAction::Retry => {
                return Ok(Timestamped {
                    value,
                    server_time: entry.server_time,
                    is_from_cache: true,
                });
            }
            (result, _) => result?,
        };
        if payload.status == 304 {
            return Err(SdkError::local(ErrorKind::MalformedResponse { status: 304 }));
        }
        let value = payload.decode()?;
        let server_time = payload.server_time.unwrap_or_else(|| self.clock.now());
        let fresh = CacheEntry {
            body: payload.data.to_string().into_bytes(),
            etag: payload.etag,
            server_time,
        };
        storage.write_cache(source, &fresh)?;
        Ok(Timestamped {
            value,
            server_time,
            is_from_cache: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::ports::{ApiResponse, HttpMethod};
    use crate::application::testing::{FakeStorage, TestEnvironment, error, response, time};

    async fn fetch(env: &TestEnvironment, storage: &FakeStorage) -> Result<Timestamped<Vec<u32>>, SdkError> {
        let use_case = CachedFetch {
            client: env.client.clone(),
            clock: env.clock.clone(),
        };
        use_case
            .execute(
                storage,
                "tugas",
                ApiRequest::new(HttpMethod::Get, "/v1/lapangan/tugas/saya"),
            )
            .await
    }

    fn tasks_at(minute: u32) -> ApiResponse {
        let base = response(200, &json!({"data": [1, 2]}));
        ApiResponse {
            etag: Some("\"e1\"".into()),
            server_time: Some(time(minute)),
            ..base
        }
    }

    #[tokio::test]
    async fn offline_shows_the_cache_with_the_time_of_its_data() {
        let storage = FakeStorage::default();
        let env = TestEnvironment::new([
            Ok(tasks_at(1)),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
        ]);
        assert!(!fetch(&env, &storage).await.unwrap().is_from_cache);
        let fetched = fetch(&env, &storage).await.unwrap();
        assert_eq!(
            (fetched.value, fetched.server_time, fetched.is_from_cache),
            (vec![1, 2], time(1), true)
        );
    }

    #[tokio::test]
    async fn an_unchanged_answer_only_moves_the_time() {
        let storage = FakeStorage::default();
        let unchanged = ApiResponse {
            body: vec![],
            server_time: Some(time(9)),
            ..response(304, &json!(null))
        };
        let env = TestEnvironment::new([Ok(tasks_at(1)), Ok(unchanged)]);
        fetch(&env, &storage).await.unwrap();
        let fetched = fetch(&env, &storage).await.unwrap();
        assert_eq!(
            (fetched.value, fetched.server_time, fetched.is_from_cache),
            (vec![1, 2], time(9), false)
        );
        assert_eq!(env.transport.last_request().etag.as_deref(), Some("\"e1\""));
        assert_eq!(storage.read_cache("tugas").unwrap().unwrap().server_time, time(9));
    }

    #[tokio::test]
    async fn a_refusal_is_not_hidden_by_the_cache() {
        let storage = FakeStorage::default();
        let env = TestEnvironment::new([Ok(tasks_at(1)), Ok(error(403, "TIDAK_BERIZIN"))]);
        fetch(&env, &storage).await.unwrap();
        assert_eq!(
            fetch(&env, &storage).await.unwrap_err().action,
            RecoveryAction::ShowMessage
        );
    }

    #[tokio::test]
    async fn an_unreadable_cache_is_fetched_again_without_its_etag() {
        let storage = FakeStorage::default();
        let old_entry = CacheEntry {
            body: b"{}".to_vec(),
            etag: Some("\"old\"".into()),
            server_time: time(0),
        };
        storage.write_cache("tugas", &old_entry).unwrap();
        let env = TestEnvironment::new([Ok(tasks_at(2))]);
        assert_eq!(fetch(&env, &storage).await.unwrap().value, [1, 2]);
        assert_eq!(env.transport.last_request().etag, None);
    }
}

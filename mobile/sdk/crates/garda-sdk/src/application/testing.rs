//! Fakes of all ports.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::application::api_client::ApiClient;
use crate::application::ports::{
    ApiRequest, ApiResponse, CacheEntry, Clock, LocalStorage, RandomSource, StorageFactory, TokenVault,
    Transport,
};
use crate::domain::error::{ErrorKind, SdkError};
use crate::domain::secret::Secret;

pub fn time(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 27, 1, minute, 0).unwrap()
}

pub fn response(status: u16, body: &Value) -> ApiResponse {
    ApiResponse {
        status,
        body: body.to_string().into_bytes(),
        etag: None,
        server_time: None,
        retry_after_seconds: None,
    }
}

pub fn error(status: u16, code: &str) -> ApiResponse {
    let body = json!({"code": code, "message": "m", "details": {"field": "x"}, "request_id": "r-1"});
    response(status, &json!({ "error": body }))
}

#[derive(Default)]
pub struct FakeTransport {
    reply: Mutex<VecDeque<Result<ApiResponse, ErrorKind>>>,
    sent: Mutex<Vec<ApiRequest>>,
}

impl FakeTransport {
    pub fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    pub fn last_request(&self) -> ApiRequest {
        self.sent.lock().unwrap().last().unwrap().clone()
    }
}

#[async_trait]
impl Transport for FakeTransport {
    async fn send(&self, p: &ApiRequest) -> Result<ApiResponse, ErrorKind> {
        self.sent.lock().unwrap().push(p.clone());
        self.reply
            .lock()
            .unwrap()
            .pop_front()
            .expect("no reply queued for this request")
    }
}

#[derive(Default)]
pub struct FakeClock(Mutex<Vec<u128>>);

impl FakeClock {
    pub fn sleeps_ms(&self) -> Vec<u128> {
        self.0.lock().unwrap().clone()
    }
}

#[async_trait]
impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        time(30)
    }
    async fn sleep(&self, duration: Duration) {
        self.0.lock().unwrap().push(duration.as_millis());
    }
}

pub struct FakeRandomSource;

impl RandomSource for FakeRandomSource {
    fn generate_key(&self) -> Result<Secret, SdkError> {
        Ok(Secret::new("ab".repeat(32)))
    }
    fn random_below(&self, limit: u64) -> u64 {
        limit.saturating_sub(1)
    }
}

pub struct TestEnvironment {
    pub transport: Arc<FakeTransport>,
    pub clock: Arc<FakeClock>,
    pub client: Arc<ApiClient>,
}

impl TestEnvironment {
    pub fn new(reply: impl IntoIterator<Item = Result<ApiResponse, ErrorKind>>) -> Self {
        let reply = Mutex::new(reply.into_iter().collect());
        let transport = Arc::new(FakeTransport {
            reply,
            ..Default::default()
        });
        let clock = Arc::new(FakeClock::default());
        let client = Arc::new(ApiClient::new(
            transport.clone(),
            clock.clone(),
            Arc::new(FakeRandomSource),
        ));
        Self {
            transport,
            clock,
            client,
        }
    }
}

#[derive(Default)]
pub struct FakeStorage(Mutex<HashMap<String, CacheEntry>>);

impl LocalStorage for FakeStorage {
    fn read_cache(&self, source: &str) -> Result<Option<CacheEntry>, SdkError> {
        Ok(self.0.lock().unwrap().get(source).cloned())
    }
    fn write_cache(&self, source: &str, cache: &CacheEntry) -> Result<(), SdkError> {
        self.0.lock().unwrap().insert(source.into(), cache.clone());
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeStorageFactory(Mutex<HashMap<Uuid, Secret>>);

impl StorageFactory for FakeStorageFactory {
    fn exists(&self, account_id: Uuid) -> bool {
        self.0.lock().unwrap().contains_key(&account_id)
    }
    fn open(&self, account_id: Uuid, key: &Secret) -> Result<Arc<dyn LocalStorage>, SdkError> {
        let mut all = self.0.lock().unwrap();
        if all.entry(account_id).or_insert_with(|| key.clone()) != key {
            return Err(SdkError::local(ErrorKind::StorageKeyLost));
        }
        Ok(Arc::new(FakeStorage::default()))
    }
}

#[derive(Default)]
pub struct FakeTokenVault {
    body: Mutex<HashMap<String, Secret>>,
    is_rejecting: AtomicBool,
}

impl FakeTokenVault {
    pub fn write_count(&self) -> usize {
        self.body.lock().unwrap().len()
    }
    pub fn reject_writes(&self) {
        self.is_rejecting.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl TokenVault for FakeTokenVault {
    async fn read(&self, key: &str) -> Result<Option<Secret>, SdkError> {
        Ok(self.body.lock().unwrap().get(key).cloned())
    }
    async fn write(&self, key: &str, value: &Secret) -> Result<(), SdkError> {
        if self.is_rejecting.load(Ordering::SeqCst) {
            return Err(SdkError::local(ErrorKind::Vault));
        }
        self.body.lock().unwrap().insert(key.into(), value.clone());
        Ok(())
    }
}

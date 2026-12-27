//! Fakes of all ports.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::application::api_client::ApiClient;
use crate::application::ports::{
    ApiRequest, ApiResponse, CacheEntry, CachedPhoto, Clock, EventPublisher, LocalStorage, Preferences,
    QueueObserver, RandomSource, SdkEvent, StorageChange, StorageFactory, TokenVault, Transport,
};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::SyncQueue;
use crate::application::usecases::cached_fetch::Reader;
use crate::application::usecases::open_storage::OpenStorage;
use crate::domain::error::{ErrorKind, SdkError};
use crate::domain::queued_entry::{QueuedEntry, QueuedJob};
use crate::domain::secret::Secret;

pub fn time(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 27, 1, minute, 0).unwrap()
}

pub fn response(status: u16, body: &Value) -> ApiResponse {
    ApiResponse {
        status,
        // These carry no body, whatever the test passes.
        body: if matches!(status, 204 | 304) {
            Vec::new()
        } else {
            body.to_string().into_bytes()
        },
        etag: None,
        server_time: None,
        retry_after_seconds: None,
    }
}

pub fn error(status: u16, code: &str) -> ApiResponse {
    let body = json!({"code": code, "message": "m", "details": {"field": "x"}, "request_id": "r-1"});
    response(status, &json!({ "error": body }))
}

type Server = dyn Fn(&ApiRequest) -> Result<ApiResponse, ErrorKind> + Send + Sync;

#[derive(Default)]
pub struct FakeTransport {
    reply: Mutex<VecDeque<Result<ApiResponse, ErrorKind>>>,
    /// Answers instead of `reply` when present.
    server: Option<Box<Server>>,
    sent: Mutex<Vec<ApiRequest>>,
}

impl FakeTransport {
    pub fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    pub fn count_of(&self, path: &str) -> usize {
        let sent = self.sent.lock().unwrap();
        sent.iter().filter(|request| request.path == path).count()
    }
    pub fn last_request(&self) -> ApiRequest {
        self.sent.lock().unwrap().last().unwrap().clone()
    }
}

#[async_trait]
impl Transport for FakeTransport {
    async fn send(&self, p: &ApiRequest) -> Result<ApiResponse, ErrorKind> {
        self.sent.lock().unwrap().push(p.clone());
        if let Some(server) = &self.server {
            // Lets other tasks run in between, like a real network.
            tokio::task::yield_now().await;
            let answer = server(p);
            tokio::task::yield_now().await;
            return answer;
        }
        self.reply
            .lock()
            .unwrap()
            .pop_front()
            .expect("no reply queued for this request")
    }
}

#[derive(Default)]
pub struct FakeClock(Mutex<Vec<u128>>, Mutex<chrono::Duration>);

impl FakeClock {
    pub fn advance(&self, duration: chrono::Duration) {
        *self.1.lock().unwrap() += duration;
    }
    pub fn sleeps_ms(&self) -> Vec<u128> {
        self.0.lock().unwrap().clone()
    }
}

#[async_trait]
impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        time(30) + *self.1.lock().unwrap()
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

#[derive(Default)]
pub struct FakeEventPublisher(Mutex<Vec<SdkEvent>>);

impl FakeEventPublisher {
    /// Without changes of the connection.
    pub fn all(&self) -> Vec<SdkEvent> {
        let mut events = self.0.lock().unwrap().clone();
        events.retain(|event| !matches!(event, SdkEvent::ConnectionChanged { .. }));
        events
    }
    pub fn connections(&self) -> Vec<bool> {
        let events = self.0.lock().unwrap();
        let is_online = |event: &SdkEvent| match event {
            SdkEvent::ConnectionChanged { is_online } => Some(*is_online),
            _ => None,
        };
        events.iter().filter_map(is_online).collect()
    }
}

impl EventPublisher for FakeEventPublisher {
    fn publish(&self, event: SdkEvent) {
        self.0.lock().unwrap().push(event);
    }
}

#[derive(Default)]
pub struct FakePreferences(Mutex<HashMap<String, String>>);

impl Preferences for FakePreferences {
    fn read(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn write(&self, key: &str, value: Option<&str>) -> Result<(), SdkError> {
        let mut all = self.0.lock().unwrap();
        match value {
            Some(value) => all.insert(key.into(), value.into()),
            None => all.remove(key),
        };
        Ok(())
    }
}

pub struct TestEnvironment {
    pub transport: Arc<FakeTransport>,
    pub clock: Arc<FakeClock>,
    pub client: Arc<ApiClient>,
    pub events: Arc<FakeEventPublisher>,
}

impl TestEnvironment {
    pub fn new(reply: impl IntoIterator<Item = Result<ApiResponse, ErrorKind>>) -> Self {
        Self::with_transport(FakeTransport {
            reply: Mutex::new(reply.into_iter().collect()),
            ..Default::default()
        })
    }

    pub fn with_server(
        server: impl Fn(&ApiRequest) -> Result<ApiResponse, ErrorKind> + Send + Sync + 'static,
    ) -> Self {
        Self::with_transport(FakeTransport {
            server: Some(Box::new(server)),
            ..Default::default()
        })
    }

    fn with_transport(transport: FakeTransport) -> Self {
        let transport = Arc::new(transport);
        let clock = Arc::new(FakeClock::default());
        let events = Arc::new(FakeEventPublisher::default());
        let client = Arc::new(ApiClient::new(
            transport.clone(),
            clock.clone(),
            Arc::new(FakeRandomSource),
            events.clone(),
        ));
        Self {
            transport,
            clock,
            client,
            events,
        }
    }
}

/// Keeps entries and jobs as JSON, like the real one, so what cannot be stored fails here too.
#[derive(Default)]
pub struct FakeStorage {
    cache: Mutex<HashMap<String, CacheEntry>>,
    entries: Mutex<Vec<(Uuid, String)>>,
    jobs: Mutex<Vec<(Uuid, String)>>,
    values: Mutex<HashMap<&'static str, String>>,
    photos: Mutex<HashMap<String, Vec<u8>>>,
    cached_photos: Mutex<HashMap<(String, &'static str), CachedPhoto>>,
    is_full: AtomicBool,
}

impl FakeStorage {
    /// Every write fails, like a phone without space.
    pub fn fill_up(&self) {
        self.is_full.store(true, Ordering::SeqCst);
    }
    pub fn add_photo(&self, name: &str) {
        self.photos.lock().unwrap().insert(name.into(), vec![1]);
    }
    fn check_space(&self) -> Result<(), SdkError> {
        if self.is_full.load(Ordering::SeqCst) {
            return Err(SdkError::local(ErrorKind::StorageFull));
        }
        Ok(())
    }
}

fn put(rows: &Mutex<Vec<(Uuid, String)>>, id: Uuid, body: String) {
    let mut rows = rows.lock().unwrap();
    match rows.iter_mut().find(|(known, _)| *known == id) {
        Some(row) => row.1 = body,
        None => rows.push((id, body)),
    }
}

fn read<T: serde::de::DeserializeOwned>(rows: &Mutex<Vec<(Uuid, String)>>) -> Vec<T> {
    let rows = rows.lock().unwrap();
    rows.iter()
        .map(|(_, body)| serde_json::from_str(body).unwrap())
        .collect()
}

impl LocalStorage for FakeStorage {
    fn read_cache(&self, source: &str) -> Result<Option<CacheEntry>, SdkError> {
        Ok(self.cache.lock().unwrap().get(source).cloned())
    }
    fn write_cache(&self, source: &str, cache: &CacheEntry) -> Result<(), SdkError> {
        self.cache.lock().unwrap().insert(source.into(), cache.clone());
        Ok(())
    }
    fn entries(&self) -> Result<Vec<QueuedEntry>, SdkError> {
        let mut entries: Vec<QueuedEntry> = read(&self.entries);
        entries.sort_by_key(|entry| entry.recorded_at);
        Ok(entries)
    }
    fn jobs(&self) -> Result<Vec<QueuedJob>, SdkError> {
        Ok(read(&self.jobs))
    }
    fn read_value(&self, key: &'static str) -> Result<Option<String>, SdkError> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }
    fn commit(&self, changes: &[StorageChange]) -> Result<(), SdkError> {
        self.check_space()?;
        for change in changes.iter().cloned() {
            match change {
                StorageChange::PutEntry(entry) => {
                    put(
                        &self.entries,
                        entry.local_id,
                        serde_json::to_string(&entry).unwrap(),
                    );
                }
                StorageChange::RemoveEntry(id) => self.entries.lock().unwrap().retain(|row| row.0 != id),
                StorageChange::PutJob(job) => put(&self.jobs, job.id, serde_json::to_string(&job).unwrap()),
                StorageChange::RemoveJob(id) => self.jobs.lock().unwrap().retain(|row| row.0 != id),
                StorageChange::SetValue(key, Some(value)) => {
                    self.values.lock().unwrap().insert(key, value);
                }
                StorageChange::SetValue(key, None) => {
                    self.values.lock().unwrap().remove(key);
                }
            }
        }
        Ok(())
    }
    fn import_photo(&self, source: &Path, name: &str) -> Result<(), SdkError> {
        self.photos
            .lock()
            .unwrap()
            .insert(name.into(), source.display().to_string().into_bytes());
        Ok(())
    }
    fn read_photo(&self, name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        Ok(self.photos.lock().unwrap().get(name).cloned())
    }
    fn delete_photo(&self, name: &str) -> Result<(), SdkError> {
        self.photos.lock().unwrap().remove(name);
        Ok(())
    }
    fn photo_names(&self) -> Result<Vec<String>, SdkError> {
        Ok(self.photos.lock().unwrap().keys().cloned().collect())
    }
    fn photo_path(&self, name: &str) -> String {
        name.to_owned()
    }
    fn read_cached_photo(
        &self,
        entry_id: &str,
        size: &'static str,
        _: DateTime<Utc>,
    ) -> Result<Option<CachedPhoto>, SdkError> {
        let photos = self.cached_photos.lock().unwrap();
        Ok(photos.get(&(entry_id.to_owned(), size)).cloned())
    }
    fn write_cached_photo(
        &self,
        entry_id: &str,
        size: &'static str,
        photo: &CachedPhoto,
        _: DateTime<Utc>,
        _: u64,
    ) -> Result<(), SdkError> {
        self.check_space()?;
        let mut photos = self.cached_photos.lock().unwrap();
        photos.insert((entry_id.to_owned(), size), photo.clone());
        Ok(())
    }
    fn forget_cached_photo(&self, entry_id: &str) -> Result<(), SdkError> {
        self.cached_photos
            .lock()
            .unwrap()
            .retain(|(id, _), _| id != entry_id);
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeQueueObserver(AtomicUsize);

impl QueueObserver for FakeQueueObserver {
    fn queue_changed(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

pub const ACCOUNT: Uuid = Uuid::from_u128(7);

/// An officer who is signed in, with everything a use case needs.
pub struct SignedIn {
    pub transport: Arc<FakeTransport>,
    pub clock: Arc<FakeClock>,
    pub vault: FakeTokenVault,
    pub sessions: Arc<SessionManager>,
    pub storage: Arc<FakeStorage>,
    pub queue: Arc<SyncQueue>,
    factory: Arc<FakeStorageFactory>,
}

impl SignedIn {
    pub fn replying(reply: impl IntoIterator<Item = Result<ApiResponse, ErrorKind>>) -> Self {
        let reply = Mutex::new(reply.into_iter().collect::<VecDeque<_>>());
        Self::with_server(move |_| reply.lock().unwrap().pop_front().expect("no reply queued"))
    }

    /// `server` never sees the token refresh.
    pub fn with_server(
        server: impl Fn(&ApiRequest) -> Result<ApiResponse, ErrorKind> + Send + Sync + 'static,
    ) -> Self {
        let env = TestEnvironment::with_server(move |request| {
            if request.path == "/v1/auth/refresh" {
                let tokens = json!({
                    "access_token": "access", "refresh_token": "refresh", "expires_in": 86_400,
                    "token_type": "Bearer", "wajib_ganti_password": false, "wajib_setup_mfa": false,
                });
                return Ok(response(200, &json!({ "data": tokens })));
            }
            server(request)
        });
        let preferences = Arc::new(FakePreferences::default());
        preferences
            .write("session.active_account", Some(&ACCOUNT.to_string()))
            .unwrap();
        let vault = FakeTokenVault::default();
        let key = Secret::new("ab".repeat(32));
        for (name, value) in [
            ("refresh_token", Secret::new("refresh")),
            ("database_key", key.clone()),
        ] {
            vault
                .body
                .lock()
                .unwrap()
                .insert(format!("{name}.{ACCOUNT}"), value);
        }
        let storage = Arc::new(FakeStorage::default());
        let factory = Arc::new(FakeStorageFactory::default());
        factory.0.lock().unwrap().insert(ACCOUNT, (key, storage.clone()));
        let opened = OpenStorage::new(factory.clone(), Arc::new(FakeRandomSource));
        Self {
            sessions: Arc::new(SessionManager::new(
                env.client,
                env.clock.clone(),
                preferences,
                env.events,
                Arc::new(opened),
            )),
            transport: env.transport,
            clock: env.clock,
            vault,
            storage,
            factory,
            queue: Arc::new(SyncQueue::new(Arc::new(FakeQueueObserver::default()))),
        }
    }

    pub fn has_files(&self, account_id: Uuid) -> bool {
        self.factory.exists(account_id)
    }

    pub fn reader(&self) -> Reader<'_> {
        Reader {
            vault: &self.vault,
            account_id: ACCOUNT,
            storage: &*self.storage,
        }
    }
}

#[derive(Default)]
pub struct FakeStorageFactory(Mutex<HashMap<Uuid, (Secret, Arc<FakeStorage>)>>);

impl StorageFactory for FakeStorageFactory {
    fn set_aside(&self, account_id: Uuid) -> Result<(), SdkError> {
        self.0.lock().unwrap().remove(&account_id);
        Ok(())
    }
    fn erase(&self, account_id: Uuid) -> Result<(), SdkError> {
        self.set_aside(account_id)
    }
    fn exists(&self, account_id: Uuid) -> bool {
        self.0.lock().unwrap().contains_key(&account_id)
    }
    fn open(&self, account_id: Uuid, key: &Secret) -> Result<Arc<dyn LocalStorage>, SdkError> {
        let mut all = self.0.lock().unwrap();
        let (known_key, storage) = all
            .entry(account_id)
            .or_insert_with(|| (key.clone(), Arc::default()));
        if known_key != key {
            return Err(SdkError::local(ErrorKind::StorageKeyLost));
        }
        Ok(storage.clone())
    }
}

#[derive(Default)]
pub struct FakeTokenVault {
    body: Mutex<HashMap<String, Secret>>,
    is_rejecting: AtomicBool,
    is_broken: AtomicBool,
}

impl FakeTokenVault {
    pub fn get(&self, key: &str) -> Option<String> {
        let body = self.body.lock().unwrap();
        body.get(key).map(|value| value.expose().to_owned())
    }
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.body.lock().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    }
    pub fn write_count(&self) -> usize {
        self.body.lock().unwrap().len()
    }
    /// Every call fails, like a Keystore that lost its master key.
    pub fn break_down(&self) {
        self.is_broken.store(true, Ordering::SeqCst);
    }
    pub fn reject_writes(&self) {
        self.is_rejecting.store(true, Ordering::SeqCst);
    }
}

#[async_trait]
impl TokenVault for FakeTokenVault {
    async fn read(&self, key: &str) -> Result<Option<Secret>, SdkError> {
        if self.is_broken.load(Ordering::SeqCst) {
            return Err(SdkError::local(ErrorKind::Vault));
        }
        Ok(self.body.lock().unwrap().get(key).cloned())
    }
    async fn delete(&self, key: &str) -> Result<(), SdkError> {
        self.body.lock().unwrap().remove(key);
        Ok(())
    }
    async fn write(&self, key: &str, value: &Secret) -> Result<(), SdkError> {
        if self.is_rejecting.load(Ordering::SeqCst) {
            return Err(SdkError::local(ErrorKind::Vault));
        }
        self.body.lock().unwrap().insert(key.into(), value.clone());
        Ok(())
    }
}

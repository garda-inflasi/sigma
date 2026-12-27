//! D4: canary secrets pass through every entry point of the SDK, and none appears in the log at TRACE level, including the
//! logs of the libraries below.

// Clippy only recognises #[test] functions, not the fakes in this file.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use garda_sdk::application::ports::{
    ApiRequest, CacheEntry, EventPublisher, HttpMethod, Preferences, QueueObserver, SdkEvent, StorageFactory,
    TokenVault,
};
use garda_sdk::application::session_manager::SessionManager;
use garda_sdk::application::sync_queue::SyncQueue;
use garda_sdk::application::usecases::load_reference_data::LoadReferenceData;
use garda_sdk::application::usecases::save_price::{NewPriceEntry, SavePrice};
use garda_sdk::application::usecases::sync_now::{SyncNow, SyncRequest, SyncTrigger};
use garda_sdk::application::{
    api_client::ApiClient,
    usecases::{
        cached_fetch::{CachedFetch, Reader},
        open_storage::OpenStorage,
    },
};
use garda_sdk::domain::error::SdkError;
use garda_sdk::domain::location::{Location, LocationSource};
use garda_sdk::domain::price::PriceType;
use garda_sdk::domain::secret::Secret;
use garda_sdk_adapters::preferences::FilePreferences;
use garda_sdk_adapters::storage::SqliteStorageFactory;
use garda_sdk_adapters::system::{SystemClock, SystemRandom};
use garda_sdk_adapters::transport::{HttpConfig, HttpTransport};
use garda_sdk_ffi::api::sdk::{Sdk, VaultAnswer};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const TOKEN: &str = "CANARY-token";
const PASSWORD: &str = "CANARY-password";
const CODE: &str = "CANARY-731946";
const EMAIL: &str = "canary-petugas@contoh.id";
const LATITUDE: &str = "5.548290731";
const PRICE: &str = "731946825";
const SECRETS: [&str; 8] = [
    "CANARY", "canary", TOKEN, CODE, EMAIL, LATITUDE, PRICE, "73194682",
];

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Keeps the values, so the test can also search the log for the database key.
#[derive(Default)]
struct Vault(Mutex<HashMap<String, Secret>>);

struct NoEvents;

impl EventPublisher for NoEvents {
    fn publish(&self, _: SdkEvent) {}
}

impl QueueObserver for NoEvents {
    fn queue_changed(&self) {}
}

#[async_trait]
impl TokenVault for Vault {
    async fn read(&self, key: &str) -> Result<Option<Secret>, SdkError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    async fn write(&self, key: &str, value: &Secret) -> Result<(), SdkError> {
        self.0.lock().unwrap().insert(key.into(), value.clone());
        Ok(())
    }
    async fn delete(&self, _: &str) -> Result<(), SdkError> {
        Ok(())
    }
}

/// Echoes the secrets in success and error replies, depending on the path.
async fn spawn_server() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = vec![0; 16384];
            let length = socket.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..length]).into_owned();
            let data = json!({"harga": PRICE, "lintang": LATITUDE, "email": EMAIL, "access_token": TOKEN});
            let (status, body) = if request.contains("/v1/app/version") {
                (
                    200,
                    json!({"data": {"force_update": false, "min_version": PASSWORD, "store_url": null}})
                        .to_string(),
                )
            } else if request.contains("/v1/auth/refresh") {
                let tokens = json!({"access_token": TOKEN, "refresh_token": TOKEN, "expires_in": 900,
                    "token_type": "Bearer", "wajib_ganti_password": false, "wajib_setup_mfa": false});
                (200, json!({ "data": tokens }).to_string())
            } else if request.contains("/v1/lapangan/acuan") {
                let data = json!({"median_7_hari": [], "komoditas": [{"id": "K", "nama": "CANARY-komoditas", "satuan": "kg"}],
                    "pasar": [{"id": "P", "nama": "CANARY-pasar", "kabupaten": "11.71", "lat": 5.5, "lng": 95.3, "radius_m": 400}]});
                (200, json!({ "data": data }).to_string())
            } else if request.contains("/v1/error") || request.contains("/v1/lapangan/sync") {
                let error =
                    json!({"code": "HARGA_KONFLIK", "message": EMAIL, "details": data, "request_id": "r-1"});
                (409, json!({ "error": error }).to_string())
            } else if request.contains("/v1/malformed") {
                (200, format!("{{\"data\": {data}"))
            } else {
                (200, json!({ "data": data }).to_string())
            };
            let headers = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all((headers + &body).as_bytes()).await;
        }
    });
    address
}

fn request(path: &str) -> ApiRequest {
    let body =
        json!({"email": EMAIL, "password": PASSWORD, "code": CODE, "harga": PRICE, "lintang": LATITUDE});
    ApiRequest {
        access_token: Some(Secret::new(TOKEN)),
        query: vec![("q", EMAIL.into()), ("lat", LATITUDE.into())],
        json: Some(body.to_string().into_bytes().into()),
        ..ApiRequest::new(HttpMethod::Post, path)
    }
}

#[tokio::test]
async fn secrets_never_reach_the_log() {
    let log = Log::default();
    let writer = log.clone();
    // Also captures the `log` crate, which the HTTP and TLS libraries use.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .init();

    let base_url = spawn_server().await;
    let folder = std::env::temp_dir().join(format!("garda-sdk-log-{}", Uuid::new_v4()));
    let folder_text = folder.to_str().unwrap().to_owned();
    let app_version = "1.0.0".to_owned();
    let mut printed = Vec::new();

    let sdk = Sdk::open(
        base_url.clone(),
        folder_text,
        app_version.clone(),
        None,
        |_| Box::pin(async { VaultAnswer::Failed }),
        |_, _| Box::pin(async { VaultAnswer::Failed }),
    )
    .unwrap();
    printed.push(format!("{sdk:?} {:?}", sdk.check_app_version().await));
    printed.push(format!(
        "{:?} {:?} {:?} {:?}",
        sdk.sign_in(EMAIL.into(), PASSWORD.into()).await,
        sdk.request_password_reset(EMAIL.into()).await,
        sdk.reset_password(TOKEN.into(), PASSWORD.into()).await,
        sdk.activate_account(TOKEN.into(), PASSWORD.into()).await,
    ));

    let config = HttpConfig {
        base_url,
        app_version,
        platform: "android",
        device_id: Uuid::new_v4(),
    };
    let client = |config: &HttpConfig| {
        let http = Arc::new(HttpTransport::new(config).unwrap());
        Arc::new(ApiClient::new(
            http,
            Arc::new(SystemClock),
            Arc::new(SystemRandom),
            Arc::new(NoEvents),
        ))
    };
    let healthy = client(&config);
    let unreachable = client(&HttpConfig {
        base_url: "http://127.0.0.1:1".into(),
        ..config
    });
    for path in ["/v1/ok", "/v1/error", "/v1/malformed"] {
        printed.push(format!("{:?}", healthy.request(&request(path)).await));
    }
    let unreadable = healthy
        .request(&request("/v1/ok"))
        .await
        .unwrap()
        .decode::<Vec<u8>>();
    printed.push(format!(
        "{unreadable:?} {:?}",
        unreachable.request(&request("/v1/ok")).await
    ));

    let vault = Vault::default();
    let factory = Arc::new(SqliteStorageFactory(folder.clone()));
    let account_id = Uuid::new_v4();
    let preferences = Arc::new(FilePreferences::new(folder.clone()));
    preferences
        .write("session.active_account", Some(&account_id.to_string()))
        .unwrap();
    let refresh_token = format!("refresh_token.{account_id}");
    vault.write(&refresh_token, &Secret::new(TOKEN)).await.unwrap();
    let sessions = |client| {
        Arc::new(SessionManager::new(
            client,
            Arc::new(SystemClock),
            preferences.clone(),
            Arc::new(NoEvents),
            Arc::new(OpenStorage::new(factory.clone(), Arc::new(SystemRandom))),
        ))
    };
    let signed_in = sessions(healthy);
    let (_, storage) = signed_in.storage(&vault).await.unwrap();
    let reader = Reader {
        vault: &vault,
        account_id,
        storage: &*storage,
    };
    let fetch = CachedFetch {
        sessions: signed_in.clone(),
        clock: Arc::new(SystemClock),
    };
    let get = || ApiRequest {
        method: HttpMethod::Get,
        ..request("/v1/ok")
    };
    printed.push(format!(
        "{:?}",
        fetch.execute::<Value>(reader, "tugas", get()).await.unwrap()
    ));
    let offline = CachedFetch {
        sessions: sessions(unreachable),
        ..fetch
    };
    let from_cache = offline.execute::<Value>(reader, "tugas", get()).await.unwrap();
    assert!(from_cache.is_from_cache && from_cache.value["harga"] == PRICE);
    printed.push(format!(
        "{from_cache:?} {:?}",
        storage.read_cache("tugas").unwrap()
    ));

    // A price with its position, saved and refused by the server.
    let clock = Arc::new(SystemClock);
    let queue = Arc::new(SyncQueue::new(Arc::new(NoEvents)));
    let reference_data = Arc::new(LoadReferenceData::new(signed_in.clone(), clock.clone()));
    printed.push(format!("{reference_data:?}"));
    reference_data.execute(&vault).await.unwrap();
    let save = SavePrice {
        sessions: signed_in.clone(),
        queue: queue.clone(),
        clock: clock.clone(),
        reference_data,
    };
    let new = NewPriceEntry {
        market_id: "P".into(),
        commodity_id: "K".into(),
        price_type: PriceType::Retail,
        price: 73_194_682,
        location: Some(Location::new(LATITUDE.parse().unwrap(), 95.3, 8.0, LocationSource::Gps).unwrap()),
        task_id: None,
        photo_path: None,
        replaces: None,
    };
    printed.push(format!("{new:?} {:?}", save.execute(&vault, new.clone()).await));
    let sync = SyncNow::new(signed_in, queue, clock, Arc::new(SystemRandom));
    let round = SyncRequest {
        trigger: SyncTrigger::Manual,
        is_on_wifi: true,
        time_limit: None,
        photo_of: None,
    };
    printed.push(format!("{:?}", sync.execute(&vault, round).await));
    printed.push(format!("{:?}", storage.entries().unwrap()));

    let entry = CacheEntry {
        body: PASSWORD.into(),
        etag: None,
        server_time: chrono::DateTime::UNIX_EPOCH,
    };
    storage.write_cache("other", &entry).unwrap();
    printed.push(format!(
        "{:?} {:?}",
        factory.open(account_id, &Secret::new(PASSWORD)).err(),
        Secret::new(PASSWORD)
    ));
    let _ = std::fs::remove_dir_all(&folder);

    let database_keys: Vec<String> = vault
        .0
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name.starts_with("database_key"))
        .map(|(_, key)| key.expose().to_owned())
        .collect();
    assert_eq!(database_keys.len(), 1);
    let logged = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
    // Control: the log does have entries, from the SDK and from the libraries below.
    assert!(
        logged.contains("garda_sdk") && logged.contains("/v1/error") && logged.contains("TRACE"),
        "{logged}"
    );
    let all = logged + &printed.join("\n");
    for secret in SECRETS
        .iter()
        .copied()
        .chain(database_keys.iter().map(String::as_str))
    {
        assert!(!all.contains(secret), "{secret} found in log:\n{all}");
    }
}

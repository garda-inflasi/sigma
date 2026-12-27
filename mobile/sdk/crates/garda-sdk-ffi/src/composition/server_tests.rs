//! Two phones against a real `api-mobile`, with connections that are cut halfway. Started by `scripts/uji/sdk_mobile.py`,
//! which prepares the server, two officers and their tasks.

use std::collections::HashMap;
use std::sync::Mutex as StdMutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use garda_sdk::application::ports::TokenVault;
use garda_sdk::application::usecases::load_entry_detail::EntryKey;
use garda_sdk::application::usecases::load_history::HistoryFilter;
use garda_sdk::application::usecases::load_photo::PhotoSize;
use garda_sdk::application::usecases::save_price::NewPriceEntry;
use garda_sdk::application::usecases::sync_now::{SyncOutcome, SyncRequest, SyncSummary, SyncTrigger};
use garda_sdk::domain::location::{Location, LocationSource};
use garda_sdk::domain::price::{PriceAmount, PriceType};
use garda_sdk::domain::queued_entry::{QueuedEntry, ServerStatus};
use garda_sdk::domain::secret::Secret;
use garda_sdk::domain::session::SignInResult;
use garda_sdk::domain::sync_queue::{EntryState, PhotoState};
use garda_sdk::domain::task::TaskStatus;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

#[derive(Default)]
struct Vault(StdMutex<HashMap<String, Secret>>);

#[async_trait]
impl TokenVault for Vault {
    async fn read(&self, key: &str) -> Result<Option<Secret>, SdkError> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    async fn write(&self, key: &str, value: &Secret) -> Result<(), SdkError> {
        self.0.lock().unwrap().insert(key.into(), value.clone());
        Ok(())
    }
    async fn delete(&self, key: &str) -> Result<(), SdkError> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

/// Stands between a phone and the server and cuts the next connections.
#[derive(Default)]
struct Line {
    /// The request never leaves.
    cut_before: AtomicUsize,
    /// Half of the request arrives.
    cut_halfway: AtomicUsize,
    /// The server handles it, the answer is lost.
    cut_answer: AtomicUsize,
}

fn take(counter: &AtomicUsize) -> bool {
    counter
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1))
        .is_ok()
}

async fn read_request(socket: &mut TcpStream) -> Vec<u8> {
    let mut request = Vec::new();
    loop {
        let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
        if let Some(head) = text.find("\r\n\r\n") {
            let length = text[..head].split("content-length: ").nth(1);
            let length: usize = length.map_or(0, |rest| rest.lines().next().unwrap().parse().unwrap());
            // Lengths in bytes: the head is ASCII.
            let head = request
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .unwrap();
            if request.len() >= head + 4 + length {
                return request;
            }
        }
        if socket.read_buf(&mut request).await.unwrap_or(0) == 0 {
            return request;
        }
    }
}

async fn read_answer(mut server: TcpStream) -> Vec<u8> {
    let mut answer = Vec::new();
    let _ = server.read_to_end(&mut answer).await;
    answer
}

impl Line {
    async fn connect(self: &Arc<Self>, server: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let line = self.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(line.clone().carry(socket, server.clone()));
            }
        });
        address
    }

    async fn carry(self: Arc<Self>, mut phone: TcpStream, server: String) {
        if take(&self.cut_before) {
            return;
        }
        let request = read_request(&mut phone).await;
        let head = request
            .windows(2)
            .position(|window| window == b"\r\n")
            .unwrap_or(0);
        // One request per connection, so every cut hits exactly one.
        let request = [&request[..head], b"\r\nconnection: close", &request[head..]].concat();
        let mut upstream = TcpStream::connect(server).await.unwrap();
        if take(&self.cut_halfway) {
            let _ = upstream.write_all(&request[..request.len() * 2 / 3]).await;
            return;
        }
        upstream.write_all(&request).await.unwrap();
        let answer = read_answer(upstream).await;
        if !take(&self.cut_answer) {
            let _ = phone.write_all(&answer).await;
            let _ = phone.shutdown().await;
        }
    }
}

struct Phone {
    sdk: Composition,
    vault: Vault,
    line: Arc<Line>,
    folder: std::path::PathBuf,
}

impl Drop for Phone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn setting(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is missing: run scripts/uji/sdk_mobile.py"))
}

const BY_HAND: SyncRequest = SyncRequest {
    trigger: SyncTrigger::Manual,
    is_on_wifi: true,
    time_limit: None,
    photo_of: None,
};

impl Phone {
    async fn sign_in(email: &str) -> Self {
        let line = Arc::new(Line::default());
        let folder = std::env::temp_dir().join(format!("garda-sdk-server-{}", garda_sdk::Uuid::new_v4()));
        let phone = Self {
            sdk: Composition::new(Install {
                base_url: line.connect(setting("GARDA_TEST_SERVER")).await,
                folder: folder.display().to_string(),
                app_version: "1.4.0".into(),
                device_name: Some("SDK test".into()),
            })
            .unwrap(),
            vault: Vault::default(),
            line,
            folder,
        };
        let password = Secret::new(setting("GARDA_TEST_PASSWORD"));
        let result = phone
            .sdk
            .sign_in
            .execute(&phone.vault, email, &password)
            .await
            .unwrap();
        assert!(matches!(result, SignInResult::SignedIn(_)));
        phone.sdk.load_reference_data.execute(&phone.vault).await.unwrap();
        phone
    }

    async fn accept(&self) {
        let code = self
            .sdk
            .load_code_of_conduct
            .execute(&self.vault)
            .await
            .unwrap()
            .unwrap();
        let accept = &self.sdk.accept_code_of_conduct;
        accept.execute(&self.vault, &code.version).await.unwrap();
    }

    fn new_price(commodity_id: &str, price: i64) -> NewPriceEntry {
        NewPriceEntry {
            market_id: setting("GARDA_TEST_MARKET"),
            commodity_id: commodity_id.into(),
            price_type: PriceType::Retail,
            price,
            location: None,
            task_id: None,
            photo_path: None,
            replaces: None,
        }
    }

    async fn record(&self, new: NewPriceEntry) -> QueuedEntry {
        self.sdk.save_price.execute(&self.vault, new).await.unwrap().entry
    }

    async fn sync(&self) -> SyncSummary {
        self.sdk.sync_now.execute(&self.vault, BY_HAND).await.unwrap()
    }

    async fn entry(&self, entry: &QueuedEntry) -> QueuedEntry {
        let overview = self.sdk.watch_sync_queue.execute(&self.vault).await.unwrap();
        let mut entries = overview.entries.into_iter();
        entries.find(|known| known.local_id == entry.local_id).unwrap()
    }

    /// Entries the server has, and how many of them have a photo.
    async fn on_server(&self) -> (usize, usize) {
        use garda_sdk::application::ports::{ApiRequest, HttpMethod};
        let account_id = self.sdk.sessions.active_account().unwrap();
        let request = ApiRequest {
            query: vec![("limit", "100".into())],
            ..ApiRequest::new(HttpMethod::Get, "/v1/harga/saya")
        };
        let answer = self
            .sdk
            .sessions
            .request(&self.vault, account_id, request)
            .await
            .unwrap();
        let entries = answer.data.as_array().unwrap().clone();
        let photos = entries.iter().filter(|entry| entry["ada_foto"] == true).count();
        (entries.len(), photos)
    }
}

fn commodities() -> Vec<String> {
    setting("GARDA_TEST_COMMODITIES")
        .split(',')
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
#[ignore = "needs a server: scripts/uji/sdk_mobile.py"]
async fn a_working_day_on_a_bad_line() {
    let phone = Phone::sign_in(&setting("GARDA_TEST_OFFICER_1")).await;
    let vault = &phone.vault;
    let photo = phone.folder.join("camera.png");
    std::fs::write(&photo, std::fs::read(setting("GARDA_TEST_PHOTO")).unwrap()).unwrap();

    // The task and its checklist are on the phone before the signal is gone.
    let tasks = phone.sdk.load_my_tasks.execute(vault).await.unwrap().value;
    assert_eq!((tasks.len(), tasks[0].progress.completed_count), (1, 0));
    let task_id = tasks[0].id.clone();
    let checklist = phone
        .sdk
        .load_task_detail
        .cached(vault, &task_id)
        .await
        .unwrap()
        .unwrap()
        .value;
    assert_eq!(checklist.items.len(), 3);

    // Without an acceptance nothing is recorded; accepted here, it goes out before the prices.
    phone.sdk.load_code_of_conduct.execute(vault).await.unwrap();
    let new = |commodity_id: &str| NewPriceEntry {
        task_id: Some(task_id.clone()),
        photo_path: Some(photo.clone()),
        location: Some(Location::new(5.55, 95.32, 8.0, LocationSource::Gps).unwrap()),
        ..Phone::new_price(commodity_id, 20_000)
    };
    let refused = phone
        .sdk
        .save_price
        .execute(vault, new(&checklist.items[0].commodity_id))
        .await;
    assert_eq!(refused.unwrap_err().code(), Some("KODE_ETIK_BELUM"));
    phone.accept().await;
    let mut entries = Vec::new();
    for item in &checklist.items {
        entries.push(phone.record(new(&item.commodity_id)).await);
    }
    phone.sdk.complete_task.execute(vault, &task_id).await.unwrap();

    // Every request of the round is cut once at each point; some rounds end early.
    for round in 0..12 {
        let cut = [
            &phone.line.cut_before,
            &phone.line.cut_halfway,
            &phone.line.cut_answer,
        ][round % 3];
        cut.store(3, Ordering::SeqCst);
        phone.sync().await;
        cut.store(0, Ordering::SeqCst);
    }
    let summary = phone.sync().await;
    assert_eq!(
        (summary.outcome, summary.notices),
        (SyncOutcome::Finished, vec![])
    );
    assert_eq!(phone.on_server().await, (3, 3));
    for entry in &entries {
        let entry = phone.entry(entry).await;
        assert_eq!(
            (entry.state, entry.photo_state),
            (EntryState::Done, PhotoState::Uploaded)
        );
    }
    let task = &phone.sdk.load_my_tasks.execute(vault).await.unwrap().value[0];
    assert_eq!(
        (task.status, task.progress.completed_count),
        (TaskStatus::Completed, 3)
    );

    // Three changes while offline become one version, also when its answer is lost.
    let entry = phone.entry(&entries[0]).await;
    for price in [21_000, 22_000, 23_000] {
        phone.record(Phone::new_price(&entry.commodity_id, price)).await;
    }
    phone.line.cut_answer.store(1, Ordering::SeqCst);
    phone.sync().await;
    let changed = phone.entry(&entry).await;
    assert_eq!(changed.price.rupiah(), 23_000);
    assert_eq!(changed.server.unwrap().version, entry.server.unwrap().version + 1);
}

#[tokio::test]
#[ignore = "needs a server: scripts/uji/sdk_mobile.py"]
async fn a_hundred_and_twenty_prices_and_a_dropped_batch() {
    let phone = Phone::sign_in(&setting("GARDA_TEST_OFFICER_2")).await;
    phone.accept().await;
    let all = commodities();
    // Fewer commodities than prices, so markets take turns too.
    let data = phone.sdk.load_reference_data.current().unwrap();
    let regency = &data.markets[0].regency_code;
    let markets: Vec<_> = data
        .markets
        .iter()
        .filter(|market| market.regency_code == *regency)
        .collect();
    let mut count = 0;
    'recording: for market in &data.markets {
        for commodity_id in &all {
            if count == 120 {
                break 'recording;
            }
            let new = NewPriceEntry {
                market_id: market.id.clone(),
                ..Phone::new_price(commodity_id, 15_000 + count)
            };
            phone.record(new).await;
            count += 1;
        }
    }
    assert_eq!((count, markets.is_empty()), (120, false));
    phone.line.cut_answer.store(1, Ordering::SeqCst);
    let summary = phone.sync().await;
    assert_eq!(
        (summary.outcome, summary.sent_prices),
        (SyncOutcome::Finished, 120)
    );
    let overview = phone.sdk.watch_sync_queue.execute(&phone.vault).await.unwrap();
    assert_eq!(overview.unsent_count, 0);
}

#[tokio::test]
#[ignore = "needs a server: scripts/uji/sdk_mobile.py"]
async fn two_phones_disagree_and_solve_it() {
    let (first, second) = (
        Phone::sign_in(&setting("GARDA_TEST_OFFICER_3")).await,
        Phone::sign_in(&setting("GARDA_TEST_OFFICER_4")).await,
    );
    let disputed: Vec<String> = setting("GARDA_TEST_DISPUTED")
        .split(',')
        .map(str::to_owned)
        .collect();
    for phone in [&first, &second] {
        phone.accept().await;
    }
    for commodity_id in &disputed {
        first.record(Phone::new_price(commodity_id, 38_000)).await;
    }
    assert_eq!(first.sync().await.outcome, SyncOutcome::Finished);
    let mut mine = Vec::new();
    for commodity_id in &disputed {
        mine.push(second.record(Phone::new_price(commodity_id, 76_000)).await);
    }
    // The first conflict arrives with the answer, the second only after a lost answer.
    second.line.cut_answer.store(3, Ordering::SeqCst);
    second.sync().await;
    second.sync().await;
    for entry in &mine {
        let entry = second.entry(entry).await;
        assert_eq!(entry.state, EntryState::Conflict);
        let other = entry.conflict.unwrap().comparison.unwrap();
        assert_eq!(other.price, 38_000);
    }
    let note = &second.sdk.add_conflict_note;
    note.execute(&second.vault, mine[0].local_id, "stok baru")
        .await
        .unwrap();
    let change = &second.sdk.change_price;
    let price = PriceAmount::new(38_000).unwrap();
    change
        .execute(&second.vault, mine[1].local_id, price, "salah ketik")
        .await
        .unwrap();
    second.line.cut_answer.store(1, Ordering::SeqCst);
    let summary = second.sync().await;
    assert_eq!(
        (summary.outcome, summary.notices),
        (SyncOutcome::Finished, vec![])
    );
    for (entry, price) in mine.iter().zip([76_000, 38_000]) {
        let entry = second.entry(entry).await;
        assert_eq!((entry.state, entry.price.rupiah()), (EntryState::Done, price));
        assert_eq!(entry.server.unwrap().status, ServerStatus::Submitted);
    }
}

#[tokio::test]
#[ignore = "needs a server: scripts/uji/sdk_mobile.py"]
async fn history_profile_and_the_other_phone() {
    let email = setting("GARDA_TEST_OFFICER_5");
    let (phone, other) = (Phone::sign_in(&email).await, Phone::sign_in(&email).await);
    let (sdk, vault) = (&phone.sdk, &phone.vault);
    phone.accept().await;
    let photo = phone.folder.join("camera.png");
    std::fs::write(&photo, std::fs::read(setting("GARDA_TEST_PHOTO")).unwrap()).unwrap();
    let own = setting("GARDA_TEST_OWN");
    let kinds: Vec<_> = own.split(',').collect();
    let with_photo = phone
        .record(NewPriceEntry {
            photo_path: Some(photo),
            ..Phone::new_price(kinds[0], 21_000)
        })
        .await;
    phone.record(Phone::new_price(kinds[1], 22_000)).await;

    // Unsent prices are in the history before the server knows them, and only once afterwards.
    assert_eq!(
        sdk.load_history
            .cached(vault, HistoryFilter::All)
            .await
            .unwrap()
            .entries
            .len(),
        2
    );
    phone.sync().await;
    let history = sdk.load_history.execute(vault, HistoryFilter::All).await.unwrap();
    assert_eq!(
        (history.entries.len(), history.has_more, history.is_from_cache),
        (2, false, false)
    );
    assert!(
        history
            .entries
            .iter()
            .all(|entry| !entry.is_unsent && entry.server_id.is_some())
    );
    let rejected = sdk
        .load_history
        .execute(vault, HistoryFilter::Rejected)
        .await
        .unwrap();
    assert!(rejected.entries.is_empty());

    // The other phone knows nothing of the queue: it gets the same prices, the detail and the photo from the server.
    let elsewhere = other
        .sdk
        .load_history
        .execute(&other.vault, HistoryFilter::All)
        .await
        .unwrap();
    let entry = elsewhere
        .entries
        .iter()
        .find(|entry| entry.price == 21_000)
        .unwrap();
    assert_eq!(
        (elsewhere.entries.len(), entry.local_id),
        (2, Some(with_photo.local_id))
    );
    let server_id = entry.server_id.clone().unwrap();
    let key = EntryKey::Server(server_id.clone());
    let detail = other
        .sdk
        .load_entry_detail
        .execute(&other.vault, &key)
        .await
        .unwrap();
    assert_eq!(
        (detail.entry.price, detail.timeline.received_at.is_some()),
        (21_000, true)
    );
    let bytes = other
        .sdk
        .load_photo
        .execute(&other.vault, &server_id, PhotoSize::Full)
        .await
        .unwrap();
    assert!(bytes.is_some_and(|bytes| !bytes.is_empty()));

    let performance = sdk.load_performance.execute(vault).await.unwrap().value;
    assert_eq!(performance.sent_entries, 2);
    let profile = sdk
        .update_profile
        .execute(vault, "Aulia Uji", "812-3456-7890")
        .await
        .unwrap();
    assert_eq!(
        (profile.name.as_str(), profile.phone.as_deref()),
        ("Aulia Uji", Some("+6281234567890"))
    );
    assert_eq!(
        sdk.load_profile.execute(vault).await.unwrap().value.name,
        "Aulia Uji"
    );

    assert!(
        !sdk.load_sign_in_history
            .execute(vault, None)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert!(
        !sdk.load_activity
            .execute(vault, None)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    let devices = sdk.load_sessions.execute(vault).await.unwrap();
    assert_eq!(
        (
            devices.len(),
            devices.iter().filter(|device| device.is_this_device).count()
        ),
        (2, 1)
    );
    assert_eq!(sdk.revoke_other_sessions.execute(vault).await.unwrap(), 1);
    assert_eq!(sdk.load_sessions.execute(vault).await.unwrap().len(), 1);
    // The one that was signed out notices it at its next question.
    let refused = other
        .sdk
        .load_performance
        .execute(&other.vault)
        .await
        .unwrap_err();
    assert!(matches!(
        refused.kind,
        garda_sdk::domain::error::ErrorKind::Server { status: 401, .. }
    ));
}

/// The code an authenticator shows `steps` half minutes from now.
fn authenticator_code(secret: &Secret, steps: i64) -> Secret {
    const PROGRAM: &str = "import base64,hmac,struct,sys,time
key=sys.stdin.read().strip().upper(); key=base64.b32decode(key+'='*(-len(key)%8))
d=hmac.new(key,struct.pack('>Q',int(time.time())//30+int(sys.argv[1])),'sha1').digest()
o=d[-1]&15; print(f\"{(struct.unpack('>I',d[o:o+4])[0]&0x7fffffff)%1000000:06}\",end='')";
    use std::io::Write;
    let mut python = std::process::Command::new("python3")
        .args(["-c", PROGRAM, &steps.to_string()])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = python.stdin.take().unwrap();
    input.write_all(secret.expose().as_bytes()).unwrap();
    drop(input);
    Secret::new(String::from_utf8(python.wait_with_output().unwrap().stdout).unwrap())
}

#[tokio::test]
#[ignore = "needs a server: scripts/uji/sdk_mobile.py"]
async fn two_factor_a_revoked_session_and_erasing() {
    let email = setting("GARDA_TEST_OFFICER_6");
    let password = Secret::new(setting("GARDA_TEST_PASSWORD"));
    let phone = Phone::sign_in(&email).await;
    let (sdk, vault) = (&phone.sdk, &phone.vault);
    phone.accept().await;
    phone.sync().await;

    // K2: the session is revoked elsewhere while a price waits here.
    let own = setting("GARDA_TEST_OWN");
    let entry = phone
        .record(Phone::new_price(own.split(',').next().unwrap(), 23_000))
        .await;
    let elsewhere = Phone::sign_in(&email).await;
    assert_eq!(
        elsewhere
            .sdk
            .revoke_other_sessions
            .execute(&elsewhere.vault)
            .await
            .unwrap(),
        1
    );
    assert!(sdk.load_sessions.execute(vault).await.is_err());
    let _ = sdk.sync_now.execute(vault, BY_HAND).await;
    let again = sdk.sign_in.execute(vault, &email, &password).await.unwrap();
    assert!(matches!(again, SignInResult::SignedIn(_)));
    assert_eq!(phone.entry(&entry).await.state, EntryState::Pending);
    phone.sync().await;
    assert!(phone.entry(&entry).await.server.is_some());

    // K1: switched on, signed out, and in again with a new code.
    let setup = sdk.set_up_two_factor.execute(vault).await.unwrap();
    let code = authenticator_code(&setup.secret, 0);
    let (_, backup_codes) = sdk.confirm_two_factor.execute(vault, &code).await.unwrap();
    assert!(!backup_codes.is_empty());
    assert!(
        sdk.load_profile
            .execute(vault)
            .await
            .unwrap()
            .value
            .is_two_factor_on
    );
    sdk.sign_out.execute(vault, false).await.unwrap();
    let half = sdk.sign_in.execute(vault, &email, &password).await.unwrap();
    assert!(matches!(half, SignInResult::TwoFactorRequired));
    let code = authenticator_code(&setup.secret, 1);
    let whole = sdk.verify_two_factor.execute(vault, &code, false).await.unwrap();
    assert!(matches!(whole, SignInResult::SignedIn(_)));

    // K4: with the account, its database, photos, key and tokens go.
    let account_id = sdk.sessions.active_account().unwrap().to_string();
    let files = || {
        walk(&phone.folder)
            .into_iter()
            .filter(|name| name.contains(&account_id))
            .count()
    };
    let keys = || {
        vault
            .0
            .lock()
            .unwrap()
            .keys()
            .filter(|key| key.contains(&account_id))
            .count()
    };
    assert!(files() > 0 && keys() > 0);
    sdk.erase_local_data.execute(vault).await.unwrap();
    assert_eq!((files(), keys()), (0, 0));
}

fn walk(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path());
    entries
        .flat_map(|path| {
            let mut found = vec![path.display().to_string()];
            if path.is_dir() {
                found.extend(walk(&path));
            }
            found
        })
        .collect()
}

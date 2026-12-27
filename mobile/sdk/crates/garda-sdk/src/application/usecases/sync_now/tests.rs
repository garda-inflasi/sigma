use std::collections::HashMap;
use std::future::{Future, poll_fn};
use std::pin::pin;
use std::sync::{Mutex as StdMutex, MutexGuard};
use std::task::Poll;

use serde_json::{Value, json};

use super::*;
use crate::application::ports::{ApiResponse, CacheEntry};
use crate::application::testing::{FakeRandomSource, SignedIn, error, response, time};
use crate::application::usecases::accept_code_of_conduct::AcceptCodeOfConduct;
use crate::application::usecases::add_conflict_note::AddConflictNote;
use crate::application::usecases::change_price::{ChangePrice, DEFAULT_REASON};
use crate::application::usecases::complete_task::CompleteTask;
use crate::application::usecases::load_my_tasks::LoadMyTasks;
use crate::application::usecases::load_reference_data::{LoadReferenceData, tests::body as reference_data};
use crate::application::usecases::load_task_detail::LoadTaskDetail;
use crate::application::usecases::save_price::{NewPriceEntry, SavePrice};
use crate::application::usecases::sign_out::SignOut;
use crate::application::usecases::sign_out_everywhere::SignOutEverywhere;
use crate::application::usecases::watch_sync_queue::{SyncOverview, WatchSyncQueue};
use crate::domain::price::PriceType;
use crate::domain::task::{TaskItemState, TaskStatus};

/// What happens to a request on its way.
#[derive(Clone, Copy, PartialEq)]
enum Weather {
    Clear,
    LostBeforeServer,
    LostAnswer,
    TooManyRequests,
    Unavailable,
}

#[derive(Default)]
struct Record {
    id: String,
    version: i64,
    price: i64,
    status: String,
    photo_uploads: u32,
    note: Option<String>,
    reason: Option<String>,
    body: Value,
}

/// Stores like `api-mobile`: one entry per `local_id`, whatever happens to the answers.
#[derive(Default)]
struct World {
    records: HashMap<String, Record>,
    batches: Vec<usize>,
    log: Vec<String>,
    weather: Vec<Weather>,
    /// Commodities another officer has a different price for.
    disputed: Vec<String>,
    needs_acceptance: bool,
    valid_version: String,
    photo_error: Option<(u16, &'static str)>,
    item_error: Option<(i64, &'static str)>,
    skipped_tasks: Vec<Value>,
}

struct Officer {
    env: SignedIn,
    world: Arc<StdMutex<World>>,
    sync: SyncNow,
}

fn lock(world: &Arc<StdMutex<World>>) -> MutexGuard<'_, World> {
    world.lock().unwrap()
}

impl World {
    fn details(&self, id: &str) -> Value {
        let (local_id, record) = self.records.iter().find(|(_, record)| record.id == id).unwrap();
        let is_conflict = record.status == "KONFLIK";
        json!({
            "id": record.id, "local_id": local_id, "status": record.status, "versi": record.version,
            "harga": record.price, "ada_foto": record.photo_uploads > 0, "dalam_geofence": true,
            "dicatat_pada": time(30), "satuan": "kg", "tipe": "ECERAN",
            "pasar": {"id": "BNA-PNY", "nama": "Pasar Peunayong"},
            "komoditas": {"id": "CBM-KRT", "nama": "Cabai Merah Keriting"},
            "pembanding": is_conflict.then(|| json!({"harga": 38_000, "dicatat_pada": time(5)})),
        })
    }

    fn store(&mut self, item: &Value) -> Value {
        let local_id = item["local_id"].as_str().unwrap().to_owned();
        let failure = |status: i64, code: &str| {
            json!({"local_id": local_id, "duplikat": false, "status_http": status, "harga_id": null, "versi": null,
                   "status": null, "error": {"code": code, "message": "m", "details": {}, "request_id": "r"}})
        };
        if let Some((status, code)) = self.item_error {
            return failure(status, code);
        }
        if let Some(known) = self.records.get(&local_id) {
            if known.body != *item {
                return failure(422, "KUNCI_DIPAKAI_ULANG");
            }
            return json!({"local_id": local_id, "duplikat": true, "status_http": 200, "harga_id": known.id,
                          "versi": known.version, "status": known.status, "error": null});
        }
        if self.needs_acceptance {
            return failure(422, "KODE_ETIK_BELUM");
        }
        let id = format!("h{}", self.records.len() + 1);
        let is_disputed = self.disputed.iter().any(|id| item["komoditas_id"] == **id);
        let status = if is_disputed { "KONFLIK" } else { "DIAJUKAN" };
        let record = Record {
            id: id.clone(),
            version: 1,
            price: item["harga"].as_i64().unwrap(),
            status: status.into(),
            body: item.clone(),
            ..Default::default()
        };
        self.records.insert(local_id.clone(), record);
        let mut result = json!({"local_id": local_id, "duplikat": false, "status_http": 201, "harga_id": id,
                                "versi": 1, "status": status, "error": null});
        if is_disputed {
            result["status_http"] = 409.into();
            let details = json!({"harga_id": id, "versi": 1, "median_7_hari": 39_500, "selisih_persen": 10.5,
                                 "pembanding": {"harga": 38_000, "dicatat_pada": time(5)}});
            result["error"] =
                json!({"code": "HARGA_KONFLIK", "message": "m", "details": details, "request_id": "r"});
        }
        result
    }

    fn handle(&mut self, request: &ApiRequest) -> ApiResponse {
        let body: Value = request
            .json
            .as_ref()
            .map_or(Value::Null, |json| serde_json::from_slice(json).unwrap());
        let ok = |data: Value| ApiResponse {
            server_time: Some(time(31)),
            ..response(200, &json!({ "data": data }))
        };
        let parts: Vec<&str> = request.path.split('/').skip(2).collect();
        self.log.push(format!("{:?} {}", request.method, parts.join("/")));
        match parts[..] {
            ["lapangan", "kode-etik"] => ok(json!({
                "versi": self.valid_version, "judul": "Kode etik", "poin": [], "disetujui_pada": null,
            })),
            ["lapangan", "kode-etik", "setuju"] => {
                if body["versi"] != *self.valid_version {
                    return error(422, "KODE_ETIK_VERSI_LAMA");
                }
                self.needs_acceptance = false;
                ok(json!({"versi": self.valid_version, "disetujui_pada": time(1)}))
            }
            ["lapangan", "sync", "batch"] => {
                let items = body["items"].as_array().unwrap();
                assert!(items.len() <= 50 && request.json.as_ref().unwrap().len() <= 256 * 1024);
                assert!(items.is_sorted_by_key(|item| item["dicatat_pada"].as_str().unwrap()));
                self.batches.push(items.len());
                let results: Vec<Value> = items.iter().map(|item| self.store(item)).collect();
                ok(json!({ "hasil": results }))
            }
            ["lapangan", "sync", "cek"] => {
                let (mut known, mut unknown) = (Vec::new(), Vec::new());
                for id in body["local_ids"].as_array().unwrap() {
                    match self.records.get(id.as_str().unwrap()) {
                        Some(record) => known.push(json!({
                            "local_id": id, "harga_id": record.id, "versi": record.version,
                            "status": record.status, "foto_ada": record.photo_uploads > 0,
                        })),
                        None => unknown.push(id.clone()),
                    }
                }
                ok(json!({"diterima": known, "belum": unknown}))
            }
            ["auth", "logout-all"] => ok(json!({})),
            ["harga", id] => ok(self.details(id)),
            ["lapangan", "harga", id] => {
                let details = self.details(id);
                let record = self.records.values_mut().find(|record| record.id == id).unwrap();
                if ["DIVALIDASI", "DIPUBLIKASI", "DITOLAK"].contains(&record.status.as_str()) {
                    return error(409, "ENTRI_TERKUNCI");
                }
                let (price, reason) = (body["harga"].as_i64().unwrap(), body["alasan"].as_str().unwrap());
                let is_repeated = record.price == price && record.reason.as_deref() == Some(reason);
                let version = i64::from(request.entry_version.unwrap());
                if !(version == record.version || (is_repeated && version + 1 == record.version)) {
                    return error(409, "VERSI_BERUBAH");
                }
                if version == record.version {
                    record.version += 1;
                    (record.price, record.reason) = (price, Some(reason.to_owned()));
                    record.status = "DIAJUKAN".into();
                }
                ok(changed(&details, record))
            }
            ["lapangan", "harga", id, "catatan"] => {
                let details = self.details(id);
                let record = self.records.values_mut().find(|record| record.id == id).unwrap();
                let note = body["catatan"].as_str().unwrap();
                if record.status != "KONFLIK" && record.note.as_deref() != Some(note) {
                    return error(409, "BUKAN_KONFLIK");
                }
                record.note = Some(note.to_owned());
                record.status = "DIAJUKAN".into();
                ok(changed(&details, record))
            }
            ["lapangan", "harga", id, "foto"] => {
                if let Some((status, code)) = self.photo_error {
                    return error(status, code);
                }
                assert!(request.photo.is_some());
                let (local_id, record) = self
                    .records
                    .iter_mut()
                    .find(|(_, record)| record.id == id)
                    .unwrap();
                assert_eq!(
                    request.idempotency_key.as_ref(),
                    Some(&format!("{local_id}:foto"))
                );
                record.photo_uploads += 1;
                ok(json!({"foto_url": "", "foto_thumb_url": "", "mime": "image/jpeg", "ukuran_byte": 1}))
            }
            ["lapangan", "tugas", "bulk"] => {
                ok(json!({"diperbarui": body["tugas_ids"], "dilewati": self.skipped_tasks}))
            }
            _ => panic!("unexpected request {request:?}"),
        }
    }
}

fn changed(details: &Value, record: &Record) -> Value {
    let mut answer = details.clone();
    answer["harga"] = record.price.into();
    answer["versi"] = record.version.into();
    answer["status"] = record.status.clone().into();
    answer["diterima_pada"] = json!(time(31));
    answer
}

const BY_HAND: SyncRequest = SyncRequest {
    trigger: SyncTrigger::Manual,
    is_on_wifi: true,
    time_limit: None,
    photo_of: None,
};

impl Officer {
    fn new() -> Self {
        let world = Arc::new(StdMutex::new(World {
            valid_version: "v1.0".into(),
            ..Default::default()
        }));
        let shared = world.clone();
        let env = SignedIn::with_server(move |request| {
            let mut world = lock(&shared);
            let weather = world.weather.pop().unwrap_or(Weather::Clear);
            match weather {
                Weather::LostBeforeServer => return Err(ErrorKind::Network),
                Weather::TooManyRequests => return Ok(error(429, "TERLALU_BANYAK_PERMINTAAN")),
                Weather::Unavailable => return Ok(error(503, "LAYANAN_TIDAK_TERSEDIA")),
                Weather::Clear | Weather::LostAnswer => {}
            }
            let answer = world.handle(request);
            if weather == Weather::LostAnswer {
                Err(ErrorKind::Timeout)
            } else {
                Ok(answer)
            }
        });
        // Hundreds of commodities, so every price is its own entry.
        let mut data = reference_data();
        let commodities = (0..200)
            .map(|n| json!({"id": format!("K{n}"), "nama": format!("Komoditas {n}"), "satuan": "kg"}));
        data["komoditas"].as_array_mut().unwrap().extend(commodities);
        let officer = Self {
            sync: Self::start(&env),
            env,
            world,
        };
        officer.cache("reference_data", &data, 1);
        officer
    }

    /// A new process: only what was stored is left.
    fn start(env: &SignedIn) -> SyncNow {
        SyncNow::new(
            env.sessions.clone(),
            env.queue.clone(),
            env.clock.clone(),
            Arc::new(FakeRandomSource),
        )
    }

    fn cache(&self, source: &str, body: &Value, minute: u32) {
        let entry = CacheEntry {
            body: body.to_string().into_bytes(),
            etag: None,
            server_time: time(minute),
        };
        self.env.storage.write_cache(source, &entry).unwrap();
    }

    fn new_price(commodity_id: &str, price: i64) -> NewPriceEntry {
        NewPriceEntry {
            market_id: "BNA-PNY".into(),
            commodity_id: commodity_id.into(),
            price_type: PriceType::Retail,
            price,
            location: None,
            task_id: None,
            photo_path: None,
            replaces: None,
        }
    }

    async fn save(&self, new: NewPriceEntry) -> Result<QueuedEntry, SdkError> {
        self.env.clock.advance(Duration::milliseconds(1));
        let save = SavePrice {
            sessions: self.env.sessions.clone(),
            queue: self.env.queue.clone(),
            clock: self.env.clock.clone(),
            reference_data: Arc::new(LoadReferenceData::new(
                self.env.sessions.clone(),
                self.env.clock.clone(),
            )),
        };
        Ok(save.execute(&self.env.vault, new).await?.entry)
    }

    async fn record(&self, commodity_id: &str, price: i64) -> QueuedEntry {
        self.save(Self::new_price(commodity_id, price)).await.unwrap()
    }

    async fn record_with_photo(&self, commodity_id: &str) -> QueuedEntry {
        let new = NewPriceEntry {
            photo_path: Some("/tmp/photo".into()),
            ..Self::new_price(commodity_id, 1_000)
        };
        self.save(new).await.unwrap()
    }

    async fn sync(&self) -> SyncSummary {
        self.sync.execute(&self.env.vault, BY_HAND).await.unwrap()
    }

    fn entry(&self, local_id: Uuid) -> QueuedEntry {
        let entries = self.env.storage.entries().unwrap();
        entries
            .into_iter()
            .find(|entry| entry.local_id == local_id)
            .unwrap()
    }

    fn change_price(&self) -> ChangePrice {
        ChangePrice {
            sessions: self.env.sessions.clone(),
            queue: self.env.queue.clone(),
        }
    }

    fn accept(&self) -> AcceptCodeOfConduct {
        AcceptCodeOfConduct {
            sessions: self.env.sessions.clone(),
            queue: self.env.queue.clone(),
            clock: self.env.clock.clone(),
        }
    }

    fn note(&self) -> AddConflictNote {
        AddConflictNote {
            sessions: self.env.sessions.clone(),
            queue: self.env.queue.clone(),
        }
    }

    fn watch(&self) -> WatchSyncQueue {
        WatchSyncQueue {
            sessions: self.env.sessions.clone(),
            queue: self.env.queue.clone(),
            clock: self.env.clock.clone(),
        }
    }

    async fn overview(&self) -> SyncOverview {
        self.watch().execute(&self.env.vault).await.unwrap()
    }

    fn log(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.world).log)
    }

    fn weather(&self, mut order: Vec<Weather>) {
        order.reverse();
        lock(&self.world).weather = order;
    }
}

/// `None` when the app died after `polls` steps.
async fn run_or_die<T>(work: impl Future<Output = T>, polls: usize) -> Option<T> {
    let mut work = pin!(work);
    let mut left = polls;
    poll_fn(|context| {
        if left == 0 {
            return Poll::Ready(None);
        }
        left -= 1;
        work.as_mut().poll(context).map(Some)
    })
    .await
}

#[tokio::test]
async fn a_lost_answer_stores_the_price_once() {
    let officer = Officer::new();
    let entry = officer.record("CBM-KRT", 68_000).await;
    // All three attempts of the round reach the server, no answer comes back.
    officer.weather(vec![Weather::LostAnswer; 3]);
    let summary = officer.sync().await;
    assert_eq!(summary.outcome, SyncOutcome::Interrupted);
    assert_eq!(officer.entry(entry.local_id).state, EntryState::Pending);
    assert_eq!(officer.sync().await.outcome, SyncOutcome::Finished);
    let world = lock(&officer.world);
    assert_eq!(world.records.len(), 1);
    assert_eq!(officer.entry(entry.local_id).state, EntryState::Done);
}

#[tokio::test]
async fn entries_left_on_their_way_are_asked_for_after_a_restart() {
    for polls in 1..40 {
        let officer = Officer::new();
        let first = officer.record("CBM-KRT", 68_000).await;
        let second = officer.record_with_photo("BRS-MED").await;
        run_or_die(officer.sync.execute(&officer.env.vault, BY_HAND), polls).await;
        let was_sending = officer.entry(first.local_id).state == EntryState::Sending;
        officer.log();
        let restarted = Officer::start(&officer.env);
        restarted.execute(&officer.env.vault, BY_HAND).await.unwrap();
        if was_sending {
            assert_eq!(officer.log()[0], "Post lapangan/sync/cek", "died after {polls}");
        }
        for id in [first.local_id, second.local_id] {
            assert_eq!(officer.entry(id).state, EntryState::Done, "died after {polls}");
        }
        assert_eq!(lock(&officer.world).records.len(), 2);
        assert_eq!(officer.env.storage.photo_names().unwrap().len(), 0);
    }
}

#[tokio::test]
async fn no_order_of_failures_loses_or_doubles_an_entry() {
    // xorshift: the same orders in every run.
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = move |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % limit
    };
    for round in 0..150 {
        let officer = Officer::new();
        let mut sync = Officer::start(&officer.env);
        let mut saved: HashMap<Uuid, i64> = HashMap::new();
        for step in 0..25 {
            let weather = (0..random(6)).map(|_| match random(6) {
                0 => Weather::LostBeforeServer,
                1 => Weather::LostAnswer,
                2 => Weather::TooManyRequests,
                3 => Weather::Unavailable,
                _ => Weather::Clear,
            });
            officer.weather(weather.collect());
            // One in four prices replaces an earlier one, also while that is half-way.
            let commodity = format!("K{}", random(12));
            let price = 1_000 + step;
            let new = NewPriceEntry {
                photo_path: (random(2) == 0).then(|| "/tmp/photo".into()),
                ..Officer::new_price(&commodity, price)
            };
            saved.insert(officer.save(new).await.unwrap().local_id, price);
            let polls = if random(3) == 0 {
                random(30) as usize
            } else {
                usize::MAX
            };
            if run_or_die(sync.execute(&officer.env.vault, BY_HAND), polls)
                .await
                .is_none()
            {
                sync = Officer::start(&officer.env);
            }
            for entry in officer.env.storage.entries().unwrap() {
                assert_ne!(entry.state, EntryState::Rejected, "round {round}, step {step}");
            }
        }
        officer.weather(vec![]);
        for _ in 0..3 {
            sync.execute(&officer.env.vault, BY_HAND).await.unwrap();
        }
        let world = lock(&officer.world);
        assert_eq!(world.records.len(), saved.len(), "round {round}");
        for (local_id, price) in saved {
            let entry = officer.entry(local_id);
            assert_eq!(world.records[&local_id.to_string()].price, price, "round {round}");
            assert_eq!(
                (entry.state, entry.current_price().rupiah()),
                (EntryState::Done, price)
            );
        }
        assert_eq!(officer.env.storage.photo_names().unwrap().len(), 0);
    }
}

#[tokio::test]
async fn a_hundred_interruptions_are_not_a_refusal() {
    let officer = Officer::new();
    let entry = officer.record("CBM-KRT", 68_000).await;
    for _ in 0..100 {
        officer.weather(vec![Weather::LostBeforeServer; 3]);
        assert_eq!(officer.sync().await.outcome, SyncOutcome::Interrupted);
        assert_eq!(officer.entry(entry.local_id).state, EntryState::Pending);
    }
    officer.sync().await;
    assert_eq!(officer.entry(entry.local_id).state, EntryState::Done);
}

#[tokio::test]
async fn a_photo_that_fails_never_touches_its_price() {
    let officer = Officer::new();
    let entry = officer.record_with_photo("CBM-KRT").await;
    lock(&officer.world).photo_error = Some((503, "LAYANAN_TIDAK_TERSEDIA"));
    for _ in 0..3 {
        officer.sync().await;
        assert_eq!(officer.entry(entry.local_id).state, EntryState::PhotoPending);
    }
    lock(&officer.world).photo_error = Some((422, "FOTO_RUSAK"));
    let summary = officer.sync().await;
    assert_eq!(summary.notices.len(), 1);
    let refused = officer.entry(entry.local_id);
    assert_eq!(
        (refused.state, refused.photo_state),
        (EntryState::PhotoPending, PhotoState::Failed)
    );
    // Not tried again until there is a new photo, and the price went out once.
    officer.log();
    officer.sync().await;
    assert_eq!(officer.log(), Vec::<String>::new());
    assert_eq!(lock(&officer.world).batches, [1]);
    lock(&officer.world).photo_error = None;
    officer.record_with_photo("CBM-KRT").await;
    officer.sync().await;
    assert_eq!(officer.entry(entry.local_id).state, EntryState::Done);
    assert_eq!(officer.env.storage.photo_names().unwrap().len(), 0);
}

#[tokio::test]
async fn a_new_code_of_conduct_pauses_the_queue_and_loses_nothing() {
    let officer = Officer::new();
    let entries = [
        officer.record("CBM-KRT", 1).await,
        officer.record("BRS-MED", 2).await,
    ];
    {
        let mut world = lock(&officer.world);
        (world.needs_acceptance, world.valid_version) = (true, "v2.0".into());
    }
    officer.sync().await;
    assert!(officer.overview().await.is_acceptance_required);
    for entry in &entries {
        assert_eq!(officer.entry(entry.local_id).state, EntryState::Pending);
    }
    // Without an acceptance no price is sent or recorded.
    officer.log();
    officer.sync().await;
    assert_eq!(officer.log(), Vec::<String>::new());
    let refused = officer.save(Officer::new_price("K1", 3)).await.unwrap_err();
    assert_eq!(refused.code(), Some("KODE_ETIK_BELUM"));

    // An old version shows the new one, which is then accepted before the prices go out.
    officer
        .accept()
        .execute(&officer.env.vault, "v1.0")
        .await
        .unwrap();
    officer.sync().await;
    assert!(officer.overview().await.is_acceptance_required);
    officer
        .accept()
        .execute(&officer.env.vault, "v2.0")
        .await
        .unwrap();
    officer.record("K1", 3).await;
    officer.log();
    assert_eq!(officer.sync().await.sent_prices, 3);
    assert_eq!(
        officer.log(),
        ["Post lapangan/kode-etik/setuju", "Post lapangan/sync/batch"]
    );
}

#[tokio::test]
async fn a_hundred_and_twenty_entries_take_three_batches_and_none_twice() {
    let officer = Officer::new();
    for n in 0..120 {
        officer.record(&format!("K{n}"), 1_000).await;
    }
    officer.weather([vec![Weather::Clear], vec![Weather::Unavailable; 3]].concat());
    let summary = officer.sync().await;
    assert_eq!(
        (summary.outcome, summary.sent_prices),
        (SyncOutcome::Interrupted, 50)
    );
    assert_eq!(officer.overview().await.unsent_count, 70);
    assert_eq!(officer.sync().await.sent_prices, 70);
    assert_eq!(lock(&officer.world).batches, [50, 50, 20]);
}

#[tokio::test]
async fn photos_wait_for_wifi_while_prices_go() {
    let officer = Officer::new();
    let entry = officer.record_with_photo("CBM-KRT").await;
    let watch = officer.watch();
    watch
        .set_photos_need_wifi(&officer.env.vault, true)
        .await
        .unwrap();
    let on_mobile_data = SyncRequest {
        is_on_wifi: false,
        ..BY_HAND
    };
    officer
        .sync
        .execute(&officer.env.vault, on_mobile_data)
        .await
        .unwrap();
    let held = officer.entry(entry.local_id);
    assert_eq!(
        (held.state, held.photo_state),
        (EntryState::PhotoPending, PhotoState::WaitingForWifi)
    );
    assert_eq!(officer.overview().await.unsent_count, 1);
    assert_eq!(officer.sync().await.sent_photos, 1);
    assert_eq!(officer.entry(entry.local_id).state, EntryState::Done);
}

#[tokio::test]
async fn two_callers_share_one_round() {
    let officer = Officer::new();
    officer.record("CBM-KRT", 68_000).await;
    let (first, second) = tokio::join!(officer.sync(), officer.sync());
    assert_eq!((first.sent_prices, &first), (1, &second));
    assert_eq!(lock(&officer.world).batches, [1]);
}

#[tokio::test]
async fn pauses_double_and_the_server_has_the_last_word() {
    let officer = Officer::new();
    officer.record("CBM-KRT", 68_000).await;
    let automatic = SyncRequest {
        trigger: SyncTrigger::Automatic,
        ..BY_HAND
    };
    let vault = &officer.env.vault;
    let mut pauses = Vec::new();
    for _ in 0..9 {
        officer.weather(vec![Weather::LostBeforeServer; 3]);
        let pause = officer
            .sync
            .execute(vault, automatic)
            .await
            .unwrap()
            .retry_after
            .unwrap();
        pauses.push((pause.num_milliseconds() + 1) * 2 / 3000);
        assert_eq!(
            officer.sync.execute(vault, automatic).await.unwrap().outcome,
            SyncOutcome::Skipped
        );
        officer.env.clock.advance(pause);
    }
    // The fake spreads each pause by its full half.
    assert_eq!(pauses, [2, 4, 8, 16, 32, 64, 128, 256, 300]);
    officer.weather(vec![Weather::LostBeforeServer; 3]);
    let restored = SyncRequest {
        trigger: SyncTrigger::SignalRestored,
        ..BY_HAND
    };
    let pause = officer
        .sync
        .execute(vault, restored)
        .await
        .unwrap()
        .retry_after
        .unwrap();
    assert_eq!(pause.num_seconds(), 2);
    assert_eq!(officer.sync().await.outcome, SyncOutcome::Finished);
}

#[tokio::test]
async fn without_automatic_sync_only_the_button_sends() {
    let officer = Officer::new();
    officer.record("CBM-KRT", 68_000).await;
    let watch = officer.watch();
    watch.set_automatic(&officer.env.vault, false).await.unwrap();
    for trigger in [
        SyncTrigger::Automatic,
        SyncTrigger::SignalRestored,
        SyncTrigger::Background,
    ] {
        let request = SyncRequest { trigger, ..BY_HAND };
        let summary = officer.sync.execute(&officer.env.vault, request).await.unwrap();
        assert_eq!(summary.outcome, SyncOutcome::Skipped);
    }
    assert_eq!(officer.log(), Vec::<String>::new());
    assert_eq!(officer.sync().await.sent_prices, 1);
}

#[tokio::test]
async fn a_background_task_stops_between_two_requests() {
    let officer = Officer::new();
    officer.record("CBM-KRT", 68_000).await;
    let request = SyncRequest {
        trigger: SyncTrigger::Background,
        time_limit: Some(Duration::zero()),
        ..BY_HAND
    };
    let summary = officer.sync.execute(&officer.env.vault, request).await.unwrap();
    assert_eq!((summary.outcome, summary.error), (SyncOutcome::Interrupted, None));
    assert_eq!(officer.overview().await.unsent_count, 1);
}

#[tokio::test]
async fn a_refused_price_waits_for_the_officer_and_is_recorded_anew() {
    let officer = Officer::new();
    let refused = officer.record("CBM-KRT", 68_000).await;
    lock(&officer.world).item_error = Some((422, "KUNCI_DIPAKAI_ULANG"));
    officer.sync().await;
    let entry = officer.entry(refused.local_id);
    assert_eq!(entry.state, EntryState::Rejected);
    assert_eq!(entry.problem.unwrap().code, "KUNCI_DIPAKAI_ULANG");
    lock(&officer.world).item_error = None;
    officer.log();
    officer.sync().await;
    assert_eq!(officer.log(), Vec::<String>::new());
    let again = officer.record("CBM-KRT", 68_000).await;
    assert_ne!(again.local_id, refused.local_id);
    assert_eq!(officer.env.storage.entries().unwrap().len(), 1);
    assert_eq!(officer.sync().await.sent_prices, 1);
}

#[tokio::test]
async fn giving_up_the_queue_empties_only_that_queue() {
    let officer = Officer::new();
    officer.record_with_photo("CBM-KRT").await;
    officer
        .accept()
        .execute(&officer.env.vault, "v1.0")
        .await
        .unwrap();
    let sign_out = SignOut {
        sessions: officer.env.sessions.clone(),
        queue: officer.env.queue.clone(),
    };
    let vault = &officer.env.vault;
    sign_out.execute(vault, true).await.unwrap();
    let storage = &officer.env.storage;
    assert!(storage.entries().unwrap().is_empty() && storage.jobs().unwrap().is_empty());
    assert!(storage.photo_names().unwrap().is_empty());
    assert!(storage.read_cache("reference_data").unwrap().is_some());
    // Signed out, so nothing can be sent for that account any more.
    assert!(officer.sync.execute(vault, BY_HAND).await.is_err());
}

#[tokio::test]
async fn giving_up_the_queue_on_every_device_needs_the_server_first() {
    let officer = Officer::new();
    officer.record_with_photo("CBM-KRT").await;
    let everywhere = SignOutEverywhere {
        sessions: officer.env.sessions.clone(),
        queue: officer.env.queue.clone(),
    };
    lock(&officer.world).weather = vec![Weather::LostBeforeServer; 20];
    assert!(everywhere.execute(&officer.env.vault, true).await.is_err());
    assert_eq!(officer.env.storage.entries().unwrap().len(), 1);
    lock(&officer.world).weather.clear();
    everywhere.execute(&officer.env.vault, true).await.unwrap();
    assert!(officer.env.storage.entries().unwrap().is_empty());
    assert!(officer.env.storage.photo_names().unwrap().is_empty());
}

#[tokio::test]
async fn signing_out_or_an_ended_session_keeps_the_queue() {
    let officer = Officer::new();
    officer.record("CBM-KRT", 68_000).await;
    let sign_out = SignOut {
        sessions: officer.env.sessions.clone(),
        queue: officer.env.queue.clone(),
    };
    sign_out.execute(&officer.env.vault, false).await.unwrap();
    assert_eq!(officer.env.storage.entries().unwrap().len(), 1);
}

// Conflicts and changes.

#[tokio::test]
async fn a_conflict_shows_the_other_price_and_is_solved_with_a_note() {
    let officer = Officer::new();
    lock(&officer.world).disputed = vec!["CBM-KRT".into()];
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    officer.sync().await;
    let conflict = officer.entry(id).conflict.unwrap();
    assert_eq!(
        (conflict.comparison.unwrap().price, conflict.median),
        (38_000, Some(39_500))
    );
    assert_eq!(officer.overview().await.conflict_count, 1);
    officer
        .note()
        .execute(&officer.env.vault, id, "stok baru")
        .await
        .unwrap();
    // Decided without a signal: sent in the next round, once, also when the answer is lost.
    officer.weather(vec![Weather::LostAnswer; 3]);
    officer.sync().await;
    officer.sync().await;
    let entry = officer.entry(id);
    assert_eq!((entry.state, entry.conflict), (EntryState::Done, None));
    let world = lock(&officer.world);
    let record = &world.records[&id.to_string()];
    assert_eq!((record.note.as_deref(), record.version), (Some("stok baru"), 1));
}

#[tokio::test]
async fn a_conflict_learnt_after_a_restart_is_described_too() {
    let officer = Officer::new();
    lock(&officer.world).disputed = vec!["CBM-KRT".into()];
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    officer.weather(vec![Weather::LostAnswer; 3]);
    officer.sync().await;
    officer
        .env
        .queue
        .edit(&*officer.env.storage, |edit| {
            edit.change(id, |entry| entry.state = EntryState::Sending);
            Ok(())
        })
        .unwrap();
    officer.sync().await;
    let entry = officer.entry(id);
    assert_eq!(entry.state, EntryState::Conflict);
    assert_eq!(entry.conflict.unwrap().comparison.unwrap().price, 38_000);
}

#[tokio::test]
async fn three_changes_without_a_signal_are_one_request() {
    let officer = Officer::new();
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    officer.sync().await;
    officer.log();
    for price in [43_000, 44_000, 45_000] {
        assert_eq!(officer.record("CBM-KRT", price).await.local_id, id);
    }
    // The answer is lost and the change repeated: still one new version.
    officer.weather(vec![Weather::LostAnswer]);
    officer.sync().await;
    assert_eq!(officer.log(), vec!["Patch lapangan/harga/h1"; 2]);
    let world = lock(&officer.world);
    let record = &world.records[&id.to_string()];
    assert_eq!((record.version, record.price), (2, 45_000));
    assert_eq!(record.reason.as_deref(), Some(DEFAULT_REASON));
}

#[tokio::test]
async fn a_price_that_never_left_changes_without_a_request() {
    let officer = Officer::new();
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    assert_eq!(officer.record("CBM-KRT", 43_000).await.local_id, id);
    officer.sync().await;
    assert_eq!(officer.log(), ["Post lapangan/sync/batch"]);
    assert_eq!(lock(&officer.world).records[&id.to_string()].price, 43_000);
}

#[tokio::test]
async fn a_changed_version_asks_again_instead_of_overwriting() {
    let officer = Officer::new();
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    officer.sync().await;
    officer.record("CBM-KRT", 45_000).await;
    {
        let mut world = lock(&officer.world);
        let record = world.records.get_mut(&id.to_string()).unwrap();
        (record.version, record.price, record.status) = (5, 41_000, "DRAF".into());
    }
    let summary = officer.sync().await;
    assert_eq!(summary.notices.len(), 1);
    let entry = officer.entry(id);
    assert_eq!(
        (entry.state, entry.price.rupiah(), entry.resolution),
        (EntryState::Conflict, 41_000, None)
    );
    // Only a new decision is sent, on top of the version that was shown.
    assert!(
        officer
            .note()
            .execute(&officer.env.vault, id, "tetap")
            .await
            .is_err()
    );
    let price = PriceAmount::new(45_000).unwrap();
    let change = officer.change_price();
    change
        .execute(&officer.env.vault, id, price, "salah ketik")
        .await
        .unwrap();
    officer.sync().await;
    assert_eq!(officer.entry(id).state, EntryState::Done);
    assert_eq!(lock(&officer.world).records[&id.to_string()].version, 6);
}

#[tokio::test]
async fn a_decision_of_the_validator_ends_the_change_with_an_explanation() {
    let officer = Officer::new();
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    officer.sync().await;
    officer.record("CBM-KRT", 45_000).await;
    let validate = |status: &str| {
        lock(&officer.world)
            .records
            .get_mut(&id.to_string())
            .unwrap()
            .status = status.into();
    };
    validate("DIVALIDASI");
    let summary = officer.sync().await;
    assert!(summary.notices[0].contains("sudah divalidasi"));
    let entry = officer.entry(id);
    assert_eq!(
        (entry.state, entry.price.rupiah(), entry.server.unwrap().status),
        (EntryState::Done, 42_000, ServerStatus::Validated)
    );
    let refused = officer
        .save(Officer::new_price("CBM-KRT", 45_000))
        .await
        .unwrap_err();
    assert_eq!(refused.code(), Some("ENTRI_TERKUNCI"));

    // One refused by the validator is recorded as a new entry.
    validate("DITOLAK");
    officer
        .env
        .queue
        .edit(&*officer.env.storage, |edit| {
            edit.change(id, |entry| {
                entry.server.as_mut().unwrap().status = ServerStatus::Rejected;
            });
            Ok(())
        })
        .unwrap();
    assert_ne!(officer.record("CBM-KRT", 45_000).await.local_id, id);
}

#[tokio::test]
async fn an_entry_from_another_phone_can_be_changed() {
    let officer = Officer::new();
    let id = officer.record("CBM-KRT", 42_000).await.local_id;
    officer.sync().await;
    let storage = &officer.env.storage;
    officer
        .env
        .queue
        .edit(&**storage, |edit| {
            edit.remove(id);
            Ok(())
        })
        .unwrap();
    let change = officer.change_price();
    let vault = &officer.env.vault;
    let opened = change.open(vault, "h1").await.unwrap();
    assert_eq!((opened.local_id, opened.price.rupiah()), (id, 42_000));
    let price = PriceAmount::new(40_000).unwrap();
    change.execute(vault, id, price, "salah ketik").await.unwrap();
    officer.sync().await;
    assert_eq!(lock(&officer.world).records[&id.to_string()].price, 40_000);
}

// Saving.

#[tokio::test]
async fn a_full_phone_leaves_nothing_half_done() {
    let officer = Officer::new();
    officer.env.storage.fill_up();
    let new = NewPriceEntry {
        photo_path: Some("/tmp/photo".into()),
        ..Officer::new_price("CBM-KRT", 1_000)
    };
    assert_eq!(officer.save(new).await.unwrap_err().kind, ErrorKind::StorageFull);
    assert!(officer.env.storage.entries().unwrap().is_empty());
    assert!(officer.env.storage.photo_names().unwrap().is_empty());
}

#[tokio::test]
async fn saving_twice_is_one_entry_and_orphan_photos_are_removed() {
    let officer = Officer::new();
    officer.record_with_photo("CBM-KRT").await;
    officer.record_with_photo("CBM-KRT").await;
    let storage = &officer.env.storage;
    assert_eq!(storage.entries().unwrap().len(), 1);
    assert_eq!(storage.photo_names().unwrap().len(), 1);
    storage.add_photo("orphan.jpg");
    officer.env.queue.remove_orphan_photos(&**storage).unwrap();
    assert_eq!(
        storage.photo_names().unwrap(),
        [storage.entries().unwrap()[0].photo_file.clone().unwrap()]
    );
}

#[tokio::test]
async fn a_phone_that_runs_ahead_is_warned_about() {
    let officer = Officer::new();
    let save = SavePrice {
        sessions: officer.env.sessions.clone(),
        queue: officer.env.queue.clone(),
        clock: officer.env.clock.clone(),
        reference_data: Arc::new(LoadReferenceData::new(
            officer.env.sessions.clone(),
            officer.env.clock.clone(),
        )),
    };
    let new = Officer::new_price("CBM-KRT", 1_000);
    let vault = &officer.env.vault;
    assert!(!save.execute(vault, new.clone()).await.unwrap().is_clock_ahead);
    // The server of these tests always answers at minute 31.
    for (minutes, is_ahead) in [(5, false), (3, true)] {
        officer.env.clock.advance(Duration::minutes(minutes));
        officer.record("BRS-MED", minutes).await;
        officer.sync().await;
        assert_eq!(
            save.execute(vault, new.clone()).await.unwrap().is_clock_ahead,
            is_ahead
        );
    }
}

// Tasks.

fn task(count: i32) -> Value {
    json!({
        "id": "T1", "judul": "Harga eceran", "kode": null, "jumlah_selesai": count, "target": 2, "status": "BELUM",
        "pasar": {"id": "BNA-PNY", "nama": "Pasar Peunayong"}, "tenggat": time(40), "tipe_pencatatan": "ECERAN",
    })
}

fn checklist(entry_id: Option<&str>, status: Option<&str>) -> Value {
    let mut detail = task(i32::from(entry_id.is_some()));
    detail["rincian_komoditas"] = json!([
        {"komoditas_id": "CBM-KRT", "nama": "Cabai", "satuan": "kg", "terisi": entry_id.is_some(),
         "harga_id": entry_id, "status_harga": status},
        {"komoditas_id": "BRS-MED", "nama": "Beras", "satuan": "kg", "terisi": false, "harga_id": null, "status_harga": null},
    ]);
    detail
}

impl Officer {
    async fn record_for_task(&self, commodity_id: &str) -> QueuedEntry {
        let new = NewPriceEntry {
            task_id: Some("T1".into()),
            ..Self::new_price(commodity_id, 1_000)
        };
        self.save(new).await.unwrap()
    }

    async fn progress(&self) -> (u32, TaskStatus) {
        let load = LoadMyTasks {
            sessions: self.env.sessions.clone(),
            clock: self.env.clock.clone(),
        };
        let tasks = load.cached(&self.env.vault).await.unwrap().unwrap().value;
        (tasks[0].progress.completed_count, tasks[0].status)
    }

    async fn items(&self) -> Vec<TaskItemState> {
        let load = LoadTaskDetail {
            sessions: self.env.sessions.clone(),
            queue: self.env.queue.clone(),
            clock: self.env.clock.clone(),
        };
        let detail = load.cached(&self.env.vault, "T1").await.unwrap().unwrap().value;
        detail.items.iter().map(|item| item.state).collect()
    }
}

#[tokio::test]
async fn offline_prices_count_once_before_and_after_sending() {
    for has_checklist in [false, true] {
        let officer = Officer::new();
        officer.cache("tasks", &json!([task(0)]), 10);
        if has_checklist {
            officer.cache("task.T1", &checklist(None, None), 10);
        }
        assert_eq!(officer.progress().await, (0, TaskStatus::NotStarted));
        officer.record_for_task("CBM-KRT").await;
        officer.record_for_task("CBM-KRT").await;
        assert_eq!(officer.progress().await, (1, TaskStatus::InProgress));
        // Sent, but the list is still the old one.
        officer.sync().await;
        assert_eq!(officer.progress().await.0, 1);
        // Now the server counts it itself.
        officer.cache("tasks", &json!([task(1)]), 32);
        if has_checklist {
            officer.cache("task.T1", &checklist(Some("h1"), Some("DIAJUKAN")), 32);
        }
        assert_eq!(officer.progress().await.0, 1);
    }
}

#[tokio::test]
async fn a_deadline_that_passes_without_a_signal_makes_the_task_overdue() {
    let officer = Officer::new();
    officer.cache("tasks", &json!([task(0)]), 10);
    officer.env.clock.advance(Duration::minutes(11));
    assert_eq!(officer.progress().await.1, TaskStatus::Overdue);
}

#[tokio::test]
async fn the_checklist_follows_a_price_to_the_server_and_back() {
    let officer = Officer::new();
    officer.cache("task.T1", &checklist(None, None), 10);
    officer.record_for_task("CBM-KRT").await;
    assert_eq!(
        officer.items().await,
        [TaskItemState::OnPhone, TaskItemState::NotFilled]
    );
    officer.sync().await;
    assert_eq!(
        officer.items().await[0],
        TaskItemState::OnServer(ServerStatus::Submitted)
    );
    officer.cache("task.T1", &checklist(Some("h1"), Some("DITOLAK")), 40);
    assert_eq!(officer.items().await[0], TaskItemState::Rejected);
}

#[tokio::test]
async fn a_task_is_completed_after_its_prices_and_says_why_not() {
    let officer = Officer::new();
    officer.cache("tasks", &json!([task(0)]), 10);
    officer.cache("task.T1", &checklist(None, None), 10);
    let complete = CompleteTask {
        sessions: officer.env.sessions.clone(),
        queue: officer.env.queue.clone(),
        clock: officer.env.clock.clone(),
    };
    let vault = &officer.env.vault;
    officer.record_for_task("CBM-KRT").await;
    assert!(complete.execute(vault, "T1").await.is_err());
    officer.record_for_task("BRS-MED").await;
    complete.execute(vault, "T1").await.unwrap();
    complete.execute(vault, "T1").await.unwrap();
    assert_eq!(officer.progress().await.1, TaskStatus::Completed);
    lock(&officer.world).skipped_tasks = vec![json!({"id": "T1", "code": "BELUM_LENGKAP"})];
    let summary = officer.sync().await;
    assert_eq!(
        officer.log(),
        ["Post lapangan/sync/batch", "Post lapangan/tugas/bulk"]
    );
    assert!(summary.notices[0].starts_with("Pasar Peunayong belum selesai"));
    assert_eq!(officer.progress().await.1, TaskStatus::InProgress);

    lock(&officer.world).skipped_tasks = vec![json!({"id": "T1", "code": "SUDAH_SELESAI"})];
    complete.execute(vault, "T1").await.unwrap();
    assert_eq!(officer.sync().await.notices, Vec::<String>::new());
    assert!(officer.env.storage.jobs().unwrap().is_empty());
}

#[tokio::test]
async fn prices_of_a_task_that_moved_away_are_still_sent() {
    let officer = Officer::new();
    officer.cache("tasks", &json!([task(0)]), 10);
    let entry = officer.record_for_task("CBM-KRT").await;
    officer.cache("tasks", &json!([]), 31);
    assert_eq!(officer.overview().await.unsent_count, 1);
    officer.sync().await;
    assert_eq!(officer.entry(entry.local_id).state, EntryState::Done);
}

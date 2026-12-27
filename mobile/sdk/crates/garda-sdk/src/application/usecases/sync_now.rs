//! One round of sending, always in the same order: acceptances, forgotten answers, prices, changes, photos, tasks.

use std::collections::HashSet;
use std::num::NonZeroU64;
use std::sync::{Arc, PoisonError};

use async_lock::Mutex;
use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::application::ports::{
    ApiRequest, Clock, HttpMethod, LocalStorage, PhotoUpload, RandomSource, TimeoutPolicy, TokenVault,
};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{
    ACCEPTED_AT, ACCEPTED_VERSION, DO_PHOTOS_NEED_WIFI, IS_ACCEPTANCE_REQUIRED, IS_SYNC_MANUAL,
    LAST_SYNCED_AT, ON, ONLINE_SINCE, QueueEdit, REFERENCE_CHECKED_AT, SyncProgress, SyncQueue, is_on,
};
use crate::application::usecases::load_code_of_conduct::LoadCodeOfConduct;
use crate::application::usecases::save_price::is_acceptance_required;
use crate::contract::types::{
    BatchDto, CatatanReq, CekDto, CekReq, DetailDto, EntriDiubahDto, HasilItemDto, KirimHargaReq, KonflikDto,
    SelesaiDto, SelesaikanReq, SetujuReq, UbahHargaReq,
};
use crate::domain::conflict::{Comparison, Conflict, ConflictResolution};
use crate::domain::error::{ErrorKind, RecoveryAction, SdkError};
use crate::domain::price::PriceAmount;
use crate::domain::queued_entry::{JobKind, Problem, QueuedEntry, QueuedJob, ServerCopy, ServerStatus};
use crate::domain::sync_queue::{EntryState, PhotoState, QueueEvent};

const MAX_BATCH_ITEMS: usize = 50;
/// The server accepts 256 KB; the rest is room for the envelope.
const MAX_BATCH_BYTES: usize = 250 * 1024;
const MAX_CHECKED_IDS: usize = 200;
const FIRST_PAUSE: Duration = Duration::seconds(2);
const LONGEST_PAUSE: Duration = Duration::minutes(5);

/// Why a round starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncTrigger {
    /// The officer asked for it. Also works while automatic sync is off.
    Manual,
    /// After saving, at start, or when a pause is over.
    Automatic,
    /// The signal came back, so earlier failures no longer count.
    SignalRestored,
    /// A background task of the system, which has little time.
    Background,
}

#[derive(Debug, Clone, Copy)]
pub struct SyncRequest {
    pub trigger: SyncTrigger,
    pub is_on_wifi: bool,
    /// Time the system allows. The round stops between two requests.
    pub time_limit: Option<Duration>,
    /// Entry whose photo the officer wants to send now: also over mobile data, and also when it was refused before.
    pub photo_of: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncOutcome {
    Finished,
    /// Stopped by an error or the time limit; the rest stays in the queue.
    Interrupted,
    /// Automatic sync is off, or a pause is not over yet.
    Skipped,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SyncSummary {
    pub outcome: SyncOutcome,
    pub sent_prices: u32,
    pub sent_photos: u32,
    pub error: Option<SdkError>,
    /// When the next automatic round makes sense.
    pub retry_after: Option<Duration>,
    /// What the officer should know, e.g. a change that came too late.
    pub notices: Vec<String>,
}

impl SyncSummary {
    fn new(outcome: SyncOutcome) -> Self {
        Self {
            outcome,
            sent_prices: 0,
            sent_photos: 0,
            error: None,
            retry_after: None,
            notices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Pause {
    failures: u32,
    until: Option<DateTime<Utc>>,
    /// The server named the time, so not even the button is faster.
    is_from_server: bool,
}

pub struct SyncNow {
    sessions: Arc<SessionManager>,
    queue: Arc<SyncQueue>,
    clock: Arc<dyn Clock>,
    random: Arc<dyn RandomSource>,
    /// Held during a round, so there is never more than one. Holds what the last one achieved, and for whom.
    runner: Mutex<Option<(Uuid, SyncSummary)>>,
    pause: std::sync::Mutex<Pause>,
}

impl std::fmt::Debug for SyncNow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncNow")
    }
}

/// Why a round ends early.
enum Halt {
    Failed(SdkError),
    TimeIsUp,
}

impl From<SdkError> for Halt {
    fn from(error: SdkError) -> Self {
        Self::Failed(error)
    }
}

/// The server judged this one item. Everything else says something about the connection, the session or the server.
fn is_verdict(error: &SdkError) -> bool {
    matches!(
        error.kind,
        ErrorKind::Server {
            status: 400 | 404 | 409 | 413 | 415 | 422,
            ..
        }
    )
}

fn problem(error: &SdkError) -> Problem {
    Problem {
        code: error.code().unwrap_or_default().to_owned(),
        message: error.message.clone(),
    }
}

fn to_item(entry: &QueuedEntry) -> KirimHargaReq {
    let location = entry.location;
    KirimHargaReq {
        ada_foto: Some(entry.is_photo_announced),
        akurasi_m: location.map(|location| location.accuracy_meters),
        dicatat_pada: entry.recorded_at,
        harga: NonZeroU64::new(entry.price.rupiah().unsigned_abs()).unwrap_or(NonZeroU64::MIN),
        komoditas_id: entry.commodity_id.clone(),
        lat: location.map(|location| location.latitude),
        lng: location.map(|location| location.longitude),
        local_id: entry.local_id.to_string(),
        pasar_id: entry.market_id.clone(),
        sumber_lokasi: location.map(|location| location.source.contract_name().to_owned()),
        tipe: entry.price_type.contract_name().to_owned(),
        tugas_id: entry.task_id.clone(),
    }
}

/// Moves an entry whose price is now on the server. A change made in the meantime is the next thing to send.
fn mark_stored(entry: &mut QueuedEntry, server: ServerCopy, conflict: Option<Conflict>) {
    let is_conflict = server.status == ServerStatus::Conflict;
    entry.server = Some(server);
    entry.may_be_stored = true;
    entry.problem = None;
    entry.conflict = conflict;
    entry.apply(if is_conflict {
        QueueEvent::ConflictFound
    } else {
        QueueEvent::Stored
    });
    if entry.resolution.is_some() {
        entry.apply(QueueEvent::ChangeRequested);
    }
}

fn mark_photo_stored(entry: &mut QueuedEntry) {
    if entry.apply(QueueEvent::PhotoStored) {
        entry.photo_file = None;
    }
}

impl SyncNow {
    pub fn new(
        sessions: Arc<SessionManager>,
        queue: Arc<SyncQueue>,
        clock: Arc<dyn Clock>,
        random: Arc<dyn RandomSource>,
    ) -> Self {
        Self {
            sessions,
            queue,
            clock,
            random,
            runner: Mutex::new(None),
            pause: std::sync::Mutex::default(),
        }
    }

    fn pause(&self) -> std::sync::MutexGuard<'_, Pause> {
        self.pause.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A second caller waits for the round that is running, and only starts another when something is left to send.
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        request: SyncRequest,
    ) -> Result<SyncSummary, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let storage = &*storage;
        if request.trigger == SyncTrigger::SignalRestored {
            let now = self.clock.now().to_rfc3339();
            self.queue.edit(storage, |edit| {
                edit.set_value(ONLINE_SINCE, Some(now));
                Ok(())
            })?;
        }
        if let Some(local_id) = request.photo_of {
            self.queue.edit(storage, |edit| {
                edit.change(local_id, |entry| {
                    if entry.photo_file.is_some() && entry.photo_state.is_waiting() {
                        entry.apply(QueueEvent::PhotoReplaced);
                    }
                });
                Ok(())
            })?;
        }
        if request.trigger != SyncTrigger::Manual && is_on(storage, IS_SYNC_MANUAL)? {
            return Ok(SyncSummary::new(SyncOutcome::Skipped));
        }
        let (mut last, has_waited) = match self.runner.try_lock() {
            Some(runner) => (runner, false),
            None => (self.runner.lock().await, true),
        };
        if has_waited
            && let Some((last_account, summary)) = &*last
            && *last_account == account_id
            && !(summary.outcome == SyncOutcome::Finished && has_work(storage)?)
        {
            return Ok(summary.clone());
        }
        if let Some(remaining) = self.remaining_pause(request.trigger) {
            return Ok(SyncSummary {
                retry_after: Some(remaining),
                ..SyncSummary::new(SyncOutcome::Skipped)
            });
        }
        let mut round = Round {
            sync: self,
            vault,
            account_id,
            storage,
            is_on_wifi: request.is_on_wifi,
            photo_of: request.photo_of,
            stop_at: request.time_limit.map(|limit| self.clock.now() + limit),
            tried: HashSet::new(),
            summary: SyncSummary::new(SyncOutcome::Finished),
        };
        let result = round.run().await;
        let mut summary = round.summary;
        self.queue.set_progress(SyncProgress::default());
        match result {
            Ok(()) => {
                *self.pause() = Pause::default();
                let now = self.clock.now().to_rfc3339();
                self.queue.edit(storage, |edit| {
                    edit.set_value(LAST_SYNCED_AT, Some(now));
                    Ok(())
                })?;
            }
            Err(halt) => {
                summary.outcome = SyncOutcome::Interrupted;
                if let Halt::Failed(error) = halt {
                    if error.action == RecoveryAction::Retry {
                        summary.retry_after = Some(self.extend_pause(error.retry_after_seconds));
                    }
                    summary.error = Some(error);
                }
            }
        }
        *last = Some((account_id, summary.clone()));
        Ok(summary)
    }

    fn remaining_pause(&self, trigger: SyncTrigger) -> Option<Duration> {
        let mut pause = self.pause();
        let is_reset = matches!(trigger, SyncTrigger::Manual | SyncTrigger::SignalRestored);
        if is_reset && !pause.is_from_server {
            *pause = Pause::default();
        }
        let remaining = pause.until? - self.clock.now();
        // Longer than any pause: the clock was set back.
        (remaining > Duration::zero() && (pause.is_from_server || remaining <= LONGEST_PAUSE * 2))
            .then_some(remaining)
    }

    /// 2, 4, 8 seconds and so on up to 5 minutes, plus up to half of it so many phones do not return together.
    fn extend_pause(&self, server_seconds: Option<u32>) -> Duration {
        let mut pause = self.pause();
        let doubled = FIRST_PAUSE * (1 << pause.failures.min(8));
        let own = doubled.min(LONGEST_PAUSE);
        let base = server_seconds.map_or(own, |seconds| Duration::seconds(seconds.into()));
        let spread = self
            .random
            .random_below((own.num_milliseconds() / 2).unsigned_abs());
        let length = base + Duration::milliseconds(i64::try_from(spread).unwrap_or(0));
        *pause = Pause {
            failures: pause.failures.saturating_add(1),
            until: Some(self.clock.now() + length),
            is_from_server: server_seconds.is_some(),
        };
        length
    }
}

/// Something a new round could send now.
fn has_work(storage: &dyn LocalStorage) -> Result<bool, SdkError> {
    let is_ready = |entry: &QueuedEntry| {
        matches!(entry.state, EntryState::Pending | EntryState::Sending)
            || (entry.has_photo_to_send() && entry.photo_state == PhotoState::Local)
    };
    Ok(!storage.jobs()?.is_empty() || storage.entries()?.iter().any(is_ready))
}

struct Round<'a> {
    sync: &'a SyncNow,
    vault: &'a dyn TokenVault,
    account_id: Uuid,
    storage: &'a dyn LocalStorage,
    is_on_wifi: bool,
    photo_of: Option<Uuid>,
    stop_at: Option<DateTime<Utc>>,
    /// Sent in this round already. What came back waits for the next one.
    tried: HashSet<Uuid>,
    summary: SyncSummary,
}

impl Round<'_> {
    async fn run(&mut self) -> Result<(), Halt> {
        self.send_acceptances().await?;
        self.check_unanswered().await?;
        self.send_prices().await?;
        self.send_changes().await?;
        self.describe_conflicts().await?;
        self.send_photos().await?;
        self.complete_tasks().await
    }

    fn edit<T>(&self, change: impl FnOnce(&mut QueueEdit<'_>) -> Result<T, SdkError>) -> Result<T, SdkError> {
        self.sync.queue.edit(self.storage, change)
    }

    fn change(&self, local_id: Uuid, change: impl FnOnce(&mut QueuedEntry)) -> Result<(), SdkError> {
        self.edit(|edit| {
            edit.change(local_id, change);
            Ok(())
        })
    }

    fn check_time(&self) -> Result<(), Halt> {
        match self.stop_at {
            Some(stop_at) if self.sync.clock.now() >= stop_at => Err(Halt::TimeIsUp),
            _ => Ok(()),
        }
    }

    async fn request(
        &self,
        request: ApiRequest,
    ) -> Result<crate::application::api_client::ApiPayload, SdkError> {
        // Everything the queue sends carries its own key or version, so it can always be sent again.
        let request = ApiRequest {
            is_repeatable: true,
            ..request
        };
        self.sync
            .sessions
            .request(self.vault, self.account_id, request)
            .await
    }

    fn server_time(&self, payload: &crate::application::api_client::ApiPayload) -> DateTime<Utc> {
        payload
            .server_time
            .unwrap_or_else(|| self.sync.sessions.server_now())
    }

    fn progress(&self, sent: usize, total: usize) {
        let count = |number| u32::try_from(number).unwrap_or(u32::MAX);
        self.sync.queue.set_progress(SyncProgress {
            is_running: true,
            sent: count(sent),
            total: count(total),
        });
    }

    async fn send_acceptances(&mut self) -> Result<(), Halt> {
        for job in self.storage.jobs()? {
            let JobKind::AcceptCodeOfConduct { version } = &job.kind else {
                continue;
            };
            self.check_time()?;
            let body = SetujuReq {
                versi: version.clone(),
            };
            let request = ApiRequest {
                idempotency_key: Some(job.id.to_string()),
                ..ApiRequest::new(HttpMethod::Post, "/v1/lapangan/kode-etik/setuju").with_json(&body)?
            };
            match self.request(request).await {
                Err(error) if is_verdict(&error) => {
                    // This version is no longer in force: the officer reads the new one first.
                    self.edit(|edit| {
                        edit.remove_job(job.id);
                        Ok(())
                    })?;
                    self.require_acceptance().await?;
                }
                result => {
                    result?;
                    self.edit(|edit| {
                        edit.remove_job(job.id);
                        Ok(())
                    })?;
                }
            }
        }
        Ok(())
    }

    /// The server wants the code of conduct accepted. Prices wait until then.
    async fn require_acceptance(&self) -> Result<(), Halt> {
        self.edit(|edit| {
            edit.set_value(ACCEPTED_VERSION, None);
            edit.set_value(ACCEPTED_AT, None);
            edit.set_value(IS_ACCEPTANCE_REQUIRED, Some(ON.to_owned()));
            Ok(())
        })?;
        let load = LoadCodeOfConduct {
            sessions: self.sync.sessions.clone(),
            clock: self.sync.clock.clone(),
        };
        load.execute(self.vault).await?;
        Ok(())
    }

    /// Entries that were on their way when the app died: the server says which ones it has.
    async fn check_unanswered(&mut self) -> Result<(), Halt> {
        let mut unanswered = Vec::new();
        self.edit(|edit| {
            for mut entry in edit.entries().to_vec() {
                if entry.state != EntryState::Sending {
                    continue;
                }
                if entry.server.is_some() {
                    // A change that is sent again with the same version changes nothing twice.
                    entry.apply(QueueEvent::SendInterrupted);
                    edit.put(entry);
                } else {
                    unanswered.push(entry.local_id);
                }
            }
            Ok(())
        })?;
        for ids in unanswered.chunks(MAX_CHECKED_IDS) {
            self.check_time()?;
            let body = CekReq {
                local_ids: ids.iter().map(Uuid::to_string).collect(),
            };
            let request = ApiRequest::new(HttpMethod::Post, "/v1/lapangan/sync/cek").with_json(&body)?;
            let payload = self.request(request).await?;
            let stored_at = self.server_time(&payload);
            let answer: CekDto = payload.decode()?;
            self.edit(|edit| {
                for known in answer.diterima {
                    let Ok(local_id) = known.local_id.parse() else {
                        continue;
                    };
                    edit.change(local_id, |entry| {
                        if known.foto_ada {
                            mark_photo_stored(entry);
                        }
                        let server = ServerCopy {
                            id: known.harga_id,
                            version: known.versi,
                            status: ServerStatus::from_contract(&known.status),
                            stored_at,
                        };
                        mark_stored(entry, server, None);
                    });
                }
                for local_id in answer.belum.iter().filter_map(|id| id.parse().ok()) {
                    edit.change(local_id, |entry| {
                        entry.apply(QueueEvent::NotReceived);
                        entry.is_surely_not_stored();
                    });
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn next_batch(&self, limit: usize) -> Result<Vec<QueuedEntry>, SdkError> {
        let mut batch = Vec::new();
        let mut bytes = 0;
        for entry in self.storage.entries()? {
            let is_ready = entry.state == EntryState::Pending && entry.server.is_none();
            if !is_ready || self.tried.contains(&entry.local_id) {
                continue;
            }
            bytes += serde_json::to_vec(&to_item(&entry)).map_or(0, |item| item.len() + 1);
            if batch.len() == limit || (bytes > MAX_BATCH_BYTES && !batch.is_empty()) {
                break;
            }
            batch.push(entry);
        }
        Ok(batch)
    }

    async fn send_prices(&mut self) -> Result<(), Halt> {
        let is_waiting = |entry: &QueuedEntry| entry.state == EntryState::Pending;
        let total = self
            .storage
            .entries()?
            .iter()
            .filter(|entry| is_waiting(entry))
            .count();
        let mut limit = MAX_BATCH_ITEMS;
        let mut answered = 0;
        loop {
            if is_acceptance_required(self.storage)? {
                return Ok(());
            }
            let batch = self.next_batch(limit)?;
            if batch.is_empty() {
                return Ok(());
            }
            self.check_time()?;
            self.progress(answered, total);
            let ids: Vec<Uuid> = batch.iter().map(|entry| entry.local_id).collect();
            // Written before sending: if the app dies now, the next round asks what arrived.
            let batch = self.edit(|edit| {
                let mut started = Vec::new();
                for id in &ids {
                    edit.change(*id, |entry| {
                        if entry.start_sending() {
                            started.push(entry.clone());
                        }
                    });
                }
                Ok(started)
            })?;
            if batch.is_empty() {
                continue;
            }
            match self.send_batch(&batch).await {
                Ok(()) => {
                    answered += batch.len();
                    self.tried.extend(ids);
                    self.progress(answered, total);
                }
                Err(Halt::Failed(error)) if is_verdict(&error) => {
                    // The whole batch was refused and nothing was stored. Smaller ones find the item to blame.
                    self.edit(|edit| {
                        for id in &ids {
                            edit.change(*id, |entry| {
                                let is_alone = ids.len() == 1;
                                entry.apply(if is_alone {
                                    QueueEvent::Refused
                                } else {
                                    QueueEvent::SendInterrupted
                                });
                                entry.problem = is_alone.then(|| problem(&error));
                            });
                        }
                        Ok(())
                    })?;
                    limit = (batch.len() / 2).max(1);
                }
                Err(halt) => {
                    self.edit(|edit| {
                        for id in &ids {
                            edit.change(*id, |entry| {
                                entry.apply(QueueEvent::SendInterrupted);
                            });
                        }
                        Ok(())
                    })?;
                    return Err(halt);
                }
            }
        }
    }

    async fn send_batch(&mut self, batch: &[QueuedEntry]) -> Result<(), Halt> {
        // By hand, so the list is not copied into the contract type first.
        let mut body = serde_json::Map::new();
        let items = batch.iter().map(|entry| serde_json::to_value(to_item(entry)));
        let items = items.collect::<Result<Vec<_>, _>>();
        let items = items.map_err(|_| SdkError::local(ErrorKind::Storage))?;
        body.insert("items".into(), items.into());
        if let Some(online_since) = self.storage.read_value(ONLINE_SINCE)? {
            body.insert("online_at".into(), online_since.into());
        }
        let request = ApiRequest::new(HttpMethod::Post, "/v1/lapangan/sync/batch").with_json(&body)?;
        let payload = self.request(request).await?;
        let stored_at = self.server_time(&payload);
        let answer: BatchDto = payload.decode()?;
        let mut halt = None;
        let mut needs_acceptance = false;
        let mut sent = 0;
        self.edit(|edit| {
            for (index, entry) in batch.iter().enumerate() {
                // The order is that of the request. An item without its answer counts as unanswered.
                let id = entry.local_id.to_string();
                let result = answer
                    .hasil
                    .get(index)
                    .filter(|result| result.local_id.as_ref().is_none_or(|local_id| *local_id == id));
                let Some(result) = result else { continue };
                let error = result.error.as_ref().map(|error| SdkError {
                    details: Box::new(error.details.clone().into()),
                    request_id: Some(error.request_id.clone()),
                    ..SdkError::server(u16::try_from(result.status_http).unwrap_or(500), &error.code)
                });
                needs_acceptance |= error.as_ref().and_then(SdkError::code) == Some("KODE_ETIK_BELUM");
                if error.as_ref().and_then(SdkError::code) == Some("ACUAN_TIDAK_AKTIF") {
                    edit.set_value(REFERENCE_CHECKED_AT, None);
                }
                edit.change(entry.local_id, |entry| {
                    if apply_result(entry, result, error.as_ref(), stored_at) {
                        sent += 1;
                    } else if let Some(error) = error.filter(|error| !is_verdict(error)) {
                        halt = Some(Halt::Failed(error));
                    }
                });
            }
            Ok(())
        })?;
        self.summary.sent_prices += sent;
        if needs_acceptance {
            self.require_acceptance().await?;
        }
        halt.map_or(Ok(()), Err)
    }

    async fn latest(&self, server_id: &str) -> Result<(DetailDto, DateTime<Utc>), SdkError> {
        let request = ApiRequest::new(HttpMethod::Get, format!("/v1/harga/{server_id}"));
        let payload = self.request(request).await?;
        Ok((payload.decode()?, self.server_time(&payload)))
    }

    /// Changed prices and explained conflicts. Only the last decision about each entry is sent.
    async fn send_changes(&mut self) -> Result<(), Halt> {
        let mut done: HashSet<Uuid> = HashSet::new();
        loop {
            let next = self.storage.entries()?.into_iter().find(|entry| {
                entry.state == EntryState::Pending
                    && entry.server.is_some()
                    && !done.contains(&entry.local_id)
            });
            let Some(entry) = next else { return Ok(()) };
            self.check_time()?;
            let next = entry.unanswered.clone().or(entry.resolution.clone());
            let (Some(server), Some(resolution)) = (entry.server.clone(), next) else {
                // Nothing left to change.
                self.change(entry.local_id, |entry| {
                    entry.apply(QueueEvent::SendStarted);
                    entry.apply(QueueEvent::Stored);
                })?;
                continue;
            };
            self.change(entry.local_id, |entry| {
                entry.apply(QueueEvent::SendStarted);
                entry.unanswered = Some(resolution.clone());
            })?;
            let request = match &resolution {
                ConflictResolution::ChangePrice { price, reason } => {
                    let body = UbahHargaReq {
                        alasan: reason
                            .as_str()
                            .try_into()
                            .map_err(|_| SdkError::local(ErrorKind::InvalidInput))?,
                        harga: NonZeroU64::new(price.rupiah().unsigned_abs()).unwrap_or(NonZeroU64::MIN),
                    };
                    let path = format!("/v1/lapangan/harga/{}", server.id);
                    ApiRequest {
                        entry_version: Some(server.version),
                        ..ApiRequest::new(HttpMethod::Patch, path).with_json(&body)?
                    }
                }
                ConflictResolution::Note {
                    text,
                    idempotency_key,
                } => {
                    let body = CatatanReq {
                        catatan: text
                            .as_str()
                            .try_into()
                            .map_err(|_| SdkError::local(ErrorKind::InvalidInput))?,
                    };
                    let path = format!("/v1/lapangan/harga/{}/catatan", server.id);
                    ApiRequest {
                        idempotency_key: Some(idempotency_key.to_string()),
                        ..ApiRequest::new(HttpMethod::Post, path).with_json(&body)?
                    }
                }
            };
            let result = async {
                let payload = self.request(request).await?;
                Ok((payload.decode::<EntriDiubahDto>()?, self.server_time(&payload)))
            };
            match result.await {
                Ok((changed, stored_at)) => {
                    self.change(entry.local_id, |entry| {
                        // Decided again while this was on its way: that comes next, on top of the new version.
                        entry.unanswered = None;
                        if entry.resolution.as_ref() == Some(&resolution) {
                            entry.resolution = None;
                        }
                        if let Ok(price) = PriceAmount::new(changed.harga.into()) {
                            entry.price = price;
                        }
                        let server = ServerCopy {
                            id: changed.id,
                            version: changed.versi,
                            status: ServerStatus::from_contract(&changed.status),
                            stored_at,
                        };
                        mark_stored(entry, server, None);
                    })?;
                    self.summary.sent_prices += 1;
                }
                Err(error) if is_verdict(&error) => {
                    self.refuse_change(&entry, &error).await?;
                    done.insert(entry.local_id);
                }
                Err(error) => {
                    self.change(entry.local_id, |entry| {
                        entry.apply(QueueEvent::SendInterrupted);
                    })?;
                    return Err(error.into());
                }
            }
        }
    }

    /// The entry is not what the officer saw. Its latest state replaces the change, never the other way round.
    async fn refuse_change(&mut self, entry: &QueuedEntry, error: &SdkError) -> Result<(), Halt> {
        let latest = match self
            .latest(entry.server.as_ref().map_or("", |server| &server.id))
            .await
        {
            Ok(latest) => Some(latest),
            Err(error) if is_verdict(&error) => None,
            Err(failure) => {
                self.change(entry.local_id, |entry| {
                    entry.apply(QueueEvent::SendInterrupted);
                })?;
                return Err(failure.into());
            }
        };
        let must_choose_again = error.code() == Some("VERSI_BERUBAH");
        self.change(entry.local_id, |entry| {
            (entry.resolution, entry.unanswered) = (None, None);
            let conflict = latest.as_ref().and_then(|(detail, _)| conflict_of(detail));
            if let Some((detail, stored_at)) = latest {
                if let Ok(price) = PriceAmount::new(detail.harga.into()) {
                    entry.price = price;
                }
                entry.server = Some(ServerCopy {
                    id: detail.id,
                    version: detail.versi,
                    status: ServerStatus::from_contract(&detail.status),
                    stored_at,
                });
            }
            let server = entry.server.as_ref().map(|server| server.status);
            let is_open = server.is_some_and(|status| !status.is_decided());
            let is_conflict = server == Some(ServerStatus::Conflict) || (must_choose_again && is_open);
            entry.apply(if is_conflict {
                QueueEvent::ConflictFound
            } else {
                QueueEvent::Stored
            });
            entry.conflict = is_conflict.then(|| {
                conflict.unwrap_or(Conflict {
                    comparison: None,
                    median: None,
                    accepts_note: server == Some(ServerStatus::Conflict),
                })
            });
            entry.problem = Some(problem(error));
        })?;
        self.summary
            .notices
            .push(format!("{}: {}", entry.commodity_name, error.message));
        Ok(())
    }

    /// A conflict learnt from `sync/cek` comes without the other price.
    async fn describe_conflicts(&mut self) -> Result<(), Halt> {
        for entry in self.storage.entries()? {
            let (EntryState::Conflict, None, Some(server)) = (entry.state, &entry.conflict, &entry.server)
            else {
                continue;
            };
            self.check_time()?;
            let detail = match self.latest(&server.id).await {
                Err(error) if is_verdict(&error) => continue,
                result => result?.0,
            };
            self.change(entry.local_id, |entry| {
                if entry.state == EntryState::Conflict {
                    entry.conflict = conflict_of(&detail);
                }
            })?;
        }
        Ok(())
    }

    async fn send_photos(&mut self) -> Result<(), Halt> {
        let is_held = is_on(self.storage, DO_PHOTOS_NEED_WIFI)? && !self.is_on_wifi;
        let (held, waiting): (Vec<QueuedEntry>, Vec<QueuedEntry>) = self
            .storage
            .entries()?
            .into_iter()
            .filter(QueuedEntry::has_photo_to_send)
            .partition(|entry| is_held && self.photo_of != Some(entry.local_id));
        self.edit(|edit| {
            for entry in held.iter().filter(|entry| entry.photo_state == PhotoState::Local) {
                edit.change(entry.local_id, |entry| {
                    entry.apply(QueueEvent::PhotoHeldForWifi);
                });
            }
            Ok(())
        })?;
        for (index, entry) in waiting.iter().enumerate() {
            self.check_time()?;
            self.progress(index, waiting.len());
            self.send_photo(entry).await?;
        }
        Ok(())
    }

    async fn send_photo(&mut self, entry: &QueuedEntry) -> Result<(), Halt> {
        let (Some(name), Some(server)) = (&entry.photo_file, &entry.server) else {
            return Ok(());
        };
        let Some(bytes) = self.storage.read_photo(name)? else {
            self.change(entry.local_id, |entry| {
                entry.apply(QueueEvent::PhotoRefused);
                entry.problem = Some(Problem {
                    code: String::new(),
                    message: "Foto tidak ditemukan di HP. Ambil ulang fotonya.".into(),
                });
            })?;
            return Ok(());
        };
        let request = ApiRequest {
            idempotency_key: Some(format!("{}:foto", entry.local_id)),
            photo: Some(PhotoUpload {
                bytes: Arc::new(bytes),
            }),
            timeout_policy: TimeoutPolicy::PhotoUpload,
            ..ApiRequest::new(HttpMethod::Post, format!("/v1/lapangan/harga/{}/foto", server.id))
        };
        let result = self.request(request).await;
        let refused = match &result {
            Err(error) if is_verdict(error) => Some(error),
            Err(error) => return Err(error.clone().into()),
            Ok(_) => None,
        };
        self.change(entry.local_id, |current| {
            // Replaced in the meantime: the new photo still has to go.
            if current.photo_file.as_ref() != Some(name) {
                return;
            }
            match refused {
                None => mark_photo_stored(current),
                Some(error) if error.code() == Some("ENTRI_TERKUNCI") => {
                    // The server keeps the photo it has.
                    mark_photo_stored(current);
                    current.problem = Some(problem(error));
                }
                Some(error) => {
                    current.apply(QueueEvent::PhotoRefused);
                    current.problem = Some(problem(error));
                }
            }
        })?;
        match refused {
            None => {
                self.summary.sent_photos += 1;
                self.storage.forget_cached_photo(&server.id)?;
            }
            Some(error) => {
                let notice = format!("Foto {}: {}", entry.commodity_name, error.message);
                self.summary.notices.push(notice);
            }
        }
        Ok(())
    }

    /// Only tasks whose prices have all arrived.
    async fn complete_tasks(&mut self) -> Result<(), Halt> {
        let entries = self.storage.entries()?;
        let has_unsent_price = |task_id: &str| {
            entries.iter().any(|entry| {
                entry.task_id.as_deref() == Some(task_id)
                    && matches!(
                        entry.state,
                        EntryState::Pending | EntryState::Sending | EntryState::Rejected
                    )
            })
        };
        let ready: Vec<(QueuedJob, String, String)> = self
            .storage
            .jobs()?
            .into_iter()
            .filter_map(|job| match job.kind.clone() {
                JobKind::CompleteTask { task_id, title } if !has_unsent_price(&task_id) => {
                    Some((job, task_id, title))
                }
                _ => None,
            })
            .collect();
        if ready.is_empty() {
            return Ok(());
        }
        self.check_time()?;
        let body = SelesaikanReq {
            status: "SELESAI".into(),
            tugas_ids: ready.iter().map(|(_, task_id, _)| task_id.clone()).collect(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/lapangan/tugas/bulk").with_json(&body)?;
        let answer = match self.request(request).await {
            Err(error) if is_verdict(&error) => {
                self.summary.notices.push(error.message);
                None
            }
            result => Some(result?.decode::<SelesaiDto>()?),
        };
        for (_, task_id, title) in &ready {
            let skipped = answer
                .as_ref()
                .and_then(|answer| answer.dilewati.iter().find(|skipped| skipped.id == *task_id));
            let reason = match skipped.map(|skipped| skipped.code.as_str()) {
                None | Some("SUDAH_SELESAI") => continue,
                Some("BELUM_LENGKAP") => "belum selesai, masih ada komoditas yang belum tercatat di server.",
                Some("TIDAK_DITEMUKAN") => "sudah tidak ada di daftar tugas Anda.",
                Some(_) => "tidak bisa ditandai selesai.",
            };
            self.summary.notices.push(format!("{title} {reason}"));
        }
        self.edit(|edit| {
            for (job, ..) in &ready {
                edit.remove_job(job.id);
            }
            Ok(())
        })?;
        Ok(())
    }
}

/// Returns whether the server has the price now.
fn apply_result(
    entry: &mut QueuedEntry,
    result: &HasilItemDto,
    error: Option<&SdkError>,
    stored_at: DateTime<Utc>,
) -> bool {
    if let (Some(id), Some(version)) = (&result.harga_id, result.versi) {
        let status = match (&result.status, error) {
            (Some(status), _) => ServerStatus::from_contract(status),
            (None, Some(_)) => ServerStatus::Conflict,
            (None, None) => ServerStatus::Submitted,
        };
        let conflict =
            error.and_then(|error| serde_json::from_value::<KonflikDto>((*error.details).clone()).ok());
        let conflict = conflict.map(|conflict| Conflict {
            comparison: Some(Comparison {
                price: conflict.pembanding.harga.into(),
                recorded_at: conflict.pembanding.dicatat_pada,
            }),
            median: conflict.median_7_hari.map(i64::from),
            accepts_note: true,
        });
        let server = ServerCopy {
            id: id.clone(),
            version,
            status,
            stored_at,
        };
        mark_stored(entry, server, conflict);
        return true;
    }
    let Some(error) = error else {
        // An answer without content: asked again with `sync/cek`.
        return false;
    };
    if error.code() == Some("KODE_ETIK_BELUM") {
        entry.apply(QueueEvent::CodeOfConductMissing);
        entry.is_surely_not_stored();
    } else if is_verdict(error) {
        entry.apply(QueueEvent::Refused);
        entry.is_surely_not_stored();
        entry.problem = Some(problem(error));
    } else {
        entry.apply(QueueEvent::SendInterrupted);
    }
    false
}

fn conflict_of(detail: &DetailDto) -> Option<Conflict> {
    Some(Conflict {
        comparison: detail.pembanding.as_ref().map(|other| Comparison {
            price: other.harga.into(),
            recorded_at: other.dicatat_pada,
        }),
        median: None,
        accepts_note: ServerStatus::from_contract(&detail.status) == ServerStatus::Conflict,
    })
}

#[cfg(test)]
mod tests;

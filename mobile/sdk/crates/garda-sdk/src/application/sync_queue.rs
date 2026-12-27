//! The queue of one account: every change to it is one transaction, and nobody changes it in between.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::application::ports::{LocalStorage, QueueObserver, StorageChange};
use crate::domain::error::SdkError;
use crate::domain::price::PriceAmount;
use crate::domain::queued_entry::{JobKind, QueuedEntry, QueuedJob, ServerStatus};
use crate::domain::sync_queue::{EntryState, QueueEvent};

/// Version and time of an acceptance on this phone, so the gate stays open while it is queued.
pub(crate) const ACCEPTED_VERSION: &str = "code_of_conduct.accepted_version";
pub(crate) const ACCEPTED_AT: &str = "code_of_conduct.accepted_at";
/// Set when the server refused a price for it. No price is sent until it is accepted.
pub(crate) const IS_ACCEPTANCE_REQUIRED: &str = "code_of_conduct.is_required";
pub(crate) const REFERENCE_CHECKED_AT: &str = "reference_data.checked_at";
pub(crate) const IS_SYNC_MANUAL: &str = "sync.is_manual";
pub(crate) const DO_PHOTOS_NEED_WIFI: &str = "sync.do_photos_need_wifi";
pub(crate) const LAST_SYNCED_AT: &str = "sync.last_synced_at";
pub(crate) const ONLINE_SINCE: &str = "sync.online_since";
/// Value of a setting that is on.
pub(crate) const ON: &str = "1";

pub(crate) fn is_on(storage: &dyn LocalStorage, key: &'static str) -> Result<bool, SdkError> {
    Ok(storage.read_value(key)?.is_some())
}

/// Entries sent in the round that runs now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncProgress {
    pub is_running: bool,
    pub sent: u32,
    pub total: u32,
}

/// What the server said about one of its entries.
pub(crate) struct ServerNews<'a> {
    pub id: &'a str,
    pub status: ServerStatus,
    /// Version and price, when the answer names them.
    pub content: Option<(i32, PriceAmount)>,
}

/// False when the entry is on its way, or nothing changed.
fn learn(entry: &mut QueuedEntry, news: &ServerNews<'_>, told_at: DateTime<Utc>) -> bool {
    let is_settled = matches!(
        entry.state,
        EntryState::Done | EntryState::PhotoPending | EntryState::Conflict
    );
    let Some(server) = &mut entry.server else {
        return false;
    };
    let is_same = server.status == news.status
        && news
            .content
            .is_none_or(|content| content == (server.version, entry.price));
    if !is_settled || is_same || entry.resolution.is_some() || server.stored_at > told_at {
        return false;
    }
    let was_conflict = server.status == ServerStatus::Conflict;
    server.status = news.status;
    if let Some((version, price)) = news.content {
        server.version = version;
        entry.price = price;
    }
    if news.status.is_decided() || (was_conflict && news.status != ServerStatus::Conflict) {
        entry.apply(QueueEvent::ConflictSettled);
        entry.conflict = None;
    }
    true
}

pub struct SyncQueue {
    observer: Arc<dyn QueueObserver>,
    /// Held for reading, deciding and writing together; never while waiting for the network.
    guard: Mutex<()>,
    progress: Mutex<SyncProgress>,
}

impl std::fmt::Debug for SyncQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncQueue")
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A change in the making. Nothing is written until the closure succeeded.
pub(crate) struct QueueEdit<'a> {
    pub storage: &'a dyn LocalStorage,
    entries: Vec<QueuedEntry>,
    changes: Vec<StorageChange>,
    unused_photos: Vec<String>,
}

impl QueueEdit<'_> {
    pub fn entries(&self) -> &[QueuedEntry] {
        &self.entries
    }

    pub fn entry(&self, local_id: Uuid) -> Option<QueuedEntry> {
        self.entries
            .iter()
            .find(|entry| entry.local_id == local_id)
            .cloned()
    }

    pub fn put(&mut self, entry: QueuedEntry) {
        let known = self
            .entries
            .iter_mut()
            .find(|known| known.local_id == entry.local_id);
        match known {
            Some(known) => {
                if known.photo_file != entry.photo_file {
                    self.unused_photos.extend(known.photo_file.take());
                }
                *known = entry.clone();
            }
            None => self.entries.push(entry.clone()),
        }
        self.changes.push(StorageChange::PutEntry(Box::new(entry)));
    }

    /// Changes an entry that may be gone by now, e.g. because its account signed out without syncing.
    pub fn change(&mut self, local_id: Uuid, change: impl FnOnce(&mut QueuedEntry)) {
        if let Some(mut entry) = self.entry(local_id) {
            change(&mut entry);
            self.put(entry);
        }
    }

    pub fn remove(&mut self, local_id: Uuid) {
        if let Some(index) = self.entries.iter().position(|entry| entry.local_id == local_id) {
            self.unused_photos.extend(self.entries.remove(index).photo_file);
        }
        self.changes.push(StorageChange::RemoveEntry(local_id));
    }

    pub fn put_job(&mut self, job: QueuedJob) {
        self.changes.push(StorageChange::PutJob(job));
    }

    pub fn remove_job(&mut self, id: Uuid) {
        self.changes.push(StorageChange::RemoveJob(id));
    }

    pub fn set_value(&mut self, key: &'static str, value: Option<String>) {
        self.changes.push(StorageChange::SetValue(key, value));
    }
}

impl SyncQueue {
    pub fn new(observer: Arc<dyn QueueObserver>) -> Self {
        Self {
            observer,
            guard: Mutex::new(()),
            progress: Mutex::default(),
        }
    }

    pub(crate) fn edit<T>(
        &self,
        storage: &dyn LocalStorage,
        change: impl FnOnce(&mut QueueEdit<'_>) -> Result<T, SdkError>,
    ) -> Result<T, SdkError> {
        let guard = lock(&self.guard);
        let mut edit = QueueEdit {
            storage,
            entries: storage.entries()?,
            changes: Vec::new(),
            unused_photos: Vec::new(),
        };
        let result = change(&mut edit)?;
        if edit.changes.is_empty() {
            return Ok(result);
        }
        storage.commit(&edit.changes)?;
        for name in &edit.unused_photos {
            // What stays behind is removed at the next start.
            if let Err(error) = storage.delete_photo(name) {
                tracing::warn!(error = ?error, "photo was not deleted");
            }
        }
        drop(guard);
        self.observer.queue_changed();
        Ok(result)
    }

    /// Decisions of the validator about entries on this phone, and changes made elsewhere.
    pub(crate) fn learn(
        &self,
        storage: &dyn LocalStorage,
        news: &[ServerNews<'_>],
        told_at: DateTime<Utc>,
    ) -> Result<(), SdkError> {
        self.edit(storage, |edit| {
            for news in news {
                let is_it =
                    |entry: &&QueuedEntry| entry.server.as_ref().is_some_and(|server| server.id == news.id);
                let known = edit.entries().iter().find(is_it).cloned();
                if let Some(mut entry) = known
                    && learn(&mut entry, news, told_at)
                {
                    edit.put(entry);
                }
            }
            Ok(())
        })
    }

    /// Removes photo files that no entry refers to, e.g. after the app died while saving.
    pub fn remove_orphan_photos(&self, storage: &dyn LocalStorage) -> Result<(), SdkError> {
        let _guard = lock(&self.guard);
        let entries = storage.entries()?;
        for name in storage.photo_names()? {
            if !entries
                .iter()
                .any(|entry| entry.photo_file.as_ref() == Some(&name))
            {
                storage.delete_photo(&name)?;
            }
        }
        Ok(())
    }

    /// Deletes everything that was not sent. Only for an officer who chose to sign out without syncing.
    pub(crate) fn discard(&self, storage: &dyn LocalStorage) -> Result<(), SdkError> {
        let jobs = storage.jobs()?;
        self.edit(storage, |edit| {
            let ids: Vec<Uuid> = edit.entries().iter().map(|entry| entry.local_id).collect();
            for id in ids {
                edit.remove(id);
            }
            for job in jobs {
                if matches!(job.kind, JobKind::AcceptCodeOfConduct { .. }) {
                    // Otherwise the gate stays open for something the server never heard of.
                    edit.set_value(ACCEPTED_VERSION, None);
                    edit.set_value(ACCEPTED_AT, None);
                }
                edit.remove_job(job.id);
            }
            Ok(())
        })
    }

    pub fn progress(&self) -> SyncProgress {
        *lock(&self.progress)
    }

    pub(crate) fn set_progress(&self, progress: SyncProgress) {
        *lock(&self.progress) = progress;
        self.observer.queue_changed();
    }
}

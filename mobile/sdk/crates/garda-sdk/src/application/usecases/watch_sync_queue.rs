use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::application::ports::{Clock, StorageChange, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{
    DO_PHOTOS_NEED_WIFI, IS_SYNC_MANUAL, LAST_SYNCED_AT, ON, SyncProgress, SyncQueue, is_on,
};
use crate::application::usecases::save_price::is_acceptance_required;
use crate::domain::error::SdkError;
use crate::domain::queued_entry::{QueuedEntry, local_day};
use crate::domain::sync_queue::EntryState;

/// Everything the screens show about the queue. One source, so no two numbers can disagree.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncOverview {
    /// Unsent entries, conflicts, and what was recorded today. Oldest first.
    pub entries: Vec<QueuedEntry>,
    pub progress: SyncProgress,
    /// Entries whose price or photo is only on this phone.
    pub unsent_count: u32,
    /// Jobs besides prices that wait, e.g. a completed task.
    pub waiting_job_count: u32,
    pub conflict_count: u32,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub is_automatic: bool,
    pub do_photos_need_wifi: bool,
    pub is_acceptance_required: bool,
}

/// State of the queue at this moment; the bridge asks again whenever it changes.
#[derive(Debug)]
pub struct WatchSyncQueue {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
}

impl WatchSyncQueue {
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<SyncOverview, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let today = local_day(self.clock.now());
        let mut entries = storage.entries()?;
        entries.retain(|entry| {
            entry.is_unsent() || entry.state == EntryState::Conflict || local_day(entry.recorded_at) == today
        });
        let count = |is_counted: fn(&QueuedEntry) -> bool| {
            u32::try_from(entries.iter().filter(|entry| is_counted(entry)).count()).unwrap_or(u32::MAX)
        };
        Ok(SyncOverview {
            progress: self.queue.progress(),
            unsent_count: count(QueuedEntry::is_unsent),
            waiting_job_count: u32::try_from(storage.jobs()?.len()).unwrap_or(u32::MAX),
            conflict_count: count(|entry| entry.state == EntryState::Conflict),
            last_synced_at: storage
                .read_value(LAST_SYNCED_AT)?
                .and_then(|time| time.parse().ok()),
            is_automatic: !is_on(&*storage, IS_SYNC_MANUAL)?,
            do_photos_need_wifi: is_on(&*storage, DO_PHOTOS_NEED_WIFI)?,
            is_acceptance_required: is_acceptance_required(&*storage)?,
            entries,
        })
    }

    /// Off: nothing is sent without the button.
    pub async fn set_automatic(&self, vault: &dyn TokenVault, is_automatic: bool) -> Result<(), SdkError> {
        self.set(vault, IS_SYNC_MANUAL, !is_automatic).await
    }

    pub async fn set_photos_need_wifi(
        &self,
        vault: &dyn TokenVault,
        is_needed: bool,
    ) -> Result<(), SdkError> {
        self.set(vault, DO_PHOTOS_NEED_WIFI, is_needed).await
    }

    async fn set(&self, vault: &dyn TokenVault, key: &'static str, is_on: bool) -> Result<(), SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let value = is_on.then(|| ON.to_owned());
        storage.commit(&[StorageChange::SetValue(key, value)])?;
        self.queue.set_progress(self.queue.progress());
        Ok(())
    }
}

use garda_sdk::application::usecases::sync_now;

use super::error::SdkException;
use super::price::{QueuedEntry, parse_id};
use super::sdk::Sdk;
use crate::frb_generated::StreamSink;

#[derive(Debug, Clone, Copy)]
pub enum SyncTrigger {
    Manual,
    Automatic,
    SignalRestored,
    Background,
}

#[derive(Debug, Clone, Copy)]
pub enum SyncOutcome {
    Finished,
    Interrupted,
    Skipped,
}

#[derive(Debug)]
pub struct SyncSummary {
    pub outcome: SyncOutcome,
    pub sent_prices: u32,
    pub sent_photos: u32,
    pub error: Option<SdkException>,
    /// When the next automatic round makes sense.
    pub retry_after_ms: Option<i64>,
    /// Ready to show, e.g. a change that came too late.
    pub notices: Vec<String>,
}

#[derive(Debug)]
pub struct SyncOverview {
    /// Unsent entries, conflicts, and what was recorded today. Oldest first.
    pub entries: Vec<QueuedEntry>,
    pub is_running: bool,
    pub sent: u32,
    pub total: u32,
    /// Entries whose price or photo is only on this phone.
    pub unsent_count: u32,
    pub waiting_job_count: u32,
    pub conflict_count: u32,
    /// Milliseconds since 1970.
    pub last_synced_at: Option<i64>,
    pub is_automatic: bool,
    pub do_photos_need_wifi: bool,
    pub is_acceptance_required: bool,
}

impl Sdk {
    pub async fn sync_overview(&self) -> Result<SyncOverview, SdkException> {
        let overview = self.composition.watch_sync_queue.execute(&self.vault).await?;
        let (_, storage) = self.composition.sessions.storage(&self.vault).await?;
        let entries = overview
            .entries
            .into_iter()
            .map(|entry| QueuedEntry::new(entry, |name| storage.photo_path(name)));
        Ok(SyncOverview {
            entries: entries.collect(),
            is_running: overview.progress.is_running,
            sent: overview.progress.sent,
            total: overview.progress.total,
            unsent_count: overview.unsent_count,
            waiting_job_count: overview.waiting_job_count,
            conflict_count: overview.conflict_count,
            last_synced_at: overview.last_synced_at.map(|time| time.timestamp_millis()),
            is_automatic: overview.is_automatic,
            do_photos_need_wifi: overview.do_photos_need_wifi,
            is_acceptance_required: overview.is_acceptance_required,
        })
    }

    /// The overview now and after every change, at most four times a second. Ends with the session.
    pub async fn watch_sync_queue(&self, sink: StreamSink<SyncOverview>) {
        let mut changes = self.composition.queue_hub.subscribe();
        loop {
            let Ok(overview) = self.sync_overview().await else {
                return;
            };
            if sink.add(overview).is_err() || !changes.next().await {
                return;
            }
        }
    }

    /// `photo_of` is the local id of the entry whose photo must go now, also over mobile data.
    ///
    /// Screens and background tasks both call this; there is never more than one round at a time.
    pub async fn sync_now(
        &self,
        trigger: SyncTrigger,
        is_on_wifi: bool,
        time_limit_ms: Option<i64>,
        photo_of: Option<String>,
    ) -> Result<SyncSummary, SdkException> {
        let request = sync_now::SyncRequest {
            trigger: match trigger {
                SyncTrigger::Manual => sync_now::SyncTrigger::Manual,
                SyncTrigger::Automatic => sync_now::SyncTrigger::Automatic,
                SyncTrigger::SignalRestored => sync_now::SyncTrigger::SignalRestored,
                SyncTrigger::Background => sync_now::SyncTrigger::Background,
            },
            is_on_wifi,
            time_limit: time_limit_ms.and_then(garda_sdk::Duration::try_milliseconds),
            photo_of: photo_of.as_deref().map(parse_id).transpose()?,
        };
        let summary = self.composition.sync_now.execute(&self.vault, request).await?;
        Ok(SyncSummary {
            outcome: match summary.outcome {
                sync_now::SyncOutcome::Finished => SyncOutcome::Finished,
                sync_now::SyncOutcome::Interrupted => SyncOutcome::Interrupted,
                sync_now::SyncOutcome::Skipped => SyncOutcome::Skipped,
            },
            sent_prices: summary.sent_prices,
            sent_photos: summary.sent_photos,
            error: summary.error.map(Into::into),
            retry_after_ms: summary.retry_after.map(|pause| pause.num_milliseconds()),
            notices: summary.notices,
        })
    }

    pub async fn set_automatic_sync(&self, is_automatic: bool) -> Result<(), SdkException> {
        let use_case = &self.composition.watch_sync_queue;
        Ok(use_case.set_automatic(&self.vault, is_automatic).await?)
    }

    pub async fn set_photos_need_wifi(&self, is_needed: bool) -> Result<(), SdkException> {
        let use_case = &self.composition.watch_sync_queue;
        Ok(use_case.set_photos_need_wifi(&self.vault, is_needed).await?)
    }

    /// Removes photo files left behind when the app died while saving. Runs once at start.
    pub async fn clean_up_photos(&self) -> Result<(), SdkException> {
        let (_, storage) = self.composition.sessions.storage(&self.vault).await?;
        Ok(self.composition.queue.remove_orphan_photos(&*storage)?)
    }
}

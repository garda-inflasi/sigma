use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::TokenVault;
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::SyncQueue;
use crate::domain::conflict::ConflictResolution;
use crate::domain::error::SdkError;
use crate::domain::queued_entry::QueuedEntry;
use crate::domain::sync_queue::{EntryState, QueueEvent};

/// Keeps the price and tells the validator why it differs.
#[derive(Debug)]
pub struct AddConflictNote {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
}

impl AddConflictNote {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        local_id: Uuid,
        note: &str,
    ) -> Result<QueuedEntry, SdkError> {
        let resolution = ConflictResolution::note(note, Uuid::new_v4())?;
        let (_, storage) = self.sessions.storage(vault).await?;
        self.queue.edit(&*storage, |edit| {
            let is_open = |entry: &QueuedEntry| {
                entry.state == EntryState::Conflict
                    && entry
                        .conflict
                        .as_ref()
                        .is_none_or(|conflict| conflict.accepts_note)
            };
            let mut entry = edit
                .entry(local_id)
                .filter(is_open)
                .ok_or_else(|| SdkError::server(409, "BUKAN_KONFLIK"))?;
            entry.resolution = Some(resolution);
            entry.problem = None;
            entry.apply(QueueEvent::ChangeRequested);
            edit.put(entry.clone());
            Ok(entry)
        })
    }
}

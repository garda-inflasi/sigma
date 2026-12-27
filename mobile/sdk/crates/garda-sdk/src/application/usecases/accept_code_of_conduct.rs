use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{Clock, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{ACCEPTED_AT, ACCEPTED_VERSION, IS_ACCEPTANCE_REQUIRED, SyncQueue};
use crate::domain::error::SdkError;
use crate::domain::queued_entry::{JobKind, QueuedJob};

/// Accepts a version, also without a signal. It is sent before any price.
#[derive(Debug)]
pub struct AcceptCodeOfConduct {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
}

impl AcceptCodeOfConduct {
    pub async fn execute(&self, vault: &dyn TokenVault, version: &str) -> Result<(), SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let kind = JobKind::AcceptCodeOfConduct {
            version: version.to_owned(),
        };
        let now = self.clock.now();
        self.queue.edit(&*storage, |edit| {
            if !edit.storage.jobs()?.iter().any(|job| job.kind == kind) {
                edit.put_job(QueuedJob {
                    id: Uuid::new_v4(),
                    kind,
                    created_at: now,
                });
            }
            edit.set_value(ACCEPTED_VERSION, Some(version.to_owned()));
            edit.set_value(ACCEPTED_AT, Some(now.to_rfc3339()));
            edit.set_value(IS_ACCEPTANCE_REQUIRED, None);
            Ok(())
        })
    }
}

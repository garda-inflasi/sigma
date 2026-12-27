use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{Clock, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::SyncQueue;
use crate::application::usecases::cached_fetch::cached;
use crate::application::usecases::load_task_detail::{detail_source, is_completion_queued, to_detail};
use crate::contract::types::DetailTugasDto;
use crate::domain::error::SdkError;
use crate::domain::queued_entry::{JobKind, QueuedJob};

/// Marks a task as completed, also without a signal. It is sent after all of its prices.
#[derive(Debug)]
pub struct CompleteTask {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
}

impl CompleteTask {
    pub async fn execute(&self, vault: &dyn TokenVault, task_id: &str) -> Result<(), SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let known = cached::<DetailTugasDto>(&*storage, &detail_source(task_id))?
            .ok_or_else(|| SdkError::server(404, "TIDAK_DITEMUKAN"))?;
        let detail = to_detail(&*storage, self.sessions.server_now(), known)?.value;
        if !detail.items.iter().all(|item| item.state.is_filled()) {
            return Err(SdkError::invalid_input("Isi semua komoditas dulu."));
        }
        self.queue.edit(&*storage, |edit| {
            if !is_completion_queued(edit.storage, task_id)? {
                edit.put_job(QueuedJob {
                    id: Uuid::new_v4(),
                    kind: JobKind::CompleteTask {
                        task_id: task_id.to_owned(),
                        title: detail.task.market_name,
                    },
                    created_at: self.clock.now(),
                });
            }
            Ok(())
        })
    }
}

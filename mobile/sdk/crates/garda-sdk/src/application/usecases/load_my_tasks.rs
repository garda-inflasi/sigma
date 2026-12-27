use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::application::ports::{ApiRequest, Clock, HttpMethod, LocalStorage, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, Timestamped, cached};
use crate::application::usecases::load_task_detail::{
    detail_request, detail_source, forget_detail, is_completion_queued, to_detail,
};
use crate::contract::types::{DetailTugasDto, TugasDto};
use crate::domain::error::SdkError;
use crate::domain::task::{Task, TaskProgress, TaskStatus};

pub(crate) const TASKS: &str = "tasks";

fn to_tasks(
    storage: &dyn LocalStorage,
    now: DateTime<Utc>,
    answer: Timestamped<Vec<TugasDto>>,
) -> Result<Timestamped<Vec<Task>>, SdkError> {
    let entries = storage.entries()?;
    let mut tasks = Vec::with_capacity(answer.value.len());
    for task in answer.value {
        let is_completion_queued = is_completion_queued(storage, &task.id)?;
        let is_completed = task.status == "SELESAI" || is_completion_queued;
        // The checklist is exact when it is at least as new as the list; otherwise entries are added to the count.
        let detail = cached::<DetailTugasDto>(storage, &detail_source(&task.id))?
            .filter(|detail| detail.server_time >= answer.server_time)
            .map(|detail| to_detail(storage, now, detail))
            .transpose()?;
        let progress = detail.map_or_else(
            || {
                TaskProgress::merged(
                    &task.id,
                    u32::try_from(task.jumlah_selesai).unwrap_or(0),
                    u32::try_from(task.target).unwrap_or(0),
                    answer.server_time,
                    &entries,
                )
            },
            |detail| detail.value.task.progress,
        );
        tasks.push(Task {
            status: TaskStatus::at(now, task.tenggat, is_completed, progress.completed_count),
            progress,
            id: task.id,
            title: task.judul,
            code: task.kode,
            market_id: task.pasar.id,
            market_name: task.pasar.nama,
            price_type: (&task.tipe_pencatatan).into(),
            due_at: task.tenggat,
            is_completion_queued,
        });
    }
    // Overdue first, completed last, the nearest deadline before the others.
    let rank = |task: &Task| match task.status {
        TaskStatus::Overdue => 0,
        TaskStatus::InProgress | TaskStatus::NotStarted => 1,
        TaskStatus::Completed => 2,
    };
    tasks.sort_by_key(|task| (rank(task), task.due_at));
    Ok(Timestamped {
        value: tasks,
        server_time: answer.server_time,
        is_from_cache: answer.is_from_cache,
    })
}

/// The tasks of the officer, counting prices that were not sent yet.
#[derive(Debug)]
pub struct LoadMyTasks {
    pub sessions: Arc<SessionManager>,
    pub clock: Arc<dyn Clock>,
}

impl LoadMyTasks {
    /// What this phone knows. Changes with every price that is recorded and when a deadline passes.
    pub async fn cached(&self, vault: &dyn TokenVault) -> Result<Option<Timestamped<Vec<Task>>>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let known = cached::<Vec<TugasDto>>(&*storage, TASKS)?;
        known
            .map(|known| to_tasks(&*storage, self.sessions.server_now(), known))
            .transpose()
    }

    /// Also loads the checklists this phone does not have, so every task can be filled without a signal.
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Timestamped<Vec<Task>>, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let fetch = CachedFetch {
            sessions: self.sessions.clone(),
            clock: self.clock.clone(),
        };
        let reader = Reader {
            vault,
            account_id,
            storage: &*storage,
        };
        let before = cached::<Vec<TugasDto>>(&*storage, TASKS)?.map_or_else(Vec::new, |known| known.value);
        let request = ApiRequest::new(HttpMethod::Get, "/v1/lapangan/tugas/saya");
        let answer = fetch.execute::<Vec<TugasDto>>(reader, TASKS, request).await?;
        if !answer.is_from_cache {
            for gone in before
                .iter()
                .filter(|old| !answer.value.iter().any(|task| task.id == old.id))
            {
                forget_detail(&*storage, &gone.id)?;
            }
            for task in answer.value.iter().filter(|task| task.status != "SELESAI") {
                let source = detail_source(&task.id);
                if cached::<DetailTugasDto>(&*storage, &source)?.is_none() {
                    let request = detail_request(&task.id);
                    if let Err(error) = fetch.execute::<DetailTugasDto>(reader, &source, request).await {
                        // The list is still useful; the sheet asks again when it opens.
                        tracing::warn!(error = ?error, "checklist was not loaded");
                        break;
                    }
                }
            }
        }
        to_tasks(&*storage, self.sessions.server_now(), answer)
    }
}

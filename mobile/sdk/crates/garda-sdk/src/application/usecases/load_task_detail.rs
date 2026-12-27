use std::sync::Arc;

use chrono::{DateTime, Utc};

use crate::application::ports::{ApiRequest, CacheEntry, Clock, HttpMethod, LocalStorage, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{ServerNews, SyncQueue};
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, Timestamped, cached};
use crate::application::usecases::load_history::{HistoryFilter, LoadHistory, known_row};
use crate::contract::types::{DetailTugasDto, RincianDto};
use crate::domain::error::SdkError;
use crate::domain::queued_entry::{JobKind, QueuedEntry, ServerStatus};
use crate::domain::sync_queue::EntryState;
use crate::domain::task::{Task, TaskDetail, TaskItem, TaskItemState, TaskProgress, TaskStatus};

/// Pages of the history to look for prices that were recorded on another phone.
const MAX_HISTORY_PAGES: usize = 3;

pub(crate) fn detail_source(task_id: &str) -> String {
    format!("task.{task_id}")
}

pub(crate) fn detail_request(task_id: &str) -> ApiRequest {
    ApiRequest::new(HttpMethod::Get, format!("/v1/lapangan/tugas/{task_id}"))
}

pub(crate) fn is_completion_queued(storage: &dyn LocalStorage, task_id: &str) -> Result<bool, SdkError> {
    let jobs = storage.jobs()?;
    Ok(jobs
        .iter()
        .any(|job| matches!(&job.kind, JobKind::CompleteTask { task_id: queued, .. } if queued == task_id)))
}

/// One line of the checklist: the newest of what the server said at `counted_at` and what this phone recorded.
fn merge(
    item: RincianDto,
    task_id: &str,
    counted_at: DateTime<Utc>,
    entries: &[QueuedEntry],
    price_in_history: impl Fn(&str) -> Option<i64>,
) -> TaskItem {
    let is_server_entry = |entry: &QueuedEntry| {
        let server_id = entry.server.as_ref().map(|server| server.id.as_str());
        server_id.is_some() && server_id == item.harga_id.as_deref()
    };
    let server_status = item.status_harga.as_deref().map(ServerStatus::from_contract);
    let local = entries.iter().rfind(|entry| {
        let is_here = entry.task_id.as_deref() == Some(task_id) && entry.commodity_id == item.komoditas_id;
        // An entry the server knew when it answered, but no longer names, was replaced by another one.
        let is_newer = entry
            .server
            .as_ref()
            .is_none_or(|server| server.stored_at > counted_at);
        is_server_entry(entry) || (is_here && (is_newer || item.harga_id.is_none()))
    });
    let on_server = |status| match status {
        ServerStatus::Rejected => TaskItemState::Rejected,
        status => TaskItemState::OnServer(status),
    };
    let state = match local {
        Some(entry) => match entry.state {
            EntryState::Rejected => TaskItemState::Rejected,
            EntryState::Pending | EntryState::Sending => TaskItemState::OnPhone,
            EntryState::PhotoPending => TaskItemState::PhotoPending,
            EntryState::Conflict => TaskItemState::OnServer(ServerStatus::Conflict),
            EntryState::Done => {
                let known = entry.server.as_ref();
                let is_older = known.is_some_and(|server| server.stored_at <= counted_at);
                let status = if is_older {
                    server_status
                } else {
                    known.map(|server| server.status)
                };
                on_server(status.unwrap_or(ServerStatus::Submitted))
            }
        },
        None if item.terisi => on_server(server_status.unwrap_or(ServerStatus::Submitted)),
        None => TaskItemState::NotFilled,
    };
    let price = local
        .map(|entry| entry.current_price().rupiah())
        .or_else(|| price_in_history(item.harga_id.as_deref()?));
    TaskItem {
        price,
        local_id: local.map(|entry| entry.local_id),
        server_id: local
            .and_then(|entry| entry.server.as_ref())
            .map(|server| server.id.clone())
            .or(item.harga_id),
        commodity_id: item.komoditas_id,
        name: item.nama,
        unit: item.satuan,
        state,
    }
}

pub(crate) fn to_detail(
    storage: &dyn LocalStorage,
    now: DateTime<Utc>,
    answer: Timestamped<DetailTugasDto>,
) -> Result<Timestamped<TaskDetail>, SdkError> {
    let entries = storage.entries()?;
    let price_in_history = |id: &str| {
        let row = known_row(storage, id).ok()??;
        Some(i64::from(row.harga))
    };
    let detail = answer.value;
    let is_completion_queued = is_completion_queued(storage, &detail.id)?;
    let items: Vec<TaskItem> = detail
        .rincian_komoditas
        .into_iter()
        .map(|item| merge(item, &detail.id, answer.server_time, &entries, price_in_history))
        .collect();
    // The checklist knows each commodity, so nothing is counted twice.
    let completed_count = items.iter().filter(|item| item.state.is_filled()).count() as u32;
    let is_completed = detail.status == "SELESAI" || is_completion_queued;
    let task = Task {
        status: TaskStatus::at(now, detail.tenggat, is_completed, completed_count),
        progress: TaskProgress {
            completed_count,
            target: items.len() as u32,
        },
        id: detail.id,
        title: detail.judul,
        code: detail.kode,
        market_id: detail.pasar.id,
        market_name: detail.pasar.nama,
        price_type: (&detail.tipe_pencatatan).into(),
        due_at: detail.tenggat,
        is_completion_queued,
    };
    Ok(Timestamped {
        value: TaskDetail { task, items },
        server_time: answer.server_time,
        is_from_cache: answer.is_from_cache,
    })
}

/// The checklist of one task, including prices that were not sent yet.
#[derive(Debug)]
pub struct LoadTaskDetail {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
}

impl LoadTaskDetail {
    /// What this phone knows. Changes with every price that is recorded.
    pub async fn cached(
        &self,
        vault: &dyn TokenVault,
        task_id: &str,
    ) -> Result<Option<Timestamped<TaskDetail>>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let known = cached::<DetailTugasDto>(&*storage, &detail_source(task_id))?;
        known
            .map(|known| to_detail(&*storage, self.sessions.server_now(), known))
            .transpose()
    }

    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        task_id: &str,
    ) -> Result<Timestamped<TaskDetail>, SdkError> {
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
        let answer = fetch
            .execute::<DetailTugasDto>(reader, &detail_source(task_id), detail_request(task_id))
            .await?;
        if !answer.is_from_cache {
            self.learn_statuses(&*storage, &answer)?;
        }
        let detail = to_detail(&*storage, self.sessions.server_now(), answer)?;
        let is_price_missing =
            |item: &TaskItem| item.state.is_filled() && item.price.is_none() && item.server_id.is_some();
        if detail.is_from_cache || !detail.value.items.iter().any(is_price_missing) {
            return Ok(detail);
        }
        // The task does not carry prices, so those recorded on another phone come from the history. Without it the line
        // only says that it is filled.
        let history = LoadHistory {
            sessions: self.sessions.clone(),
            queue: self.queue.clone(),
            clock: self.clock.clone(),
        };
        let mut detail = detail;
        for page in 0..MAX_HISTORY_PAGES {
            let result = if page == 0 {
                history.renew_first_page(reader, HistoryFilter::All).await
            } else {
                history.append_page(reader, HistoryFilter::All).await
            };
            if let Err(error) = result {
                tracing::warn!(error = ?error, "history was not loaded");
                break;
            }
            let Some(known) = cached::<DetailTugasDto>(&*storage, &detail_source(task_id))? else {
                break;
            };
            let known = Timestamped {
                is_from_cache: false,
                ..known
            };
            detail = to_detail(&*storage, self.sessions.server_now(), known)?;
            if !detail.value.items.iter().any(is_price_missing) {
                break;
            }
        }
        Ok(detail)
    }

    /// Decisions of the validator about entries on this phone.
    fn learn_statuses(
        &self,
        storage: &dyn LocalStorage,
        answer: &Timestamped<DetailTugasDto>,
    ) -> Result<(), SdkError> {
        let known = answer.value.rincian_komoditas.iter();
        let news: Vec<ServerNews<'_>> = known
            .filter_map(|item| {
                Some(ServerNews {
                    id: item.harga_id.as_deref()?,
                    status: ServerStatus::from_contract(item.status_harga.as_deref()?),
                    content: None,
                })
            })
            .collect();
        self.queue.learn(storage, &news, answer.server_time)
    }
}

/// A task that is gone leaves nothing to show; its prices stay in the queue.
pub(crate) fn forget_detail(storage: &dyn LocalStorage, task_id: &str) -> Result<(), SdkError> {
    let empty = CacheEntry {
        body: b"null".to_vec(),
        etag: None,
        server_time: DateTime::<Utc>::default(),
    };
    storage.write_cache(&detail_source(task_id), &empty)
}

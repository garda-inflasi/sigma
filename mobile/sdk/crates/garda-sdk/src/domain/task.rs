use std::collections::HashSet;

use chrono::{DateTime, Utc};

use crate::domain::price::PriceType;
use crate::domain::queued_entry::{QueuedEntry, ServerStatus};
use crate::domain::sync_queue::EntryState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskStatus {
    NotStarted,
    InProgress,
    Overdue,
    Completed,
}

impl TaskStatus {
    /// Computed when read, so it is also right without a signal.
    pub fn at(now: DateTime<Utc>, due_at: DateTime<Utc>, is_completed: bool, completed_count: u32) -> Self {
        if is_completed {
            Self::Completed
        } else if now > due_at {
            Self::Overdue
        } else if completed_count > 0 {
            Self::InProgress
        } else {
            Self::NotStarted
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskProgress {
    pub completed_count: u32,
    pub target: u32,
}

impl TaskProgress {
    /// Adds the prices the server had not counted when it answered at `counted_at`.
    pub fn merged(
        task_id: &str,
        server_count: u32,
        target: u32,
        counted_at: DateTime<Utc>,
        entries: &[QueuedEntry],
    ) -> Self {
        let uncounted: HashSet<&str> = entries
            .iter()
            .filter(|entry| entry.task_id.as_deref() == Some(task_id) && entry.state != EntryState::Rejected)
            .filter(|entry| {
                let stored_at = entry.server.as_ref().map(|server| server.stored_at);
                stored_at.is_none_or(|stored_at| stored_at > counted_at)
            })
            .map(|entry| entry.commodity_id.as_str())
            .collect();
        let uncounted = u32::try_from(uncounted.len()).unwrap_or(u32::MAX);
        Self {
            completed_count: server_count.saturating_add(uncounted).min(target),
            target,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub code: Option<String>,
    pub market_id: String,
    pub market_name: String,
    pub price_type: PriceType,
    pub status: TaskStatus,
    pub progress: TaskProgress,
    pub due_at: DateTime<Utc>,
    /// Marked as completed here; the server does not know yet.
    pub is_completion_queued: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskItemState {
    NotFilled,
    /// Refused by the phone's own sync or by the validator: record it again.
    Rejected,
    OnPhone,
    /// The price is on the server, the photo is not.
    PhotoPending,
    OnServer(ServerStatus),
}

impl TaskItemState {
    pub fn is_filled(self) -> bool {
        !matches!(self, Self::NotFilled | Self::Rejected)
    }
}

/// One commodity on the checklist of a task.
#[derive(Clone, PartialEq, Eq)]
pub struct TaskItem {
    pub commodity_id: String,
    pub name: String,
    pub unit: String,
    pub state: TaskItemState,
    /// `None` when it is on the server and this phone never saw the price.
    pub price: Option<i64>,
    pub local_id: Option<uuid::Uuid>,
    pub server_id: Option<String>,
}

impl std::fmt::Debug for TaskItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TaskItem({:?})", self.state)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskDetail {
    pub task: Task,
    /// In the order of the task.
    pub items: Vec<TaskItem>,
}

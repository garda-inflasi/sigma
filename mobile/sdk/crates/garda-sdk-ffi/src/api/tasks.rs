use garda_sdk::application::usecases::cached_fetch::Timestamped;
use garda_sdk::domain::task;

use super::error::SdkException;
use super::price::{PriceType, ServerStatus};
use super::sdk::Sdk;

#[derive(Debug, Clone, Copy)]
pub enum TaskStatus {
    NotStarted,
    InProgress,
    Overdue,
    Completed,
}

#[derive(Debug)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub code: Option<String>,
    pub market_id: String,
    pub market_name: String,
    pub price_type: PriceType,
    pub status: TaskStatus,
    pub completed_count: u32,
    pub target: u32,
    /// Milliseconds since 1970.
    pub due_at: i64,
    pub is_completion_queued: bool,
}

impl From<task::Task> for Task {
    fn from(task: task::Task) -> Self {
        Self {
            id: task.id,
            title: task.title,
            code: task.code,
            market_id: task.market_id,
            market_name: task.market_name,
            price_type: task.price_type.into(),
            status: match task.status {
                task::TaskStatus::NotStarted => TaskStatus::NotStarted,
                task::TaskStatus::InProgress => TaskStatus::InProgress,
                task::TaskStatus::Overdue => TaskStatus::Overdue,
                task::TaskStatus::Completed => TaskStatus::Completed,
            },
            completed_count: task.progress.completed_count,
            target: task.progress.target,
            due_at: task.due_at.timestamp_millis(),
            is_completion_queued: task.is_completion_queued,
        }
    }
}

#[derive(Debug)]
pub struct TaskList {
    pub tasks: Vec<Task>,
    pub server_time: i64,
    pub is_from_cache: bool,
}

impl From<Timestamped<Vec<task::Task>>> for TaskList {
    fn from(list: Timestamped<Vec<task::Task>>) -> Self {
        Self {
            tasks: list.value.into_iter().map(Into::into).collect(),
            server_time: list.server_time.timestamp_millis(),
            is_from_cache: list.is_from_cache,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum TaskItemState {
    NotFilled,
    Rejected,
    OnPhone,
    PhotoPending,
    OnServer(ServerStatus),
}

pub struct TaskItem {
    pub commodity_id: String,
    pub name: String,
    pub unit: String,
    pub state: TaskItemState,
    pub price: Option<i64>,
    pub local_id: Option<String>,
    pub server_id: Option<String>,
}

impl std::fmt::Debug for TaskItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TaskItem({:?})", self.state)
    }
}

#[derive(Debug)]
pub struct TaskDetail {
    pub task: Task,
    pub items: Vec<TaskItem>,
}

impl From<Timestamped<task::TaskDetail>> for TaskDetail {
    fn from(detail: Timestamped<task::TaskDetail>) -> Self {
        let items = detail.value.items.into_iter().map(|item| TaskItem {
            commodity_id: item.commodity_id,
            name: item.name,
            unit: item.unit,
            state: match item.state {
                task::TaskItemState::NotFilled => TaskItemState::NotFilled,
                task::TaskItemState::Rejected => TaskItemState::Rejected,
                task::TaskItemState::OnPhone => TaskItemState::OnPhone,
                task::TaskItemState::PhotoPending => TaskItemState::PhotoPending,
                task::TaskItemState::OnServer(status) => TaskItemState::OnServer(status.into()),
            },
            price: item.price,
            local_id: item.local_id.map(|id| id.to_string()),
            server_id: item.server_id,
        });
        Self {
            items: items.collect(),
            task: detail.value.task.into(),
        }
    }
}

pub struct Profile {
    pub name: String,
    pub regency_code: Option<String>,
    pub regency_name: Option<String>,
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Profile")
    }
}

impl Sdk {
    /// `None` when the tasks were never loaded.
    pub async fn cached_tasks(&self) -> Result<Option<TaskList>, SdkException> {
        let list = self.composition.load_my_tasks.cached(&self.vault).await?;
        Ok(list.map(Into::into))
    }

    pub async fn load_tasks(&self) -> Result<TaskList, SdkException> {
        Ok(self.composition.load_my_tasks.execute(&self.vault).await?.into())
    }

    pub async fn cached_task_detail(&self, task_id: String) -> Result<Option<TaskDetail>, SdkException> {
        let use_case = &self.composition.load_task_detail;
        Ok(use_case.cached(&self.vault, &task_id).await?.map(Into::into))
    }

    pub async fn load_task_detail(&self, task_id: String) -> Result<TaskDetail, SdkException> {
        let use_case = &self.composition.load_task_detail;
        Ok(use_case.execute(&self.vault, &task_id).await?.into())
    }

    /// Works offline; sent after all prices of the task.
    pub async fn complete_task(&self, task_id: String) -> Result<(), SdkException> {
        Ok(self
            .composition
            .complete_task
            .execute(&self.vault, &task_id)
            .await?)
    }

    pub async fn load_profile(&self) -> Result<Option<Profile>, SdkException> {
        let profile = self.composition.load_profile.execute(&self.vault).await?;
        Ok(profile.map(|profile| Profile {
            name: profile.name,
            regency_code: profile.regency_code,
            regency_name: profile.regency_name,
        }))
    }
}

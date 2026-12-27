use chrono::{DateTime, Utc};

/// Work of the officer in one month. A percentage is `None` while there is nothing to count, which is not 0%.
#[derive(Debug, Clone, PartialEq)]
pub struct Performance {
    /// `2026-12`.
    pub month: String,
    pub sent_entries: i64,
    pub completed_tasks_percent: Option<f64>,
    pub on_time_percent: Option<f64>,
    pub accepted_entries_percent: Option<f64>,
    pub updated_at: DateTime<Utc>,
}

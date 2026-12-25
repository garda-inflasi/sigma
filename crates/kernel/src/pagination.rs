//! Pagination request/response primitives shared across read models and repositories.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pagination {
    pub limit: u32,
    pub offset: u64,
}

impl Default for Pagination {
    fn default() -> Self {
        Self { limit: 50, offset: 0 }
    }
}

impl Pagination {
    pub fn clamped(limit: u32, offset: u64, max_limit: u32) -> Self {
        Self {
            limit: limit.clamp(1, max_limit.max(1)),
            offset,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
    pub next_cursor: Option<String>,
}

impl<T> Page<T> {
    pub fn new(items: Vec<T>, total: u64, next_cursor: Option<String>) -> Self {
        Self {
            items,
            total,
            next_cursor,
        }
    }
}

/// Position after a row in a list ordered by time and id.
pub fn encode_cursor(at: DateTime<Utc>, id: &str) -> String {
    format!("{}.{id}", at.timestamp_micros())
}

/// `Ok(None)` without a cursor, an error for one this API did not issue.
pub fn decode_cursor<T: std::str::FromStr>(raw: Option<&str>) -> Result<Option<(DateTime<Utc>, T)>, KernelError> {
    let Some(raw) = raw.filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    raw.split_once('.')
        .and_then(|(at, id)| Some((DateTime::from_timestamp_micros(at.parse().ok()?)?, id.parse().ok()?)))
        .map(Some)
        .ok_or_else(|| KernelError::Validation("cursor tidak valid".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursors_round_trip_and_reject_foreign_text() {
        let at = DateTime::from_timestamp_micros(1_798_160_433_123_456).unwrap();
        assert_eq!(decode_cursor::<i64>(Some(&encode_cursor(at, "42"))).unwrap(), Some((at, 42)));
        assert_eq!(decode_cursor::<i64>(None).unwrap(), None);
        for bad in ["42", "x.42", "1.x", "."] {
            assert!(decode_cursor::<i64>(Some(bad)).is_err(), "{bad}");
        }
    }
}

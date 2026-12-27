//! What the officer recorded, wherever it is now.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::location::LocationSource;
use crate::domain::price::PriceType;
use crate::domain::queued_entry::{QueuedEntry, ServerStatus};
use crate::domain::sync_queue::{EntryState, PhotoState};

/// Whether `id` can be an id of the server. It becomes part of an address, and it may come from a notification.
pub fn is_server_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

/// One price in the history, on this phone, on the server, or both.
#[derive(Clone, PartialEq)]
pub struct HistoryEntry {
    /// `None` when it was not recorded with this app.
    pub local_id: Option<Uuid>,
    /// `None` until it was sent.
    pub server_id: Option<String>,
    pub market_id: String,
    pub market_name: String,
    pub commodity_id: String,
    pub commodity_name: String,
    pub price_type: PriceType,
    pub price: i64,
    pub recorded_at: DateTime<Utc>,
    /// Latitude and longitude.
    pub point: Option<(f64, f64)>,
    pub state: EntryState,
    pub photo_state: PhotoState,
    pub server_status: Option<ServerStatus>,
    /// Photo that still waits on this phone.
    pub photo_file: Option<String>,
    pub has_server_photo: bool,
    pub rejection_reason: Option<String>,
    /// Its price or photo is only on this phone.
    pub is_unsent: bool,
}

impl std::fmt::Debug for HistoryEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HistoryEntry({:?}, {:?})", self.server_id, self.state)
    }
}

impl From<&QueuedEntry> for HistoryEntry {
    fn from(entry: &QueuedEntry) -> Self {
        let problem = entry.problem.as_ref().map(|problem| problem.message.clone());
        Self {
            local_id: Some(entry.local_id),
            server_id: entry.server.as_ref().map(|server| server.id.clone()),
            market_id: entry.market_id.clone(),
            market_name: entry.market_name.clone(),
            commodity_id: entry.commodity_id.clone(),
            commodity_name: entry.commodity_name.clone(),
            price_type: entry.price_type,
            price: entry.current_price().rupiah(),
            recorded_at: entry.recorded_at,
            point: entry.location.map(|location| location.point()),
            state: entry.state,
            photo_state: entry.photo_state,
            server_status: entry.server.as_ref().map(|server| server.status),
            photo_file: entry.photo_file.clone(),
            has_server_photo: entry.photo_state == PhotoState::Uploaded,
            rejection_reason: problem.filter(|_| entry.state == EntryState::Rejected),
            is_unsent: entry.is_unsent(),
        }
    }
}

impl HistoryEntry {
    fn is_same(&self, other: &Self) -> bool {
        (self.local_id.is_some() && self.local_id == other.local_id)
            || (self.server_id.is_some() && self.server_id == other.server_id)
    }

    /// Adds what only the server knows about an entry of this phone.
    pub fn complete_with(mut self, server: &Self) -> Self {
        if self.server_status == Some(ServerStatus::Rejected) {
            self.rejection_reason = self.rejection_reason.or_else(|| server.rejection_reason.clone());
        }
        self.has_server_photo |= server.has_server_photo;
        self.point = self.point.or(server.point);
        self.server_id = self.server_id.or_else(|| server.server_id.clone());
        self
    }
}

/// Puts the entries of this phone into the list of the server, newest first. An entry in both appears once.
///
/// `loaded_until` is the oldest moment the list covers; `None` when nothing older exists or can be loaded. What was sent
/// before it appears together with its page, so scrolling never inserts rows above the officer.
pub fn merge(
    local: Vec<HistoryEntry>,
    mut server: Vec<HistoryEntry>,
    loaded_until: Option<DateTime<Utc>>,
) -> Vec<HistoryEntry> {
    for entry in local {
        match server.iter_mut().find(|known| known.is_same(&entry)) {
            Some(known) => *known = entry.complete_with(known),
            None if entry.is_unsent || loaded_until.is_none_or(|until| entry.recorded_at >= until) => {
                server.push(entry);
            }
            None => {}
        }
    }
    server.sort_by_key(|entry| std::cmp::Reverse(entry.recorded_at));
    server
}

#[derive(Clone, PartialEq, Eq)]
pub struct PriceChange {
    pub price: i64,
    pub changed_at: DateTime<Utc>,
}

impl std::fmt::Debug for PriceChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PriceChange({})", self.changed_at)
    }
}

/// What happened to an entry after it left the phone. Empty until the server told.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EntryTimeline {
    pub received_at: Option<DateTime<Utc>>,
    /// When the status it has now was given.
    pub decided_at: Option<DateTime<Utc>>,
    /// Without the first price.
    pub price_changes: Vec<PriceChange>,
}

#[derive(Clone, PartialEq)]
pub struct EntryDetail {
    pub entry: HistoryEntry,
    pub unit: Option<String>,
    pub accuracy_meters: Option<f64>,
    pub location_source: Option<LocationSource>,
    pub distance_meters: Option<i64>,
    /// `None` without a location, or when this phone does not know the market.
    pub is_in_area: Option<bool>,
    pub timeline: EntryTimeline,
}

impl std::fmt::Debug for EntryDetail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EntryDetail({:?})", self.entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_cannot_lead_to_another_address() {
        assert!(is_server_id("8812") && is_server_id("0190a5b2-7c1e"));
        for id in ["", "1/foto", "..", "1?x=1", "1#", "%2e", "é", &"1".repeat(65)] {
            assert!(!is_server_id(id), "{id}");
        }
    }
}

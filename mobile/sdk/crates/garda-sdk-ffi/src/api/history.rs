use garda_sdk::application::usecases::{load_entry_detail, load_history, load_photo};
use garda_sdk::domain::history;

use super::error::SdkException;
use super::price::{EntryState, LocationSource, PhotoState, PriceType, ServerStatus, parse_id};
use super::sdk::Sdk;

#[derive(Debug, Clone, Copy)]
pub enum HistoryFilter {
    All,
    /// Refused by the validator.
    Rejected,
}

impl From<HistoryFilter> for load_history::HistoryFilter {
    fn from(filter: HistoryFilter) -> Self {
        match filter {
            HistoryFilter::All => Self::All,
            HistoryFilter::Rejected => Self::Rejected,
        }
    }
}

/// Times are milliseconds since 1970.
pub struct HistoryEntry {
    pub local_id: Option<String>,
    pub server_id: Option<String>,
    pub market_id: String,
    pub market_name: String,
    pub commodity_id: String,
    pub commodity_name: String,
    pub price_type: PriceType,
    pub price: i64,
    pub recorded_at: i64,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub state: EntryState,
    pub photo_state: PhotoState,
    pub server_status: Option<ServerStatus>,
    /// Of the photo that still waits on this phone.
    pub photo_path: Option<String>,
    pub has_server_photo: bool,
    pub rejection_reason: Option<String>,
    pub is_unsent: bool,
}

impl std::fmt::Debug for HistoryEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HistoryEntry({:?}, {:?})", self.server_id, self.state)
    }
}

impl HistoryEntry {
    fn new(entry: history::HistoryEntry, photo_path: impl Fn(&str) -> String) -> Self {
        Self {
            local_id: entry.local_id.map(|id| id.to_string()),
            server_id: entry.server_id,
            market_id: entry.market_id,
            market_name: entry.market_name,
            commodity_id: entry.commodity_id,
            commodity_name: entry.commodity_name,
            price_type: entry.price_type.into(),
            price: entry.price,
            recorded_at: entry.recorded_at.timestamp_millis(),
            latitude: entry.point.map(|point| point.0),
            longitude: entry.point.map(|point| point.1),
            state: entry.state.into(),
            photo_state: entry.photo_state.into(),
            server_status: entry.server_status.map(Into::into),
            photo_path: entry.photo_file.as_deref().map(photo_path),
            has_server_photo: entry.has_server_photo,
            rejection_reason: entry.rejection_reason,
            is_unsent: entry.is_unsent,
        }
    }
}

#[derive(Debug)]
pub struct History {
    /// Newest first.
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
    /// `None` when the list was never loaded.
    pub server_time: Option<i64>,
    pub is_from_cache: bool,
}

pub struct PriceChange {
    pub price: i64,
    pub changed_at: i64,
}

impl std::fmt::Debug for PriceChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PriceChange")
    }
}

#[derive(Debug)]
pub struct EntryDetail {
    pub entry: HistoryEntry,
    pub unit: Option<String>,
    pub accuracy_meters: Option<f64>,
    pub location_source: Option<LocationSource>,
    pub distance_meters: Option<i64>,
    pub is_in_area: Option<bool>,
    /// By the server.
    pub received_at: Option<i64>,
    /// When it got the status it has now.
    pub decided_at: Option<i64>,
    pub price_changes: Vec<PriceChange>,
}

/// Either id finds the entry; the local one is preferred.
fn key(
    local_id: Option<String>,
    server_id: Option<String>,
) -> Result<load_entry_detail::EntryKey, SdkException> {
    Ok(match local_id {
        Some(id) => load_entry_detail::EntryKey::Local(parse_id(&id)?),
        None => load_entry_detail::EntryKey::Server(server_id.unwrap_or_default()),
    })
}

impl Sdk {
    async fn describe_history(&self, history: load_history::History) -> Result<History, SdkException> {
        let (_, storage) = self.composition.sessions.storage(&self.vault).await?;
        let entries = history.entries.into_iter();
        Ok(History {
            entries: entries
                .map(|entry| HistoryEntry::new(entry, |name| storage.photo_path(name)))
                .collect(),
            has_more: history.has_more,
            server_time: history.server_time.map(|time| time.timestamp_millis()),
            is_from_cache: history.is_from_cache,
        })
    }

    async fn describe_detail(&self, detail: history::EntryDetail) -> Result<EntryDetail, SdkException> {
        let (_, storage) = self.composition.sessions.storage(&self.vault).await?;
        let timeline = detail.timeline;
        let changes = timeline.price_changes.into_iter().map(|change| PriceChange {
            price: change.price,
            changed_at: change.changed_at.timestamp_millis(),
        });
        Ok(EntryDetail {
            entry: HistoryEntry::new(detail.entry, |name| storage.photo_path(name)),
            unit: detail.unit,
            accuracy_meters: detail.accuracy_meters,
            location_source: detail.location_source.map(Into::into),
            distance_meters: detail.distance_meters,
            is_in_area: detail.is_in_area,
            received_at: timeline.received_at.map(|time| time.timestamp_millis()),
            decided_at: timeline.decided_at.map(|time| time.timestamp_millis()),
            price_changes: changes.collect(),
        })
    }

    /// Entries of this phone and those loaded before, without asking the server.
    pub async fn cached_history(&self, filter: HistoryFilter) -> Result<History, SdkException> {
        let use_case = &self.composition.load_history;
        let history = use_case.cached(&self.vault, filter.into()).await?;
        self.describe_history(history).await
    }

    /// Loads the newest page again; older pages stay.
    pub async fn load_history(&self, filter: HistoryFilter) -> Result<History, SdkException> {
        let use_case = &self.composition.load_history;
        let history = use_case.execute(&self.vault, filter.into()).await?;
        self.describe_history(history).await
    }

    pub async fn load_more_history(&self, filter: HistoryFilter) -> Result<History, SdkException> {
        let use_case = &self.composition.load_history;
        let history = use_case.load_more(&self.vault, filter.into()).await?;
        self.describe_history(history).await
    }

    /// `None` when this phone never saw the entry.
    pub async fn cached_entry_detail(
        &self,
        local_id: Option<String>,
        server_id: Option<String>,
    ) -> Result<Option<EntryDetail>, SdkException> {
        let use_case = &self.composition.load_entry_detail;
        let detail = use_case.cached(&self.vault, &key(local_id, server_id)?).await?;
        Ok(match detail {
            Some(detail) => Some(self.describe_detail(detail).await?),
            None => None,
        })
    }

    pub async fn load_entry_detail(
        &self,
        local_id: Option<String>,
        server_id: Option<String>,
    ) -> Result<EntryDetail, SdkException> {
        let use_case = &self.composition.load_entry_detail;
        let detail = use_case.execute(&self.vault, &key(local_id, server_id)?).await?;
        self.describe_detail(detail).await
    }

    /// Photo of an entry on the server. `None` when it has none.
    pub async fn load_photo(
        &self,
        server_id: String,
        is_thumbnail: bool,
    ) -> Result<Option<Vec<u8>>, SdkException> {
        let size = if is_thumbnail {
            load_photo::PhotoSize::Thumbnail
        } else {
            load_photo::PhotoSize::Full
        };
        let use_case = &self.composition.load_photo;
        Ok(use_case.execute(&self.vault, &server_id, size).await?)
    }
}

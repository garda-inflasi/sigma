use garda_sdk::application::usecases::save_price;
use garda_sdk::domain::error::SdkError;
use garda_sdk::domain::price::PriceAmount;
use garda_sdk::domain::{location, price, queued_entry, sync_queue};

use super::error::SdkException;
use super::sdk::Sdk;

#[derive(Debug, Clone, Copy)]
pub enum PriceType {
    Retail,
    Producer,
}

impl From<PriceType> for price::PriceType {
    fn from(price_type: PriceType) -> Self {
        match price_type {
            PriceType::Retail => Self::Retail,
            PriceType::Producer => Self::Producer,
        }
    }
}

impl From<price::PriceType> for PriceType {
    fn from(price_type: price::PriceType) -> Self {
        match price_type {
            price::PriceType::Retail => Self::Retail,
            price::PriceType::Producer => Self::Producer,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum LocationSource {
    Gps,
    Network,
    Simulated,
}

impl From<location::LocationSource> for LocationSource {
    fn from(source: location::LocationSource) -> Self {
        match source {
            location::LocationSource::Gps => Self::Gps,
            location::LocationSource::Network => Self::Network,
            location::LocationSource::Simulated => Self::Simulated,
        }
    }
}

pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_meters: f64,
    pub source: LocationSource,
}

impl std::fmt::Debug for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Location({:?})", self.source)
    }
}

impl TryFrom<Location> for location::Location {
    type Error = SdkError;
    fn try_from(from: Location) -> Result<Self, SdkError> {
        let source = match from.source {
            LocationSource::Gps => location::LocationSource::Gps,
            LocationSource::Network => location::LocationSource::Network,
            LocationSource::Simulated => location::LocationSource::Simulated,
        };
        Self::new(from.latitude, from.longitude, from.accuracy_meters, source)
    }
}

impl From<location::Location> for Location {
    fn from(from: location::Location) -> Self {
        Self {
            latitude: from.latitude,
            longitude: from.longitude,
            accuracy_meters: from.accuracy_meters,
            source: from.source.into(),
        }
    }
}

pub struct NewPriceEntry {
    pub market_id: String,
    pub commodity_id: String,
    pub price_type: PriceType,
    pub price: i64,
    pub location: Option<Location>,
    pub task_id: Option<String>,
    /// Compressed photo. It is copied, so the caller deletes it afterwards.
    pub photo_path: Option<String>,
    /// Local id of the entry to change. Without it, today's entry for the same thing is replaced.
    pub replaces: Option<String>,
}

impl std::fmt::Debug for NewPriceEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NewPriceEntry(photo: {})", self.photo_path.is_some())
    }
}

#[derive(Debug, Clone, Copy)]
pub enum EntryState {
    Pending,
    Sending,
    PhotoPending,
    Done,
    Conflict,
    Rejected,
}

impl From<sync_queue::EntryState> for EntryState {
    fn from(state: sync_queue::EntryState) -> Self {
        match state {
            sync_queue::EntryState::Pending => Self::Pending,
            sync_queue::EntryState::Sending => Self::Sending,
            sync_queue::EntryState::PhotoPending => Self::PhotoPending,
            sync_queue::EntryState::Done => Self::Done,
            sync_queue::EntryState::Conflict => Self::Conflict,
            sync_queue::EntryState::Rejected => Self::Rejected,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PhotoState {
    None,
    Local,
    WaitingForWifi,
    Failed,
    Uploaded,
}

impl From<sync_queue::PhotoState> for PhotoState {
    fn from(state: sync_queue::PhotoState) -> Self {
        match state {
            sync_queue::PhotoState::None => Self::None,
            sync_queue::PhotoState::Local => Self::Local,
            sync_queue::PhotoState::WaitingForWifi => Self::WaitingForWifi,
            sync_queue::PhotoState::Failed => Self::Failed,
            sync_queue::PhotoState::Uploaded => Self::Uploaded,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum ServerStatus {
    Draft,
    Submitted,
    Validated,
    Published,
    Rejected,
    Conflict,
}

impl From<queued_entry::ServerStatus> for ServerStatus {
    fn from(status: queued_entry::ServerStatus) -> Self {
        match status {
            queued_entry::ServerStatus::Draft => Self::Draft,
            queued_entry::ServerStatus::Submitted => Self::Submitted,
            queued_entry::ServerStatus::Validated => Self::Validated,
            queued_entry::ServerStatus::Published => Self::Published,
            queued_entry::ServerStatus::Rejected => Self::Rejected,
            queued_entry::ServerStatus::Conflict => Self::Conflict,
        }
    }
}

/// What to compare with when another officer sent a different price.
pub struct Conflict {
    pub other_price: Option<i64>,
    pub other_recorded_at: Option<i64>,
    pub median: Option<i64>,
    /// False when only the price can be changed.
    pub accepts_note: bool,
}

impl std::fmt::Debug for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Conflict")
    }
}

/// Times are milliseconds since 1970.
pub struct QueuedEntry {
    pub local_id: String,
    pub server_id: Option<String>,
    pub market_id: String,
    pub market_name: String,
    pub commodity_id: String,
    pub commodity_name: String,
    pub unit: String,
    pub price_type: PriceType,
    pub price: i64,
    pub recorded_at: i64,
    pub location: Option<Location>,
    pub task_id: Option<String>,
    pub state: EntryState,
    pub photo_state: PhotoState,
    /// Of the photo that still waits on this phone.
    pub photo_path: Option<String>,
    pub server_status: Option<ServerStatus>,
    pub conflict: Option<Conflict>,
    /// Why something was not accepted.
    pub problem: Option<String>,
}

impl std::fmt::Debug for QueuedEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "QueuedEntry({}, {:?})", self.local_id, self.state)
    }
}

impl QueuedEntry {
    pub(crate) fn new(entry: queued_entry::QueuedEntry, photo_path: impl Fn(&str) -> String) -> Self {
        let price = entry.current_price().rupiah();
        Self {
            local_id: entry.local_id.to_string(),
            market_id: entry.market_id,
            market_name: entry.market_name,
            commodity_id: entry.commodity_id,
            commodity_name: entry.commodity_name,
            unit: entry.unit,
            price_type: entry.price_type.into(),
            price,
            recorded_at: entry.recorded_at.timestamp_millis(),
            location: entry.location.map(Into::into),
            task_id: entry.task_id,
            state: entry.state.into(),
            photo_state: entry.photo_state.into(),
            photo_path: entry.photo_file.as_deref().map(photo_path),
            server_status: entry.server.as_ref().map(|server| server.status.into()),
            server_id: entry.server.map(|server| server.id),
            conflict: entry.conflict.map(|conflict| Conflict {
                other_price: conflict.comparison.as_ref().map(|other| other.price),
                other_recorded_at: conflict
                    .comparison
                    .map(|other| other.recorded_at.timestamp_millis()),
                median: conflict.median,
                accepts_note: conflict.accepts_note,
            }),
            problem: entry.problem.map(|problem| problem.message),
        }
    }
}

#[derive(Debug)]
pub struct SavedPrice {
    pub entry: QueuedEntry,
    /// The clock of the phone is so far ahead that the server will refuse the price.
    pub is_clock_ahead: bool,
}

pub(crate) fn parse_id(id: &str) -> Result<garda_sdk::Uuid, SdkError> {
    id.parse().map_err(|_| SdkError::server(404, "TIDAK_DITEMUKAN"))
}

impl Sdk {
    pub(crate) async fn describe(
        &self,
        entry: queued_entry::QueuedEntry,
    ) -> Result<QueuedEntry, SdkException> {
        let (_, storage) = self.composition.sessions.storage(&self.vault).await?;
        Ok(QueuedEntry::new(entry, |name| storage.photo_path(name)))
    }

    /// Never waits for the network. An error with the screen `kode-etik` means it must be accepted first.
    pub async fn save_price(&self, entry: NewPriceEntry) -> Result<SavedPrice, SdkException> {
        let new = save_price::NewPriceEntry {
            market_id: entry.market_id,
            commodity_id: entry.commodity_id,
            price_type: entry.price_type.into(),
            price: entry.price,
            location: entry.location.map(TryInto::try_into).transpose()?,
            task_id: entry.task_id,
            photo_path: entry.photo_path.map(Into::into),
            replaces: entry.replaces.as_deref().map(parse_id).transpose()?,
        };
        let saved = self.composition.save_price.execute(&self.vault, new).await?;
        Ok(SavedPrice {
            entry: self.describe(saved.entry).await?,
            is_clock_ahead: saved.is_clock_ahead,
        })
    }

    /// Changes a price that was not decided yet. Without a signal, only the last change is sent later.
    pub async fn change_price(
        &self,
        local_id: String,
        price: i64,
        reason: String,
    ) -> Result<QueuedEntry, SdkException> {
        let price = PriceAmount::new(price)?;
        let use_case = &self.composition.change_price;
        let entry = use_case
            .execute(&self.vault, parse_id(&local_id)?, price, &reason)
            .await?;
        self.describe(entry).await
    }

    /// Fetches an entry that is only on the server, so it can be changed here.
    pub async fn open_server_entry(&self, server_id: String) -> Result<QueuedEntry, SdkException> {
        let entry = self
            .composition
            .change_price
            .open(&self.vault, &server_id)
            .await?;
        self.describe(entry).await
    }

    /// Keeps the price and explains to the validator why it differs.
    pub async fn add_conflict_note(
        &self,
        local_id: String,
        note: String,
    ) -> Result<QueuedEntry, SdkException> {
        let use_case = &self.composition.add_conflict_note;
        let entry = use_case.execute(&self.vault, parse_id(&local_id)?, &note).await?;
        self.describe(entry).await
    }
}

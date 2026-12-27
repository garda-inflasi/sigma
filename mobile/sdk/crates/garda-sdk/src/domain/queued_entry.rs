use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::domain::conflict::{Conflict, ConflictResolution};
use crate::domain::location::Location;
use crate::domain::price::{PriceAmount, PriceType};
use crate::domain::sync_queue::{EntryState, PhotoState, QueueEvent, next_state};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServerStatus {
    /// Sent back by the validator.
    Draft,
    Submitted,
    Validated,
    Published,
    Rejected,
    Conflict,
}

impl ServerStatus {
    /// The validator has decided, so the price can no longer change.
    pub fn is_decided(self) -> bool {
        matches!(self, Self::Validated | Self::Published | Self::Rejected)
    }
}

/// What the server knows about an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerCopy {
    pub id: String,
    pub version: i32,
    pub status: ServerStatus,
    /// Server time of the answer. Newer than a cached task list, that list does not count this entry yet.
    pub stored_at: DateTime<Utc>,
}

/// Why something was not accepted, in words for the officer.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}

impl std::fmt::Debug for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Problem({})", self.code)
    }
}

/// A price recorded on this phone, from saving until the server has it.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedEntry {
    /// Also the idempotency key, so it never changes.
    pub local_id: Uuid,
    pub market_id: String,
    pub market_name: String,
    pub commodity_id: String,
    pub commodity_name: String,
    pub unit: String,
    pub price_type: PriceType,
    /// The price as it was first recorded. A later one is in `resolution` until the server has it.
    pub price: PriceAmount,
    pub recorded_at: DateTime<Utc>,
    pub location: Option<Location>,
    pub task_id: Option<String>,
    pub state: EntryState,
    pub photo_state: PhotoState,
    /// File in the photo folder of the account.
    pub photo_file: Option<String>,
    /// It was sent without a clear answer, so the server may have it. Its content must stay the same until that is known.
    pub may_be_stored: bool,
    /// Whether that first request said a photo would follow. Part of the content that must stay the same.
    pub is_photo_announced: bool,
    pub server: Option<ServerCopy>,
    pub resolution: Option<ConflictResolution>,
    /// The resolution that was sent without a clear answer. It is settled before a newer one, because it may already have
    /// raised the version.
    pub unanswered: Option<ConflictResolution>,
    pub conflict: Option<Conflict>,
    pub problem: Option<Problem>,
}

impl std::fmt::Debug for QueuedEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "QueuedEntry({}, {:?}, {:?})",
            self.local_id, self.state, self.photo_state
        )
    }
}

/// Western Indonesia Time, which decides what "today" is.
pub fn local_day(time: DateTime<Utc>) -> NaiveDate {
    let offset = FixedOffset::east_opt(7 * 3600);
    offset.map_or_else(
        || time.date_naive(),
        |offset| time.with_timezone(&offset).date_naive(),
    )
}

impl QueuedEntry {
    /// The price the officer means now, also when the server does not have it yet.
    pub fn current_price(&self) -> PriceAmount {
        match &self.resolution {
            Some(ConflictResolution::ChangePrice { price, .. }) => *price,
            _ => self.price,
        }
    }

    /// False when the event means nothing in this state.
    pub fn apply(&mut self, event: QueueEvent) -> bool {
        let Some((state, photo_state)) = next_state(self.state, self.photo_state, event) else {
            return false;
        };
        (self.state, self.photo_state) = (state, photo_state);
        true
    }

    /// Freezes the content the server may receive now.
    pub fn start_sending(&mut self) -> bool {
        if !self.apply(QueueEvent::SendStarted) {
            return false;
        }
        if !self.may_be_stored {
            self.may_be_stored = true;
            self.is_photo_announced = self.photo_state != PhotoState::None;
        }
        true
    }

    /// The server certainly does not have it, so a change made in the meantime simply becomes its content.
    pub fn is_surely_not_stored(&mut self) {
        self.may_be_stored = false;
        if let Some(ConflictResolution::ChangePrice { price, .. }) = &self.resolution {
            self.price = *price;
            self.resolution = None;
        }
    }

    /// Its price or photo is only on this phone. Refused entries count: they would be lost with the phone too.
    pub fn is_unsent(&self) -> bool {
        match self.state {
            EntryState::Done => false,
            EntryState::Conflict => self.photo_state.is_waiting(),
            _ => true,
        }
    }

    /// The photo can go: its price is on the server.
    pub fn has_photo_to_send(&self) -> bool {
        self.server.is_some()
            && matches!(self.state, EntryState::PhotoPending | EntryState::Conflict)
            && matches!(self.photo_state, PhotoState::Local | PhotoState::WaitingForWifi)
    }

    /// The entry a second price for the same thing on the same day replaces.
    pub fn is_same_record(
        &self,
        market_id: &str,
        commodity_id: &str,
        price_type: PriceType,
        recorded_at: DateTime<Utc>,
    ) -> bool {
        self.market_id == market_id
            && self.commodity_id == commodity_id
            && self.price_type == price_type
            && local_day(self.recorded_at) == local_day(recorded_at)
    }
}

/// Work besides prices, in the order it was asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedJob {
    /// Also the idempotency key.
    pub id: Uuid,
    pub kind: JobKind,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobKind {
    AcceptCodeOfConduct { version: String },
    CompleteTask { task_id: String, title: String },
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn a_day_starts_at_midnight_in_aceh() {
        let day = |hour| local_day(Utc.with_ymd_and_hms(2026, 12, 27, hour, 0, 0).unwrap()).to_string();
        assert_eq!((day(16).as_str(), day(17).as_str()), ("2026-12-27", "2026-12-28"));
    }
}

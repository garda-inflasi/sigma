use std::path::PathBuf;
use std::sync::Arc;

use chrono::Duration;
use uuid::Uuid;

use crate::application::ports::{Clock, LocalStorage, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{IS_ACCEPTANCE_REQUIRED, QueueEdit, SyncQueue, is_on};
use crate::application::usecases::change_price::change_entry;
use crate::application::usecases::load_code_of_conduct::LoadCodeOfConduct;
use crate::application::usecases::load_reference_data::LoadReferenceData;
use crate::domain::error::SdkError;
use crate::domain::location::Location;
use crate::domain::price::{PriceAmount, PriceType};
use crate::domain::queued_entry::{QueuedEntry, ServerStatus};
use crate::domain::sync_queue::{EntryState, PhotoState, QueueEvent};

/// The server refuses entries from further in the future.
const LARGEST_CLOCK_LEAD: Duration = Duration::minutes(5);

/// What the officer entered.
#[derive(Clone)]
pub struct NewPriceEntry {
    pub market_id: String,
    pub commodity_id: String,
    pub price_type: PriceType,
    pub price: i64,
    /// `None` without GPS: a made-up point would falsify the proof.
    pub location: Option<Location>,
    pub task_id: Option<String>,
    /// A compressed photo; the caller deletes it after saving.
    pub photo_path: Option<PathBuf>,
    /// The entry to change, e.g. from a conflict. Without it, an entry for the same thing today is replaced.
    pub replaces: Option<Uuid>,
}

impl std::fmt::Debug for NewPriceEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NewPriceEntry(photo: {})", self.photo_path.is_some())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SavedPrice {
    pub entry: QueuedEntry,
    /// The phone is so far ahead that the server will refuse the price.
    pub is_clock_ahead: bool,
}

/// Saves a price on this phone. Never waits for the network.
#[derive(Debug)]
pub struct SavePrice {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
    pub reference_data: Arc<LoadReferenceData>,
}

/// Whether prices must wait until the officer accepted the code of conduct.
pub(crate) fn is_acceptance_required(storage: &dyn LocalStorage) -> Result<bool, SdkError> {
    let known = LoadCodeOfConduct::known(storage)?;
    Ok(known.is_some_and(|code| code.accepted_at.is_none()) || is_on(storage, IS_ACCEPTANCE_REQUIRED)?)
}

impl SavePrice {
    pub async fn execute(&self, vault: &dyn TokenVault, new: NewPriceEntry) -> Result<SavedPrice, SdkError> {
        let price = PriceAmount::new(new.price)?;
        let (_, storage) = self.sessions.storage(vault).await?;
        if is_acceptance_required(&*storage)? {
            return Err(SdkError::server(422, "KODE_ETIK_BELUM"));
        }
        let photo_file = new.photo_path.as_ref().map(|_| format!("{}.jpg", Uuid::new_v4()));
        let missing = || SdkError::invalid_input("Data pasar belum diunduh. Sambungkan ke internet sekali.");
        let data = self.reference_data.cached(vault).await?.ok_or_else(missing)?;
        let result = self.queue.edit(&*storage, |edit| {
            // Under the lock of the queue, so cleaning up cannot take the photo for an orphan.
            if let (Some(source), Some(name)) = (&new.photo_path, &photo_file) {
                storage.import_photo(source, name)?;
            }
            let fresh = || -> Result<QueuedEntry, SdkError> {
                let market = data.market(&new.market_id).ok_or_else(missing)?;
                let commodity = data.commodity(&new.commodity_id).ok_or_else(missing)?;
                Ok(QueuedEntry {
                    local_id: Uuid::new_v4(),
                    market_id: market.id.clone(),
                    market_name: market.name.clone(),
                    commodity_id: commodity.id.clone(),
                    commodity_name: commodity.name.clone(),
                    unit: commodity.unit.clone(),
                    price_type: new.price_type,
                    price,
                    recorded_at: self.clock.now(),
                    location: new.location,
                    task_id: new.task_id.clone(),
                    state: EntryState::Pending,
                    photo_state: PhotoState::None,
                    photo_file: None,
                    may_be_stored: false,
                    is_photo_announced: false,
                    server: None,
                    resolution: None,
                    unanswered: None,
                    conflict: None,
                    problem: None,
                })
            };
            let mut entry = match self.replaced(edit, &new)? {
                Some(known) => self.changed(known, price, &new)?,
                None => fresh()?,
            };
            if let Some(name) = &photo_file {
                entry.photo_file = Some(name.clone());
                entry.apply(QueueEvent::PhotoReplaced);
            }
            edit.put(entry.clone());
            Ok(entry)
        });
        if let (Err(_), Some(name)) = (&result, &photo_file) {
            // Nothing half-done stays behind when the phone is full.
            let _ = storage.delete_photo(name);
        }
        Ok(SavedPrice {
            entry: result?,
            is_clock_ahead: self.sessions.clock_ahead() > LARGEST_CLOCK_LEAD,
        })
    }

    /// The entry that takes the new price. A refused one is recorded again under a new id instead.
    fn replaced(
        &self,
        edit: &mut QueueEdit<'_>,
        new: &NewPriceEntry,
    ) -> Result<Option<QueuedEntry>, SdkError> {
        let now = self.clock.now();
        let known = match new.replaces {
            Some(local_id) => edit.entry(local_id),
            None => edit
                .entries()
                .iter()
                .rfind(|entry| entry.is_same_record(&new.market_id, &new.commodity_id, new.price_type, now))
                .cloned(),
        };
        let Some(known) = known else { return Ok(None) };
        if known.state == EntryState::Rejected {
            edit.remove(known.local_id);
            return Ok(None);
        }
        let status = known.server.as_ref().map(|server| server.status);
        Ok((status != Some(ServerStatus::Rejected)).then_some(known))
    }

    fn changed(
        &self,
        mut entry: QueuedEntry,
        price: PriceAmount,
        new: &NewPriceEntry,
    ) -> Result<QueuedEntry, SdkError> {
        if entry.state == EntryState::Pending && entry.server.is_none() && !entry.may_be_stored {
            // Still only here, so it is simply recorded anew.
            entry.recorded_at = self.clock.now();
            entry.location = new.location.or(entry.location);
            entry.task_id = new.task_id.clone().or(entry.task_id);
        }
        change_entry(&mut entry, price, None)?;
        Ok(entry)
    }
}

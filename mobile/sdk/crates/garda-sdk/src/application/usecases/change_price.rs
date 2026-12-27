use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::SyncQueue;
use crate::contract::types::DetailDto;
use crate::domain::conflict::ConflictResolution;
use crate::domain::error::SdkError;
use crate::domain::location::{Location, LocationSource};
use crate::domain::price::PriceAmount;
use crate::domain::queued_entry::{QueuedEntry, ServerCopy, ServerStatus};
use crate::domain::sync_queue::{EntryState, PhotoState, QueueEvent};

/// Reason when the officer simply types a new price: the design has no field for one, the server demands it.
pub(crate) const DEFAULT_REASON: &str = "Diganti petugas dari layar Input";

/// Puts a new price on an entry. One that never left the phone just changes; otherwise only the last change is sent.
pub(crate) fn change_entry(
    entry: &mut QueuedEntry,
    price: PriceAmount,
    reason: Option<&str>,
) -> Result<(), SdkError> {
    if entry
        .server
        .as_ref()
        .is_some_and(|server| server.status.is_decided())
    {
        return Err(SdkError::server(409, "ENTRI_TERKUNCI"));
    }
    entry.problem = None;
    if entry.state == EntryState::Pending && entry.server.is_none() && !entry.may_be_stored {
        entry.price = price;
        return Ok(());
    }
    if entry.current_price() == price && entry.state != EntryState::Conflict {
        return Ok(());
    }
    let note = match &entry.resolution {
        Some(ConflictResolution::Note { text, .. }) if text.chars().count() >= 3 => Some(text.clone()),
        _ => None,
    };
    let reason = reason.map(str::to_owned).or(note);
    entry.resolution = Some(ConflictResolution::change_price(
        price,
        reason.as_deref().unwrap_or(DEFAULT_REASON),
    )?);
    // While the entry is on its way the change waits; the sync picks it up afterwards.
    entry.apply(QueueEvent::ChangeRequested);
    Ok(())
}

fn location_of(detail: &DetailDto) -> Option<Location> {
    let source = LocationSource::from_contract(detail.sumber_lokasi.as_deref()?)?;
    Location::new(detail.lat?, detail.lng?, detail.akurasi_m?, source).ok()
}

/// Changes a price the validator has not decided about.
#[derive(Debug)]
pub struct ChangePrice {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
}

impl ChangePrice {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        local_id: Uuid,
        price: PriceAmount,
        reason: &str,
    ) -> Result<QueuedEntry, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        self.queue.edit(&*storage, |edit| {
            let missing = || SdkError::server(404, "TIDAK_DITEMUKAN");
            let mut entry = edit.entry(local_id).ok_or_else(missing)?;
            change_entry(&mut entry, price, Some(reason))?;
            edit.put(entry.clone());
            Ok(entry)
        })
    }

    /// Brings an entry that is only on the server, e.g. recorded on another phone, to this one so it can be changed.
    pub async fn open(&self, vault: &dyn TokenVault, server_id: &str) -> Result<QueuedEntry, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let is_it = |entry: &QueuedEntry| entry.server.as_ref().is_some_and(|server| server.id == server_id);
        if let Some(entry) = storage.entries()?.into_iter().find(is_it) {
            return Ok(entry);
        }
        let request = ApiRequest::new(HttpMethod::Get, format!("/v1/harga/{server_id}"));
        let payload = self.sessions.request(vault, account_id, request).await?;
        let detail: DetailDto = payload.decode()?;
        let status = ServerStatus::from_contract(&detail.status);
        let location = location_of(&detail);
        let entry = QueuedEntry {
            local_id: detail
                .local_id
                .and_then(|id| id.parse().ok())
                .unwrap_or_else(Uuid::new_v4),
            market_id: detail.pasar.id,
            market_name: detail.pasar.nama,
            commodity_id: detail.komoditas.id,
            commodity_name: detail.komoditas.nama,
            unit: detail.satuan,
            price_type: (&detail.tipe).into(),
            price: PriceAmount::new(detail.harga.into())?,
            recorded_at: detail.dicatat_pada,
            location,
            task_id: None,
            state: if status == ServerStatus::Conflict {
                EntryState::Conflict
            } else {
                EntryState::Done
            },
            photo_state: if detail.ada_foto {
                PhotoState::Uploaded
            } else {
                PhotoState::None
            },
            photo_file: None,
            may_be_stored: true,
            is_photo_announced: false,
            server: Some(ServerCopy {
                id: detail.id,
                version: detail.versi,
                status,
                stored_at: detail.dicatat_pada,
            }),
            resolution: None,
            unanswered: None,
            conflict: None,
            problem: None,
        };
        self.queue.edit(&*storage, |edit| {
            // It may have been brought in while waiting for the server.
            if edit.entry(entry.local_id).is_none() {
                edit.put(entry.clone());
            }
            Ok(())
        })?;
        Ok(entry)
    }
}

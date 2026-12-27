use std::sync::Arc;

use serde::de::DeserializeOwned;
use uuid::Uuid;

use crate::application::ports::{ApiRequest, Clock, HttpMethod, LocalStorage, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{ServerNews, SyncQueue};
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, cached};
use crate::application::usecases::load_history::{from_contract, known_row};
use crate::application::usecases::load_reference_data::LoadReferenceData;
use crate::contract::types::{AsalDto, DetailDto, EntriSayaDto, LangkahDto, VersiDto};
use crate::domain::error::{RecoveryAction, SdkError};
use crate::domain::geofence::{distance_meters, is_within_radius};
use crate::domain::history::{EntryDetail, EntryTimeline, HistoryEntry, PriceChange, is_server_id};
use crate::domain::location::LocationSource;
use crate::domain::price::PriceAmount;
use crate::domain::queued_entry::{QueuedEntry, ServerStatus};
use crate::domain::reference_data::ReferenceData;

/// Which entry to show. One that was never sent has no server id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKey {
    Local(Uuid),
    Server(String),
}

fn missing() -> SdkError {
    SdkError::server(404, "TIDAK_DITEMUKAN")
}

fn source(part: &str, id: &str) -> String {
    format!("entry.{id}.{part}")
}

fn to_row(detail: &DetailDto) -> EntriSayaDto {
    EntriSayaDto {
        ada_foto: detail.ada_foto,
        alasan_penolakan: detail.alasan_penolakan.clone(),
        dalam_geofence: detail.dalam_geofence,
        dicatat_pada: detail.dicatat_pada,
        foto_thumb_url: detail.foto_thumb_url.clone(),
        harga: detail.harga,
        id: detail.id.clone(),
        komoditas: detail.komoditas.clone(),
        lat: detail.lat,
        lng: detail.lng,
        local_id: detail.local_id.clone(),
        pasar: detail.pasar.clone(),
        status: detail.status.clone(),
        tipe: detail.tipe.clone(),
        versi: detail.versi,
    }
}

/// Everything about one entry, from this phone and from the server.
#[derive(Debug)]
pub struct LoadEntryDetail {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
    pub reference_data: Arc<LoadReferenceData>,
}

impl LoadEntryDetail {
    /// What this phone knows. `None` when it never saw the entry.
    pub async fn cached(
        &self,
        vault: &dyn TokenVault,
        key: &EntryKey,
    ) -> Result<Option<EntryDetail>, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        let markets = self.reference_data.cached(vault).await?;
        read(&*storage, key, markets.as_deref())
    }

    /// Asks the server too, as far as there is a signal. An entry of somebody else is not found.
    pub async fn execute(&self, vault: &dyn TokenVault, key: &EntryKey) -> Result<EntryDetail, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let markets = self.reference_data.cached(vault).await?;
        let server_id = match key {
            EntryKey::Server(id) if is_server_id(id) => Some(id.clone()),
            EntryKey::Server(_) => return Err(missing()),
            EntryKey::Local(local_id) => find(&*storage, &EntryKey::Local(*local_id))?
                .and_then(|entry| entry.server)
                .map(|server| server.id),
        };
        if let Some(id) = &server_id {
            let reader = Reader {
                vault,
                account_id,
                storage: &*storage,
            };
            if let Err(error) = self.fetch(reader, id).await {
                let known = read(&*storage, key, markets.as_deref())?;
                return match known {
                    Some(known) if error.action == RecoveryAction::Retry => Ok(known),
                    _ => Err(error),
                };
            }
        }
        read(&*storage, key, markets.as_deref())?.ok_or_else(missing)
    }

    async fn fetch(&self, reader: Reader<'_>, id: &str) -> Result<(), SdkError> {
        let detail = self.part::<DetailDto>(reader, id, "detail", "").await?;
        let content = PriceAmount::new(detail.0.harga.into()).ok();
        let news = ServerNews {
            id,
            status: ServerStatus::from_contract(&detail.0.status),
            content: content.map(|price| (detail.0.versi, price)),
        };
        if let Some(told_at) = detail.1 {
            self.queue.learn(reader.storage, &[news], told_at)?;
        }
        // The rest only adds times, so the entry is shown without it when the signal is gone.
        let others = async {
            self.part::<Vec<LangkahDto>>(reader, id, "steps", "/riwayat")
                .await?;
            self.part::<Vec<VersiDto>>(reader, id, "versions", "/versi")
                .await?;
            self.part::<AsalDto>(reader, id, "origin", "/lineage").await
        };
        if let Err(error) = others.await {
            tracing::warn!(error = ?error, "timeline was not loaded");
        }
        Ok(())
    }

    /// The second value is the time of the answer, `None` when it comes from the cache.
    async fn part<T: DeserializeOwned>(
        &self,
        reader: Reader<'_>,
        id: &str,
        name: &str,
        suffix: &str,
    ) -> Result<(T, Option<chrono::DateTime<chrono::Utc>>), SdkError> {
        let fetch = CachedFetch {
            sessions: self.sessions.clone(),
            clock: self.clock.clone(),
        };
        let request = ApiRequest::new(HttpMethod::Get, format!("/v1/harga/{id}{suffix}"));
        let answer = fetch.execute::<T>(reader, &source(name, id), request).await?;
        let told_at = (!answer.is_from_cache).then_some(answer.server_time);
        Ok((answer.value, told_at))
    }
}

fn find(storage: &dyn LocalStorage, key: &EntryKey) -> Result<Option<QueuedEntry>, SdkError> {
    let is_it = |entry: &QueuedEntry| match key {
        EntryKey::Local(local_id) => entry.local_id == *local_id,
        EntryKey::Server(id) => entry.server.as_ref().is_some_and(|server| server.id == *id),
    };
    Ok(storage.entries()?.into_iter().find(is_it))
}

fn part<T: DeserializeOwned>(
    storage: &dyn LocalStorage,
    id: &str,
    name: &str,
) -> Result<Option<T>, SdkError> {
    Ok(cached::<T>(storage, &source(name, id))?.map(|known| known.value))
}

fn read(
    storage: &dyn LocalStorage,
    key: &EntryKey,
    markets: Option<&ReferenceData>,
) -> Result<Option<EntryDetail>, SdkError> {
    let local = find(storage, key)?;
    let id = match (key, &local) {
        (EntryKey::Server(id), _) => Some(id.clone()),
        (_, Some(entry)) => entry.server.as_ref().map(|server| server.id.clone()),
        _ => None,
    };
    let detail = match &id {
        Some(id) => part::<DetailDto>(storage, id, "detail")?,
        None => None,
    };
    let row = match (&detail, &id) {
        (Some(detail), _) => Some(to_row(detail)),
        (None, Some(id)) => known_row(storage, id)?,
        _ => None,
    };
    let on_server = row.as_ref().map(from_contract);
    let entry = match (&local, on_server) {
        (Some(local), Some(server)) => HistoryEntry::from(local).complete_with(&server),
        (Some(local), None) => local.into(),
        (None, Some(server)) => server,
        (None, None) => return Ok(None),
    };
    let location = local.as_ref().and_then(|entry| entry.location);
    let market = markets.and_then(|data| data.market(&entry.market_id));
    let measured = entry.point.zip(market).map(|(point, market)| {
        let distance = distance_meters(point, (market.latitude, market.longitude));
        (distance, is_within_radius(distance, market.radius_meters))
    });
    let judged = row.as_ref().filter(|_| entry.point.is_some());
    let detail = detail.as_ref();
    let source_name = detail.and_then(|detail| detail.sumber_lokasi.as_deref());
    Ok(Some(EntryDetail {
        unit: local
            .as_ref()
            .map(|entry| entry.unit.clone())
            .or_else(|| detail.map(|detail| detail.satuan.clone())),
        accuracy_meters: location
            .map(|location| location.accuracy_meters)
            .or_else(|| detail.and_then(|detail| detail.akurasi_m)),
        location_source: location
            .map(|location| location.source)
            .or_else(|| source_name.and_then(LocationSource::from_contract)),
        distance_meters: detail
            .and_then(|detail| detail.jarak_m)
            .or_else(|| measured.map(|(distance, _)| distance.round() as i64)),
        // The server decides; before it has the entry, the phone uses the same rule.
        is_in_area: judged
            .map(|row| row.dalam_geofence)
            .or_else(|| measured.map(|(_, is_inside)| is_inside)),
        timeline: match &id {
            Some(id) => timeline(storage, id, entry.server_status)?,
            None => EntryTimeline::default(),
        },
        entry,
    }))
}

fn timeline(
    storage: &dyn LocalStorage,
    id: &str,
    status: Option<ServerStatus>,
) -> Result<EntryTimeline, SdkError> {
    let steps = part::<Vec<LangkahDto>>(storage, id, "steps")?.unwrap_or_default();
    let mut versions = part::<Vec<VersiDto>>(storage, id, "versions")?.unwrap_or_default();
    // Versions also count new statuses; only a different price is a change.
    versions.dedup_by_key(|version| version.harga);
    Ok(EntryTimeline {
        received_at: part::<AsalDto>(storage, id, "origin")?.map(|origin| origin.diterima_pada),
        decided_at: steps
            .iter()
            .rfind(|step| Some(ServerStatus::from_contract(&step.status)) == status)
            .map(|step| step.waktu),
        price_changes: versions
            .iter()
            .skip(1)
            .map(|version| PriceChange {
                price: version.harga.into(),
                changed_at: version.diubah_pada,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::testing::{SignedIn, error, response, time};
    use crate::application::usecases::load_history::tests::{local, put, row};
    use crate::domain::error::ErrorKind;
    use crate::domain::location::Location;
    use crate::domain::queued_entry::ServerStatus;

    fn use_case(env: &SignedIn) -> LoadEntryDetail {
        LoadEntryDetail {
            sessions: env.sessions.clone(),
            queue: env.queue.clone(),
            clock: env.clock.clone(),
            reference_data: Arc::new(LoadReferenceData::new(env.sessions.clone(), env.clock.clone())),
        }
    }

    fn answer(path: &str) -> Value {
        let mut detail = row(1, "DITOLAK");
        detail["satuan"] = json!("kg");
        detail["akurasi_m"] = json!(6.0);
        detail["sumber_lokasi"] = json!("simulasi");
        detail["jarak_m"] = json!(35);
        detail["alasan_penolakan"] = json!("Foto buram");
        match path {
            "/v1/harga/h1" => detail,
            "/v1/harga/h1/riwayat" => json!([
                {"status": "DIAJUKAN", "waktu": time(2), "oleh": "Petugas"},
                {"status": "DITOLAK", "waktu": time(9), "oleh": "Validator", "alasan": "Foto buram"},
            ]),
            "/v1/harga/h1/versi" => json!([
                {"versi": 1, "harga": 9_000, "status": "DIAJUKAN", "aksi": "INPUT", "diubah_pada": time(2)},
                {"versi": 2, "harga": 10_001, "status": "DIAJUKAN", "aksi": "UBAH", "diubah_pada": time(4)},
                {"versi": 3, "harga": 10_001, "status": "DITOLAK", "aksi": "TOLAK", "diubah_pada": time(9)},
            ]),
            "/v1/harga/h1/lineage" => json!({"dicatat_pada": time(1), "diterima_pada": time(2)}),
            _ => panic!("unexpected {path}"),
        }
    }

    #[tokio::test]
    async fn the_server_adds_its_part_and_it_stays_for_later() {
        let env = SignedIn::with_server(|request| Ok(response(200, &json!({"data": answer(&request.path)}))));
        put(&env, local(1, Some("h1")));
        let key = EntryKey::Local(Uuid::from_u128(1));
        let before = use_case(&env).cached(&env.vault, &key).await.unwrap().unwrap();
        assert_eq!(before.entry.server_status, Some(ServerStatus::Submitted));
        let detail = use_case(&env).execute(&env.vault, &key).await.unwrap();
        assert_eq!(detail.entry.server_status, Some(ServerStatus::Rejected));
        assert_eq!(detail.entry.rejection_reason.as_deref(), Some("Foto buram"));
        assert_eq!(
            (detail.distance_meters, detail.is_in_area, detail.location_source),
            (Some(35), Some(true), Some(LocationSource::Simulated))
        );
        assert_eq!(
            detail.timeline,
            EntryTimeline {
                received_at: Some(time(2)),
                decided_at: Some(time(9)),
                price_changes: vec![PriceChange {
                    price: 10_001,
                    changed_at: time(4)
                }],
            }
        );
        for key in [key, EntryKey::Server("h1".into())] {
            let known = use_case(&env).cached(&env.vault, &key).await.unwrap().unwrap();
            assert_eq!(known, detail);
        }
    }

    #[tokio::test]
    async fn an_entry_that_was_never_sent_needs_no_signal() {
        let env = SignedIn::replying([]);
        let mut entry = local(1, None);
        entry.location = Some(Location::new(5.55, 95.32, 8.0, LocationSource::Gps).unwrap());
        put(&env, entry);
        let key = EntryKey::Local(Uuid::from_u128(1));
        let detail = use_case(&env).execute(&env.vault, &key).await.unwrap();
        assert!(detail.entry.is_unsent);
        assert_eq!(
            (detail.accuracy_meters, detail.timeline),
            (Some(8.0), EntryTimeline::default())
        );
    }

    /// R3
    #[tokio::test]
    async fn an_entry_of_somebody_else_is_not_found() {
        let env = SignedIn::with_server(|request| {
            assert_eq!(request.path, "/v1/harga/99");
            Ok(error(404, "TIDAK_DITEMUKAN"))
        });
        for id in ["99", "99/../../auth/me", ""] {
            let failure = use_case(&env)
                .execute(&env.vault, &EntryKey::Server(id.into()))
                .await
                .unwrap_err();
            assert_eq!(failure.message, "Data tidak ditemukan atau sudah dihapus.");
        }
        assert_eq!(env.transport.count_of("/v1/harga/99"), 1);
    }

    #[tokio::test]
    async fn without_a_signal_the_known_part_is_shown() {
        let env = SignedIn::with_server(|_| Err(ErrorKind::Network));
        put(&env, local(1, Some("h1")));
        let key = EntryKey::Local(Uuid::from_u128(1));
        let detail = use_case(&env).execute(&env.vault, &key).await.unwrap();
        assert_eq!(detail.entry.server_id.as_deref(), Some("h1"));
        let unknown = EntryKey::Server("77".into());
        assert_eq!(
            use_case(&env)
                .execute(&env.vault, &unknown)
                .await
                .unwrap_err()
                .kind,
            ErrorKind::Network
        );
    }
}

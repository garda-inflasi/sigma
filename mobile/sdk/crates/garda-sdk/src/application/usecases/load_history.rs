use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::application::ports::{ApiRequest, CacheEntry, Clock, HttpMethod, LocalStorage, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::{ServerNews, SyncQueue};
use crate::application::usecases::cached_fetch::{Reader, cached};
use crate::contract::types::EntriSayaDto;
use crate::domain::error::{RecoveryAction, SdkError};
use crate::domain::history::{HistoryEntry, merge};
use crate::domain::price::PriceAmount;
use crate::domain::queued_entry::ServerStatus;
use crate::domain::sync_queue::{EntryState, PhotoState};

const PAGE_SIZE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryFilter {
    All,
    /// Refused by the validator, also those the officer has not scrolled to yet.
    Rejected,
}

impl HistoryFilter {
    fn source(self) -> &'static str {
        match self {
            Self::All => "history",
            Self::Rejected => "history.rejected",
        }
    }

    fn accepts(self, entry: &HistoryEntry) -> bool {
        self == Self::All || entry.server_status == Some(ServerStatus::Rejected)
    }
}

/// The pages loaded so far, newest first.
#[derive(Clone, Default, Serialize, Deserialize)]
struct LoadedPages {
    rows: Vec<EntriSayaDto>,
    next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct History {
    /// Newest first.
    pub entries: Vec<HistoryEntry>,
    pub has_more: bool,
    /// Server time of the list; `None` when it was never loaded.
    pub server_time: Option<DateTime<Utc>>,
    pub is_from_cache: bool,
}

pub(crate) fn from_contract(row: &EntriSayaDto) -> HistoryEntry {
    let status = ServerStatus::from_contract(&row.status);
    HistoryEntry {
        local_id: row.local_id.as_ref().and_then(|id| id.parse().ok()),
        server_id: Some(row.id.clone()),
        market_id: row.pasar.id.clone(),
        market_name: row.pasar.nama.clone(),
        commodity_id: row.komoditas.id.clone(),
        commodity_name: row.komoditas.nama.clone(),
        price_type: (&row.tipe).into(),
        price: row.harga.into(),
        recorded_at: row.dicatat_pada,
        point: row.lat.zip(row.lng),
        state: if status == ServerStatus::Conflict {
            EntryState::Conflict
        } else {
            EntryState::Done
        },
        photo_state: if row.ada_foto {
            PhotoState::Uploaded
        } else {
            PhotoState::None
        },
        server_status: Some(status),
        photo_file: None,
        has_server_photo: row.ada_foto,
        rejection_reason: row.alasan_penolakan.clone(),
        is_unsent: false,
    }
}

/// An own entry on the server as this phone last saw it, wherever it was loaded.
pub(crate) fn known_row(
    storage: &dyn LocalStorage,
    server_id: &str,
) -> Result<Option<EntriSayaDto>, SdkError> {
    for filter in [HistoryFilter::All, HistoryFilter::Rejected] {
        let pages = cached::<LoadedPages>(storage, filter.source())?;
        let row = pages.and_then(|pages| pages.value.rows.into_iter().find(|row| row.id == server_id));
        if row.is_some() {
            return Ok(row);
        }
    }
    Ok(None)
}

/// Pages stay valid while newer entries arrive, because the cursor marks a place and not a number.
fn renew(old: LoadedPages, first: LoadedPages) -> LoadedPages {
    let Some(oldest) = first.rows.last().map(|row| row.dicatat_pada) else {
        return first;
    };
    let is_new = |row: &EntriSayaDto| first.rows.iter().any(|new| new.id == row.id);
    // Without an overlap there may be entries in between that were never loaded.
    if first.next_cursor.is_none() || !old.rows.iter().any(is_new) {
        return first;
    }
    // What should be on the first page but is not, is gone.
    let older = old
        .rows
        .into_iter()
        .filter(|row| !first.rows.iter().any(|new| new.id == row.id) && row.dicatat_pada <= oldest)
        .collect::<Vec<_>>();
    let next_cursor = if older.is_empty() {
        first.next_cursor
    } else {
        old.next_cursor
    };
    LoadedPages {
        rows: [first.rows, older].concat(),
        next_cursor,
    }
}

/// The prices of the officer: those on this phone together with the pages of the server.
#[derive(Debug)]
pub struct LoadHistory {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
    pub clock: Arc<dyn Clock>,
}

impl LoadHistory {
    /// What this phone knows, without asking the server.
    pub async fn cached(&self, vault: &dyn TokenVault, filter: HistoryFilter) -> Result<History, SdkError> {
        let (_, storage) = self.sessions.storage(vault).await?;
        Self::read(&*storage, filter, true)
    }

    /// Loads the newest page again. The older ones stay, so the place in the list is kept.
    pub async fn execute(&self, vault: &dyn TokenVault, filter: HistoryFilter) -> Result<History, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let reader = Reader {
            vault,
            account_id,
            storage: &*storage,
        };
        match self.renew_first_page(reader, filter).await {
            Err(error) if error.action == RecoveryAction::Retry => Self::read(&*storage, filter, true),
            result => result.and_then(|()| Self::read(&*storage, filter, false)),
        }
    }

    /// The page after those already loaded.
    pub async fn load_more(
        &self,
        vault: &dyn TokenVault,
        filter: HistoryFilter,
    ) -> Result<History, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let reader = Reader {
            vault,
            account_id,
            storage: &*storage,
        };
        self.append_page(reader, filter).await?;
        Self::read(&*storage, filter, false)
    }

    fn read(
        storage: &dyn LocalStorage,
        filter: HistoryFilter,
        is_from_cache: bool,
    ) -> Result<History, SdkError> {
        let pages = cached::<LoadedPages>(storage, filter.source())?;
        let server_time = pages.as_ref().map(|pages| pages.server_time);
        let pages = pages.map(|pages| pages.value).unwrap_or_default();
        let has_more = pages.next_cursor.is_some();
        let oldest = pages.rows.last().map(|row| row.dicatat_pada);
        let local = storage.entries()?;
        let mut entries = merge(
            local.iter().map(Into::into).collect(),
            pages.rows.iter().map(from_contract).collect(),
            // Without a signal the older pages do not come, so nothing is held back for them.
            oldest.filter(|_| has_more && !is_from_cache),
        );
        entries.retain(|entry| filter.accepts(entry));
        Ok(History {
            entries,
            has_more,
            server_time,
            is_from_cache,
        })
    }

    async fn fetch(
        &self,
        reader: Reader<'_>,
        filter: HistoryFilter,
        cursor: Option<String>,
    ) -> Result<(LoadedPages, DateTime<Utc>), SdkError> {
        let mut query = vec![("limit", PAGE_SIZE.to_string())];
        query.extend(cursor.map(|cursor| ("cursor", cursor)));
        if filter == HistoryFilter::Rejected {
            query.push(("status", "DITOLAK".to_owned()));
        }
        let request = ApiRequest {
            query,
            ..ApiRequest::new(HttpMethod::Get, "/v1/harga/saya")
        };
        let payload = self
            .sessions
            .request(reader.vault, reader.account_id, request)
            .await?;
        let rows: Vec<EntriSayaDto> = payload.decode()?;
        let told_at = payload.server_time.unwrap_or_else(|| self.clock.now());
        let news: Vec<ServerNews<'_>> = rows
            .iter()
            .map(|row| ServerNews {
                id: &row.id,
                status: ServerStatus::from_contract(&row.status),
                content: PriceAmount::new(row.harga.into())
                    .ok()
                    .map(|price| (row.versi, price)),
            })
            .collect();
        self.queue.learn(reader.storage, &news, told_at)?;
        let page = LoadedPages {
            rows,
            next_cursor: payload.next_cursor,
        };
        Ok((page, told_at))
    }

    pub(crate) async fn renew_first_page(
        &self,
        reader: Reader<'_>,
        filter: HistoryFilter,
    ) -> Result<(), SdkError> {
        let (first, told_at) = self.fetch(reader, filter, None).await?;
        // Read after waiting: a page may have been added in the meantime.
        let old = cached::<LoadedPages>(reader.storage, filter.source())?;
        let pages = renew(old.map(|old| old.value).unwrap_or_default(), first);
        write(reader.storage, filter, &pages, told_at)
    }

    /// Does nothing when everything is loaded.
    pub(crate) async fn append_page(
        &self,
        reader: Reader<'_>,
        filter: HistoryFilter,
    ) -> Result<(), SdkError> {
        let Some(before) = cached::<LoadedPages>(reader.storage, filter.source())? else {
            return self.renew_first_page(reader, filter).await;
        };
        let Some(cursor) = before.value.next_cursor else {
            return Ok(());
        };
        let (page, _) = self.fetch(reader, filter, Some(cursor.clone())).await?;
        let Some(now) = cached::<LoadedPages>(reader.storage, filter.source())? else {
            return Ok(());
        };
        let mut pages = now.value;
        if pages.next_cursor.as_ref() != Some(&cursor) {
            // Somebody else already continued the list.
            return Ok(());
        }
        let known: Vec<String> = pages.rows.iter().map(|row| row.id.clone()).collect();
        pages
            .rows
            .extend(page.rows.into_iter().filter(|row| !known.contains(&row.id)));
        pages.next_cursor = page.next_cursor;
        write(reader.storage, filter, &pages, now.server_time)
    }
}

fn write(
    storage: &dyn LocalStorage,
    filter: HistoryFilter,
    pages: &LoadedPages,
    server_time: DateTime<Utc>,
) -> Result<(), SdkError> {
    let body =
        serde_json::to_vec(pages).map_err(|_| SdkError::local(crate::domain::error::ErrorKind::Storage))?;
    let entry = CacheEntry {
        body,
        etag: None,
        server_time,
    };
    storage.write_cache(filter.source(), &entry)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::application::ports::StorageChange;
    use crate::application::testing::{SignedIn, error, response, time};
    use crate::domain::error::ErrorKind;
    use crate::domain::price::PriceType;
    use crate::domain::queued_entry::{QueuedEntry, ServerCopy};

    /// Newest first: `number` grows with time.
    pub(crate) fn row(number: u32, status: &str) -> Value {
        json!({
            "id": format!("h{number}"), "local_id": Uuid::from_u128(number.into()), "status": status, "versi": 1,
            "harga": 10_000 + number, "ada_foto": false, "dalam_geofence": true,
            "dicatat_pada": time(0) + chrono::Duration::minutes(number.into()), "tipe": "ECERAN",
            "pasar": {"id": "BNA-PNY", "nama": "Pasar Peunayong"},
            "komoditas": {"id": "CBM-KRT", "nama": "Cabai Merah Keriting"}, "lat": 5.5, "lng": 95.3,
        })
    }

    pub(crate) fn local(number: u32, server_id: Option<&str>) -> QueuedEntry {
        QueuedEntry {
            local_id: Uuid::from_u128(number.into()),
            market_id: "BNA-PNY".into(),
            market_name: "Pasar Peunayong".into(),
            commodity_id: "CBM-KRT".into(),
            commodity_name: "Cabai Merah Keriting".into(),
            unit: "kg".into(),
            price_type: PriceType::Retail,
            price: PriceAmount::new(i64::from(10_000 + number)).unwrap(),
            recorded_at: time(0) + chrono::Duration::minutes(number.into()),
            location: None,
            task_id: None,
            state: if server_id.is_some() {
                EntryState::Done
            } else {
                EntryState::Pending
            },
            photo_state: PhotoState::None,
            photo_file: None,
            may_be_stored: false,
            is_photo_announced: false,
            server: server_id.map(|id| ServerCopy {
                id: id.into(),
                version: 1,
                status: ServerStatus::Submitted,
                stored_at: time(1),
            }),
            resolution: None,
            unanswered: None,
            conflict: None,
            problem: None,
        }
    }

    pub(crate) fn put(env: &SignedIn, entry: QueuedEntry) {
        env.storage
            .commit(&[StorageChange::PutEntry(Box::new(entry))])
            .unwrap();
    }

    /// Pages like `api-mobile`: the cursor is the last row that was given out.
    pub(crate) fn serve(rows: Arc<Mutex<Vec<Value>>>) -> SignedIn {
        SignedIn::with_server(move |request| {
            assert_eq!(request.path, "/v1/harga/saya");
            let parameter = |name| {
                let mut query = request.query.iter();
                query
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| value.clone())
            };
            let mut rows = rows.lock().unwrap().clone();
            rows.sort_by_key(|row| std::cmp::Reverse(row["dicatat_pada"].as_str().unwrap().to_owned()));
            if let Some(status) = parameter("status") {
                rows.retain(|row| row["status"] == *status);
            }
            if let Some(cursor) = parameter("cursor") {
                rows.retain(|row| row["dicatat_pada"].as_str().unwrap() < cursor.as_str());
            }
            let limit = parameter("limit").unwrap().parse::<usize>().unwrap();
            let has_more = rows.len() > limit;
            rows.truncate(limit);
            let cursor = rows
                .last()
                .filter(|_| has_more)
                .map(|row| row["dicatat_pada"].clone());
            Ok(response(200, &json!({"data": rows, "next_cursor": cursor})))
        })
    }

    pub(crate) fn use_case(env: &SignedIn) -> LoadHistory {
        LoadHistory {
            sessions: env.sessions.clone(),
            queue: env.queue.clone(),
            clock: env.clock.clone(),
        }
    }

    fn ids(history: &History) -> Vec<String> {
        let id = |entry: &HistoryEntry| {
            entry
                .server_id
                .clone()
                .unwrap_or_else(|| entry.local_id.unwrap().to_string())
        };
        history.entries.iter().map(id).collect()
    }

    /// R1
    #[tokio::test]
    async fn an_entry_that_was_just_sent_appears_once() {
        let env = serve(Arc::new(Mutex::new(vec![row(1, "DITOLAK"), row(2, "DIAJUKAN")])));
        put(&env, local(1, Some("h1")));
        put(&env, local(3, None));
        // Sent, but the answer has not reached this phone yet.
        put(&env, local(2, None));
        let history = use_case(&env)
            .execute(&env.vault, HistoryFilter::All)
            .await
            .unwrap();
        assert_eq!(ids(&history), [&Uuid::from_u128(3).to_string(), "h2", "h1"]);
        // The decision of the validator is known in the queue too.
        let known = &env.storage.entries().unwrap()[0];
        assert_eq!(known.server.as_ref().unwrap().status, ServerStatus::Rejected);
        assert_eq!(history.entries[2].server_status, Some(ServerStatus::Rejected));
    }

    /// R2
    #[tokio::test]
    async fn scrolling_misses_and_repeats_nothing_while_entries_arrive() {
        let rows = Arc::new(Mutex::new(
            (1..=170).map(|n| row(n, "DIAJUKAN")).collect::<Vec<_>>(),
        ));
        let env = serve(rows.clone());
        let (use_case, all) = (use_case(&env), HistoryFilter::All);
        let first = use_case.execute(&env.vault, all).await.unwrap();
        assert_eq!((first.entries.len(), first.has_more), (PAGE_SIZE, true));
        rows.lock().unwrap().push(row(171, "DIAJUKAN"));
        use_case.load_more(&env.vault, all).await.unwrap();
        // The new one appears when the list is loaded again, and the second page stays.
        let renewed = use_case.execute(&env.vault, all).await.unwrap();
        assert_eq!(renewed.entries.len(), 101);
        rows.lock().unwrap().push(row(172, "DIAJUKAN"));
        let mut history = renewed;
        while history.has_more {
            history = use_case.load_more(&env.vault, all).await.unwrap();
        }
        let history = use_case.execute(&env.vault, all).await.unwrap();
        let expected: Vec<String> = (1..=172).rev().map(|n| format!("h{n}")).collect();
        assert_eq!(ids(&history), expected);
        assert_eq!(use_case.load_more(&env.vault, all).await.unwrap(), history);
    }

    #[tokio::test]
    async fn after_a_long_absence_the_list_starts_over_without_a_gap() {
        let rows = Arc::new(Mutex::new(
            (1..=60).map(|n| row(n, "DIAJUKAN")).collect::<Vec<_>>(),
        ));
        let env = serve(rows.clone());
        let (use_case, all) = (use_case(&env), HistoryFilter::All);
        use_case.execute(&env.vault, all).await.unwrap();
        rows.lock()
            .unwrap()
            .extend((61..=200).map(|n| row(n, "DIAJUKAN")));
        let history = use_case.execute(&env.vault, all).await.unwrap();
        assert_eq!((history.entries.len(), history.has_more), (PAGE_SIZE, true));
        // One that vanished from the server does not stay behind.
        rows.lock().unwrap().retain(|row| row["id"] != "h190");
        let history = use_case.execute(&env.vault, all).await.unwrap();
        assert!(!ids(&history).contains(&"h190".to_owned()));
    }

    #[tokio::test]
    async fn older_entries_of_this_phone_wait_for_their_page() {
        let rows = (1..=60).map(|n| row(n, "DIAJUKAN")).collect::<Vec<_>>();
        let env = serve(Arc::new(Mutex::new(rows)));
        put(&env, local(5, Some("h5")));
        let use_case = use_case(&env);
        let all = HistoryFilter::All;
        let history = use_case.execute(&env.vault, all).await.unwrap();
        assert!(!ids(&history).contains(&"h5".to_owned()));
        // Without a signal its page never comes.
        let offline = use_case.cached(&env.vault, all).await.unwrap();
        assert_eq!(ids(&offline).last().unwrap(), "h5");
        let history = use_case.load_more(&env.vault, all).await.unwrap();
        assert_eq!(ids(&history).iter().filter(|id| *id == "h5").count(), 1);
    }

    #[tokio::test]
    async fn refused_entries_are_found_on_any_page() {
        let mut rows = (1..=120).map(|n| row(n, "DIAJUKAN")).collect::<Vec<_>>();
        rows[2]["status"] = json!("DITOLAK");
        rows[2]["alasan_penolakan"] = json!("Foto buram");
        let env = serve(Arc::new(Mutex::new(rows)));
        put(&env, local(200, None));
        let history = use_case(&env)
            .execute(&env.vault, HistoryFilter::Rejected)
            .await
            .unwrap();
        assert_eq!(ids(&history), ["h3"]);
        assert_eq!(history.entries[0].rejection_reason.as_deref(), Some("Foto buram"));
    }

    #[tokio::test]
    async fn offline_shows_what_is_known_and_a_refusal_is_not_hidden() {
        let env = SignedIn::replying([
            Ok(response(200, &json!({"data": [row(1, "DIAJUKAN")]}))),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Ok(error(403, "TIDAK_BERIZIN")),
        ]);
        let (use_case, all) = (use_case(&env), HistoryFilter::All);
        use_case.execute(&env.vault, all).await.unwrap();
        let offline = use_case.execute(&env.vault, all).await.unwrap();
        assert!(offline.is_from_cache && offline.server_time.is_some());
        assert_eq!(ids(&offline), ["h1"]);
        assert!(use_case.execute(&env.vault, all).await.is_err());
    }

    /// The validator settled it on the web, so the card "perlu dicek" must go.
    #[tokio::test]
    async fn a_conflict_settled_elsewhere_ends_here_too() {
        for (status, state) in [
            ("KONFLIK", EntryState::Conflict),
            ("DIAJUKAN", EntryState::Done),
            ("DIVALIDASI", EntryState::Done),
        ] {
            let env = serve(Arc::new(Mutex::new(vec![row(1, status)])));
            let mut entry = local(1, Some("h1"));
            entry.state = EntryState::Conflict;
            entry.server.as_mut().unwrap().status = ServerStatus::Conflict;
            put(&env, entry);
            use_case(&env)
                .execute(&env.vault, HistoryFilter::All)
                .await
                .unwrap();
            assert_eq!(env.storage.entries().unwrap()[0].state, state, "{status}");
        }
    }

    #[tokio::test]
    async fn news_never_overwrites_a_change_of_the_officer() {
        let env = serve(Arc::new(Mutex::new(vec![row(1, "DIAJUKAN")])));
        let mut entry = local(1, Some("h1"));
        entry.price = PriceAmount::new(99_000).unwrap();
        entry.state = EntryState::Pending;
        put(&env, entry.clone());
        let history = use_case(&env)
            .execute(&env.vault, HistoryFilter::All)
            .await
            .unwrap();
        assert_eq!(history.entries[0].price, 99_000);
        assert_eq!(env.storage.entries().unwrap(), [entry]);
    }
}

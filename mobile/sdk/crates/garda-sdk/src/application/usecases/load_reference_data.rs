use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::application::ports::{ApiRequest, Clock, HttpMethod, StorageChange, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::REFERENCE_CHECKED_AT;
use crate::application::usecases::cached_fetch::{CachedFetch, Reader, Timestamped, cached};
use crate::contract::types::IsiAcuanDto;
use crate::domain::error::SdkError;
use crate::domain::median::{MedianReference, MedianScope};
use crate::domain::reference_data::{Commodity, Market, ReferenceData};

const SOURCE: &str = "reference_data";
/// Asking more often brings nothing: medians move once a day.
const SHORTEST_INTERVAL: Duration = Duration::minutes(15);

fn from_contract(answer: Timestamped<IsiAcuanDto>) -> ReferenceData {
    let Timestamped {
        value,
        server_time,
        is_from_cache,
    } = answer;
    let markets = value.pasar.into_iter().map(|market| Market {
        id: market.id,
        name: market.nama,
        regency_code: market.kabupaten,
        latitude: market.lat,
        longitude: market.lng,
        radius_meters: market.radius_m,
    });
    let commodities = value.komoditas.into_iter().map(|commodity| Commodity {
        id: commodity.id,
        name: commodity.nama,
        unit: commodity.satuan,
    });
    let medians = value.median_7_hari.into_iter().map(|median| MedianReference {
        price_type: (&median.tipe).into(),
        scope: if median.cakupan == "PASAR" {
            MedianScope::Market
        } else {
            MedianScope::Regency
        },
        market_id: median.pasar_id,
        commodity_id: median.komoditas_id,
        median: median.median,
        sample_count: median.sampel,
    });
    ReferenceData::new(
        markets.collect(),
        commodities.collect(),
        medians,
        server_time,
        is_from_cache,
    )
}

/// Markets, commodities and medians, kept in memory because every key press compares with a median.
pub struct LoadReferenceData {
    sessions: Arc<SessionManager>,
    clock: Arc<dyn Clock>,
    loaded: Mutex<Option<(Uuid, Arc<ReferenceData>)>>,
}

impl std::fmt::Debug for LoadReferenceData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoadReferenceData")
    }
}

impl LoadReferenceData {
    pub fn new(sessions: Arc<SessionManager>, clock: Arc<dyn Clock>) -> Self {
        Self {
            sessions,
            clock,
            loaded: Mutex::new(None),
        }
    }

    fn keep(&self, account_id: Uuid, data: ReferenceData) -> Arc<ReferenceData> {
        let data = Arc::new(data);
        *self.loaded.lock().unwrap_or_else(PoisonError::into_inner) = Some((account_id, data.clone()));
        data
    }

    /// What was loaded last for the account that is signed in.
    pub fn current(&self) -> Option<Arc<ReferenceData>> {
        let loaded = self.loaded.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let (account_id, data) = loaded?;
        (self.sessions.active_account() == Some(account_id)).then_some(data)
    }

    /// The data on this phone, without asking the server.
    pub async fn cached(&self, vault: &dyn TokenVault) -> Result<Option<Arc<ReferenceData>>, SdkError> {
        if let Some(data) = self.current() {
            return Ok(Some(data));
        }
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let answer = cached::<IsiAcuanDto>(&*storage, SOURCE)?;
        Ok(answer.map(|answer| self.keep(account_id, from_contract(answer))))
    }

    /// Asks the server at most once every 15 minutes, and again after it refused a market or commodity.
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<Arc<ReferenceData>, SdkError> {
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let now = self.clock.now();
        let checked_at = storage.read_value(REFERENCE_CHECKED_AT)?;
        let age = checked_at.and_then(|time| Some(now - time.parse::<DateTime<Utc>>().ok()?));
        // Negative after the clock was set back.
        if age.is_some_and(|age| age >= Duration::zero() && age < SHORTEST_INTERVAL)
            && let Some(data) = self.cached(vault).await?
        {
            return Ok(data);
        }
        let fetch = CachedFetch {
            sessions: self.sessions.clone(),
            clock: self.clock.clone(),
        };
        let reader = Reader {
            vault,
            account_id,
            storage: &*storage,
        };
        let request = ApiRequest::new(HttpMethod::Get, "/v1/lapangan/acuan");
        let answer = fetch.execute::<IsiAcuanDto>(reader, SOURCE, request).await?;
        if !answer.is_from_cache {
            storage.commit(&[StorageChange::SetValue(
                REFERENCE_CHECKED_AT,
                Some(now.to_rfc3339()),
            )])?;
        }
        Ok(self.keep(account_id, from_contract(answer)))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::ports::{ApiResponse, LocalStorage};
    use crate::application::testing::{SignedIn, error, response, time};
    use crate::domain::error::ErrorKind;
    use crate::domain::price::PriceType;

    pub(crate) fn body() -> Value {
        json!({
            "pasar": [
                {"id": "BNA-PNY", "nama": "Pasar Peunayong", "kabupaten": "11.71", "lat": 5.55, "lng": 95.32, "radius_m": 400},
                {"id": "BNA-LMB", "nama": "Pasar Lambaro", "kabupaten": "11.06", "lat": 5.51, "lng": 95.35, "radius_m": 500},
            ],
            "komoditas": [
                {"id": "CBM-KRT", "nama": "Cabai Merah Keriting", "satuan": "kg"},
                {"id": "BRS-MED", "nama": "Beras Medium", "satuan": "kg"},
            ],
            "median_7_hari": [
                {"cakupan": "PASAR", "pasar_id": "BNA-PNY", "komoditas_id": "CBM-KRT", "tipe": "ECERAN", "median": 62_500, "sampel": 4},
                {"cakupan": "KABUPATEN", "pasar_id": "BNA-LMB", "komoditas_id": "CBM-KRT", "tipe": "ECERAN", "median": 60_000, "sampel": 9},
            ],
        })
    }

    fn answer(minute: u32) -> ApiResponse {
        ApiResponse {
            etag: Some("W/\"v1-gzip\"".into()),
            server_time: Some(time(minute)),
            ..response(200, &json!({"data": body()}))
        }
    }

    fn use_case(env: &SignedIn) -> LoadReferenceData {
        LoadReferenceData::new(env.sessions.clone(), env.clock.clone())
    }

    #[tokio::test]
    async fn an_unchanged_answer_keeps_the_data_and_moves_its_time() {
        let unchanged = ApiResponse {
            body: vec![],
            server_time: Some(time(50)),
            ..response(304, &json!(null))
        };
        let env = SignedIn::replying([Ok(answer(30)), Ok(unchanged)]);
        let load = use_case(&env);
        assert_eq!(load.execute(&env.vault).await.unwrap().server_time, time(30));
        env.clock.advance(Duration::minutes(20));
        let data = load.execute(&env.vault).await.unwrap();
        assert_eq!((data.server_time, data.markets.len()), (time(50), 2));
        // Sent back exactly as it came, also when a proxy changed it.
        assert_eq!(
            env.transport.last_request().etag.as_deref(),
            Some("W/\"v1-gzip\"")
        );
    }

    #[tokio::test]
    async fn the_server_is_asked_once_in_fifteen_minutes_or_after_a_refusal() {
        let env = SignedIn::replying([Ok(answer(30)), Ok(answer(31)), Ok(answer(45))]);
        let asked = || env.transport.count_of("/v1/lapangan/acuan");
        let load = use_case(&env);
        load.execute(&env.vault).await.unwrap();
        // Another process start reads the data from the phone.
        use_case(&env).execute(&env.vault).await.unwrap();
        assert_eq!(asked(), 1);
        env.storage
            .commit(&[StorageChange::SetValue(REFERENCE_CHECKED_AT, None)])
            .unwrap();
        load.execute(&env.vault).await.unwrap();
        assert_eq!(asked(), 2);
        env.clock.advance(Duration::minutes(15));
        load.execute(&env.vault).await.unwrap();
        assert_eq!(asked(), 3);
    }

    #[tokio::test]
    async fn a_median_says_where_it_comes_from_and_may_be_missing() {
        let env = SignedIn::replying([Ok(answer(30))]);
        let data = use_case(&env).execute(&env.vault).await.unwrap();
        let scope = |market, commodity, price_type| {
            data.median(market, commodity, price_type)
                .map(|median| median.scope)
        };
        assert_eq!(
            scope("BNA-PNY", "CBM-KRT", PriceType::Retail),
            Some(MedianScope::Market)
        );
        assert_eq!(
            scope("BNA-LMB", "CBM-KRT", PriceType::Retail),
            Some(MedianScope::Regency)
        );
        assert_eq!(scope("BNA-PNY", "CBM-KRT", PriceType::Producer), None);
        assert_eq!(scope("BNA-PNY", "BRS-MED", PriceType::Retail), None);
    }

    #[tokio::test]
    async fn the_first_download_needs_a_signal_and_can_be_tried_again() {
        let env = SignedIn::replying([
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Ok(error(403, "TIDAK_BERIZIN")),
            Ok(answer(30)),
        ]);
        let load = use_case(&env);
        assert_eq!(
            load.execute(&env.vault).await.unwrap_err().kind,
            ErrorKind::Network
        );
        assert!(load.cached(&env.vault).await.unwrap().is_none());
        assert!(load.execute(&env.vault).await.is_err());
        assert!(load.execute(&env.vault).await.is_ok());
    }
}

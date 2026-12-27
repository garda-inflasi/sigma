use flutter_rust_bridge::frb;
use garda_sdk::domain::geofence::{distance_meters, is_within_radius};
use garda_sdk::domain::median;
use garda_sdk::domain::reference_data::ReferenceData as DomainReferenceData;

use super::error::SdkException;
use super::price::PriceType;
use super::sdk::Sdk;

#[derive(Debug)]
pub struct Market {
    pub id: String,
    pub name: String,
    pub regency_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub radius_meters: i32,
}

#[derive(Debug)]
pub struct Commodity {
    pub id: String,
    pub name: String,
    pub unit: String,
}

#[derive(Debug)]
pub struct ReferenceData {
    pub markets: Vec<Market>,
    pub commodities: Vec<Commodity>,
    /// Milliseconds since 1970, like every time that crosses the bridge.
    pub server_time: i64,
    pub is_from_cache: bool,
}

impl From<&DomainReferenceData> for ReferenceData {
    fn from(data: &DomainReferenceData) -> Self {
        let markets = data.markets.iter().map(|market| Market {
            id: market.id.clone(),
            name: market.name.clone(),
            regency_code: market.regency_code.clone(),
            latitude: market.latitude,
            longitude: market.longitude,
            radius_meters: market.radius_meters,
        });
        let commodities = data.commodities.iter().map(|commodity| Commodity {
            id: commodity.id.clone(),
            name: commodity.name.clone(),
            unit: commodity.unit.clone(),
        });
        Self {
            markets: markets.collect(),
            commodities: commodities.collect(),
            server_time: data.server_time.timestamp_millis(),
            is_from_cache: data.is_from_cache,
        }
    }
}

#[derive(Debug)]
pub struct MedianReference {
    pub median: i64,
    /// Too few prices in the market itself, so this is the median of its regency.
    pub is_regency: bool,
    pub sample_count: i64,
}

#[derive(Debug, Clone, Copy)]
pub enum DeviationLevel {
    SharpDrop,
    Drop,
    Stable,
    Rise,
    SharpRise,
    ExtremeRise,
}

#[derive(Debug)]
pub struct PriceDeviation {
    pub percent: f64,
    pub level: DeviationLevel,
    /// Deserves a second look before it is sent.
    pub is_far: bool,
}

#[derive(Debug)]
pub struct MarketDistance {
    pub meters: f64,
    /// A preview; the server decides.
    pub is_within_radius: bool,
}

/// `None` without a median: there is nothing to compare with.
#[frb(sync)]
pub fn compare_with_median(price: i64, median: i64) -> Option<PriceDeviation> {
    let deviation = median::PriceDeviation::between(price, median)?;
    Some(PriceDeviation {
        percent: deviation.percent,
        level: match deviation.level {
            median::DeviationLevel::SharpDrop => DeviationLevel::SharpDrop,
            median::DeviationLevel::Drop => DeviationLevel::Drop,
            median::DeviationLevel::Stable => DeviationLevel::Stable,
            median::DeviationLevel::Rise => DeviationLevel::Rise,
            median::DeviationLevel::SharpRise => DeviationLevel::SharpRise,
            median::DeviationLevel::ExtremeRise => DeviationLevel::ExtremeRise,
        },
        is_far: median::PriceDeviation::is_far(price, median),
    })
}

#[frb(sync)]
pub fn measure_distance(
    latitude: f64,
    longitude: f64,
    market_latitude: f64,
    market_longitude: f64,
    radius_meters: i32,
) -> MarketDistance {
    let meters = distance_meters((latitude, longitude), (market_latitude, market_longitude));
    MarketDistance {
        meters,
        is_within_radius: is_within_radius(meters, radius_meters),
    }
}

impl Sdk {
    /// What is on the phone, without asking the server.
    pub async fn cached_reference_data(&self) -> Result<Option<ReferenceData>, SdkException> {
        let data = self.composition.load_reference_data.cached(&self.vault).await?;
        Ok(data.map(|data| (&*data).into()))
    }

    /// Asks the server at most once every 15 minutes.
    pub async fn load_reference_data(&self) -> Result<ReferenceData, SdkException> {
        let data = self.composition.load_reference_data.execute(&self.vault).await?;
        Ok((&*data).into())
    }

    /// From the data that was loaded last, so it can run on every key press.
    #[frb(sync)]
    pub fn find_median(
        &self,
        market_id: String,
        commodity_id: String,
        price_type: PriceType,
    ) -> Option<MedianReference> {
        let data = self.composition.load_reference_data.current()?;
        let median = data.median(&market_id, &commodity_id, price_type.into())?;
        Some(MedianReference {
            median: median.median,
            is_regency: median.scope == median::MedianScope::Regency,
            sample_count: median.sample_count,
        })
    }
}

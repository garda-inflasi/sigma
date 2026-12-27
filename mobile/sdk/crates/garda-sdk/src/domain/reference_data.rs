use std::collections::HashMap;

use chrono::{DateTime, Utc};

use crate::domain::median::MedianReference;
use crate::domain::price::PriceType;

#[derive(Debug, Clone, PartialEq)]
pub struct Market {
    pub id: String,
    pub name: String,
    pub regency_code: String,
    pub latitude: f64,
    pub longitude: f64,
    pub radius_meters: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commodity {
    pub id: String,
    pub name: String,
    pub unit: String,
}

/// Markets, commodities and medians, kept on the phone for work without a signal.
#[derive(Debug, Clone)]
pub struct ReferenceData {
    pub markets: Vec<Market>,
    pub commodities: Vec<Commodity>,
    /// Server time when this was last known to be right.
    pub server_time: DateTime<Utc>,
    pub is_from_cache: bool,
    medians: HashMap<(String, String, PriceType), MedianReference>,
}

impl ReferenceData {
    pub fn new(
        markets: Vec<Market>,
        commodities: Vec<Commodity>,
        medians: impl IntoIterator<Item = MedianReference>,
        server_time: DateTime<Utc>,
        is_from_cache: bool,
    ) -> Self {
        let key = |median: &MedianReference| {
            (
                median.market_id.clone(),
                median.commodity_id.clone(),
                median.price_type,
            )
        };
        Self {
            markets,
            commodities,
            medians: medians.into_iter().map(|median| (key(&median), median)).collect(),
            server_time,
            is_from_cache,
        }
    }

    pub fn market(&self, id: &str) -> Option<&Market> {
        self.markets.iter().find(|market| market.id == id)
    }

    pub fn commodity(&self, id: &str) -> Option<&Commodity> {
        self.commodities.iter().find(|commodity| commodity.id == id)
    }

    /// `None` means there is nothing to compare with.
    pub fn median(
        &self,
        market_id: &str,
        commodity_id: &str,
        price_type: PriceType,
    ) -> Option<&MedianReference> {
        self.medians
            .get(&(market_id.to_owned(), commodity_id.to_owned(), price_type))
    }
}

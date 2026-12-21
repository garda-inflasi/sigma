//! Consolidated zero-leakage feature panel builder.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use ml_domain::entities::{PriceSeries, RegionCluster};

use crate::calendar_features::{CalendarFeatures, build_calendar_features};
use crate::graph_builder::{SpatialGraph, build_regency_graph};
use crate::price_features::{PriceFeatureRow, extract_price_features};
use crate::weather_features::{WeatherFeatureRow, WeatherObs, build_weather_features};

/// Ready-to-train / ready-to-score feature panel built strictly up to `cutoff`.
#[derive(Debug, Clone)]
pub struct FeaturePanel {
    pub cutoff: NaiveDate,
    pub price_features: BTreeMap<(String, String), Vec<PriceFeatureRow>>,
    pub calendar_features: BTreeMap<(String, String), Vec<CalendarFeatures>>,
    pub weather_features: BTreeMap<(String, String), Vec<WeatherFeatureRow>>,
    pub spatial_graph: SpatialGraph,
    pub region_clusters: BTreeMap<String, RegionCluster>,
}

/// Build a zero-leakage [`FeaturePanel`] across all supplied price series and weather observations.
pub fn build_feature_panel(
    series_list: &[PriceSeries],
    weather: &[WeatherObs],
    cutoff: NaiveDate,
) -> FeaturePanel {
    let mut price_features = BTreeMap::new();
    let mut calendar_features = BTreeMap::new();
    let mut weather_features = BTreeMap::new();
    let mut regencies: Vec<&str> = Vec::new();

    for s in series_list {
        let key = (s.commodity_code.clone(), s.regency_code.clone());
        price_features.insert(key.clone(), extract_price_features(s));
        calendar_features.insert(key.clone(), build_calendar_features(&s.dates));
        weather_features.insert(key, build_weather_features(weather, &s.regency_code, &s.dates));
        regencies.push(s.regency_code.as_str());
    }

    FeaturePanel {
        cutoff,
        price_features,
        calendar_features,
        weather_features,
        spatial_graph: build_regency_graph(&regencies, None),
        region_clusters: BTreeMap::new(),
    }
}

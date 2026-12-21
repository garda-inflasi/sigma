//! Regency vulnerability profile aggregation and cluster feature injection.

use std::collections::BTreeMap;

use ml_domain::entities::{PriceSeries, RegionCluster};

/// Summarize per-regency volatility profile vector for K-Means clustering.
pub fn summarize_regency_profiles(series_list: &[PriceSeries]) -> BTreeMap<String, Vec<f64>> {
    let mut accum: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for s in series_list {
        if s.log_prices.len() < 2 {
            continue;
        }
        let rets: Vec<f64> = s.log_prices.windows(2).map(|w| w[1] - w[0]).collect();
        let mean = rets.iter().sum::<f64>() / rets.len() as f64;
        let std = (rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / rets.len() as f64).sqrt();
        accum.entry(s.regency_code.clone()).or_default().push(std);
    }

    accum
        .into_iter()
        .map(|(kab, vols)| {
            let avg_vol = vols.iter().sum::<f64>() / vols.len() as f64;
            let max_vol = vols.iter().copied().fold(0.0_f64, f64::max);
            (kab, vec![avg_vol, max_vol])
        })
        .collect()
}

/// Look up injected cluster features `(cluster_id, centroid_distance)` for one regency.
pub fn inject_cluster_features(
    clusters: &BTreeMap<String, RegionCluster>,
    regency_code: &str,
) -> (Option<u32>, Option<f64>) {
    match clusters.get(regency_code) {
        Some(c) => (Some(c.cluster_id), Some(c.centroid_distance)),
        None => (None, None),
    }
}

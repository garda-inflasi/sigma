//! Spatial read-model port (#12) & Haversine fallback distance helper.

use async_trait::async_trait;
use kernel::{CakupanPeran, KernelError};
use serde_json::Value;

#[async_trait]
pub trait SpasialReadPort: Send + Sync {
    async fn wilayah_ringkasan(&self, scope: &CakupanPeran) -> Result<Vec<Value>, KernelError>;
    async fn list_gangguan_jalan(&self) -> Result<Vec<Value>, KernelError>;
}

/// Great-circle Haversine distance in kilometers (fallback when Valhalla is unavailable).
pub fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.clamp(0.0, 1.0).sqrt().asin()
}

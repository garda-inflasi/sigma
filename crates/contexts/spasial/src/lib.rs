//! Pure spatial routing bounded context: road detours around disruptions ([`rute`]), trips with a ferry ([`feri`]),
//! the distribution optimiser ([`optimasi`]), geometry helpers ([`geometri`]), the neighbour graph ([`graf`]),
//! spatial autocorrelation ([`moran`]), inflation spillover and equalisation ([`pemerataan`]) and the haversine
//! estimate used when the routing engine is down.

pub mod feri;
pub mod geometri;
pub mod graf;
pub mod moran;
pub mod neraca_beras;
pub mod optimasi;
pub mod pemerataan;
pub mod rute;

use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const ROUTE_CACHE_PREFIX: &str = "apiv2:spasial:route:";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Koordinat {
    pub lat: f64,
    pub lng: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GangguanJalan {
    pub id: Uuid,
    pub judul: String,
    pub titik: Koordinat,
    pub radius_meter: f64,
    pub aktif: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HasilJarak {
    pub jarak_km: f64,
    pub durasi_menit: f64,
    /// `"valhalla"` when live routing succeeds, `"haversine_fallback"` when degraded.
    pub sumber: String,
}

/// Map colour class of a price change in percent. Unknown is its own class: it is not the same as stable.
pub fn kelas_perubahan_harga(delta_pct: Option<f64>) -> &'static str {
    match delta_pct {
        None => "tanpa_data",
        Some(d) if d > 10.0 => "defisit",
        Some(d) if d > 5.0 => "waspada",
        Some(d) if d < -6.0 => "surplus",
        Some(_) => "normal",
    }
}

/// Deterministic Haversine great-circle distance (km) used as graceful fallback when Valhalla is down.
pub fn haversine_km(a: Koordinat, b: Koordinat) -> f64 {
    const EARTH_RADIUS_KM: f64 = 6371.0;
    let d_lat = (b.lat - a.lat).to_radians();
    let d_lng = (b.lng - a.lng).to_radians();
    let lat1 = a.lat.to_radians();
    let lat2 = b.lat.to_radians();
    let h = (d_lat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lng / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * h.sqrt().min(1.0).asin()
}

pub fn haversine_fallback_distance(a: Koordinat, b: Koordinat) -> HasilJarak {
    let km = (haversine_km(a, b) * 100.0).round() / 100.0;
    // Assume 45 km/h average regional freight speed as fallback estimate.
    let mins = ((km / 45.0) * 60.0 * 10.0).round() / 10.0;
    HasilJarak {
        jarak_km: km,
        durasi_menit: mins,
        sumber: "haversine_fallback".into(),
    }
}

pub fn route_cache_key(asal: &str, tujuan: &str) -> String {
    format!("{ROUTE_CACHE_PREFIX}{asal}:{tujuan}")
}

pub trait RoutingClient: Send + Sync {
    fn compute_distance(&self, a: Koordinat, b: Koordinat, deadline_ms: u64) -> Result<HasilJarak, KernelError>;
}

pub trait RouteCache: Send + Sync {
    fn get_distance(&self, key: &str) -> Option<HasilJarak>;
    fn set_distance(&self, key: &str, value: &HasilJarak);
    /// Invalidates cached routes whenever road disruptions change.
    fn invalidate_all_routes(&self);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_fallback_matches_banda_aceh_to_lhokseumawe() {
        let banda_aceh = Koordinat { lat: 5.5483, lng: 95.3238 };
        let lhokseumawe = Koordinat { lat: 5.1801, lng: 97.1507 };
        let res = haversine_fallback_distance(banda_aceh, lhokseumawe);
        // Straight-line distance ~206 km across northern Aceh.
        assert!((200.0..=215.0).contains(&res.jarak_km), "got {}", res.jarak_km);
        assert_eq!(res.sumber, "haversine_fallback");
        assert!(route_cache_key("1171", "1174").starts_with(ROUTE_CACHE_PREFIX));
    }
}

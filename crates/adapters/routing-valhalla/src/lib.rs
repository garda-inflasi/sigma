//! Valhalla HTTP routing adapter with `exclude_polygons` built from active `gangguan_jalan`
//! circles and automatic graceful Haversine fallback when unconfigured or unreachable.

use std::time::Duration;

use serde_json::json;
use spasial::{HasilJarak, Koordinat, haversine_fallback_distance};

#[derive(Debug, Clone)]
pub struct ValhallaAdapter {
    pub base_url: Option<String>,
    http: reqwest::Client,
}

impl ValhallaAdapter {
    pub fn from_env() -> Self {
        let base_url = std::env::var("VALHALLA_URL")
            .ok()
            .map(|s| s.trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());
        Self::new(base_url)
    }

    pub fn new(base_url: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("reqwest valhalla client");
        Self { base_url, http }
    }

    pub fn is_live_enabled(&self) -> bool {
        self.base_url.is_some()
    }

    /// Synchronous Haversine fallback helper.
    pub fn compute_distance_with_fallback(&self, a: Koordinat, b: Koordinat) -> HasilJarak {
        haversine_fallback_distance(a, b)
    }

    /// Convert active road disruption circles `(lat, lng, radius_m)` into closed GeoJSON
    /// octagon rings suitable for Valhalla `exclude_polygons`.
    pub fn build_exclude_polygons(disruptions: &[(f64, f64, i32)]) -> Vec<Vec<[f64; 2]>> {
        disruptions
            .iter()
            .map(|&(lat, lng, radius_m)| {
                let r_m = f64::from(radius_m.max(50));
                let dlat = r_m / 111_320.0;
                let dlng = r_m / (111_320.0 * lat.to_radians().cos().abs().max(0.1));
                let mut ring = Vec::with_capacity(9);
                for i in 0..=8 {
                    let ang = (i as f64) * std::f64::consts::TAU / 8.0;
                    ring.push([lng + dlng * ang.cos(), lat + dlat * ang.sin()]);
                }
                ring
            })
            .collect()
    }

    /// Query Valhalla `/route` with `exclude_polygons`; seamlessly falls back to Haversine
    /// if `VALHALLA_URL` is unset, times out, or returns non-2xx.
    pub async fn compute_distance_async(
        &self,
        a: Koordinat,
        b: Koordinat,
        disruptions: &[(f64, f64, i32)],
    ) -> HasilJarak {
        let Some(ref base) = self.base_url else {
            return haversine_fallback_distance(a, b);
        };
        let mut payload = json!({
            "locations": [
                { "lat": a.lat, "lon": a.lng },
                { "lat": b.lat, "lon": b.lng }
            ],
            "costing": "truck",
            "units": "km"
        });
        let polygons = Self::build_exclude_polygons(disruptions);
        if !polygons.is_empty() {
            payload["exclude_polygons"] = json!(polygons);
        }
        let url = format!("{base}/route");
        match self.http.post(&url).json(&payload).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(v) = resp.json::<serde_json::Value>().await
                    && let Some(summary) = v.pointer("/trip/summary")
                    && let (Some(km), Some(secs)) = (
                        summary.get("length").and_then(|x| x.as_f64()),
                        summary.get("time").and_then(|x| x.as_f64()),
                    )
                {
                    return HasilJarak {
                        jarak_km: (km * 100.0).round() / 100.0,
                        durasi_menit: (secs / 60.0 * 10.0).round() / 10.0,
                        sumber: "valhalla".into(),
                    };
                }
                haversine_fallback_distance(a, b)
            }
            Ok(resp) => {
                tracing::warn!(status = %resp.status(), "valhalla non-2xx; falling back to haversine");
                haversine_fallback_distance(a, b)
            }
            Err(e) => {
                tracing::warn!(error = %e, "valhalla unreachable; falling back to haversine");
                haversine_fallback_distance(a, b)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_closed_exclude_polygons_and_falls_back_to_haversine() {
        let polys = ValhallaAdapter::build_exclude_polygons(&[(5.55, 95.32, 500)]);
        assert_eq!(polys.len(), 1);
        assert_eq!(polys[0].len(), 9);
        assert_eq!(polys[0][0], polys[0][8]); // closed ring

        let adapter = ValhallaAdapter::new(None);
        let d = adapter.compute_distance_with_fallback(
            Koordinat { lat: 5.55, lng: 95.32 },
            Koordinat { lat: 5.18, lng: 97.14 },
        );
        assert_eq!(d.sumber, "haversine_fallback");
        assert!(d.jarak_km > 150.0);
    }
}

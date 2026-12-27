use serde::{Deserialize, Serialize};

use crate::domain::error::SdkError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocationSource {
    Gps,
    Network,
    /// Reported as mocked by the operating system.
    Simulated,
}

/// Where a price was recorded. Always with its accuracy; without a position there is no location at all.
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Location {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy_meters: f64,
    pub source: LocationSource,
}

impl std::fmt::Debug for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Location({:?})", self.source)
    }
}

impl Location {
    pub fn new(
        latitude: f64,
        longitude: f64,
        accuracy_meters: f64,
        source: LocationSource,
    ) -> Result<Self, SdkError> {
        // The comparisons are false for NaN.
        let is_valid = latitude.abs() <= 90.0
            && longitude.abs() <= 180.0
            && accuracy_meters >= 0.0
            && accuracy_meters.is_finite();
        if !is_valid {
            return Err(SdkError::invalid_input(
                "Titik GPS tidak bisa dibaca. Ambil ulang.",
            ));
        }
        Ok(Self {
            latitude,
            longitude,
            accuracy_meters,
            source,
        })
    }

    pub fn point(&self) -> (f64, f64) {
        (self.latitude, self.longitude)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn impossible_positions_are_refused() {
        let new = |latitude, longitude, accuracy| {
            Location::new(latitude, longitude, accuracy, LocationSource::Gps).is_ok()
        };
        assert!(new(5.55, 95.32, 8.0) && new(-90.0, 180.0, 0.0));
        for (latitude, longitude, accuracy) in [
            (90.1, 0.0, 1.0),
            (0.0, -180.1, 1.0),
            (0.0, 0.0, -1.0),
            (f64::NAN, 0.0, 1.0),
            (0.0, f64::INFINITY, 1.0),
            (0.0, 0.0, f64::NAN),
        ] {
            assert!(!new(latitude, longitude, accuracy));
        }
    }
}

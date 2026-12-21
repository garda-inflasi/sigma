//! Physical boundary rules for climate/weather observations and forecasts.

pub const REASON_INCOMPLETE_DAY: &str = "hari_tidak_lengkap";

const WEATHER_BOUNDS: &[(&str, f64, f64)] = &[
    ("curah_hujan", 0.0, 1000.0),
    ("suhu", -10.0, 50.0),
    ("kelembapan", 0.0, 100.0),
];

/// Check whether a weather metric falls within realistic meteorological bounds.
pub fn is_valid_weather_value(indicator: &str, value: f64) -> bool {
    if !value.is_finite() {
        return false;
    }
    for (prefix, low, high) in WEATHER_BOUNDS {
        if indicator.starts_with(prefix) {
            return (*low..=*high).contains(&value);
        }
    }
    false
}

/// Deterministic counter key when rejecting out-of-range weather measurements.
pub fn weather_reject_reason(indicator: &str) -> String {
    for (prefix, _, _) in WEATHER_BOUNDS {
        if indicator.starts_with(prefix) {
            return format!("{prefix}_tidak_wajar");
        }
    }
    format!("{indicator}_tidak_wajar")
}

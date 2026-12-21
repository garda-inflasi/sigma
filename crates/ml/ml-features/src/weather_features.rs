//! Weather feature builder enforcing strict `t - 2` availability cutoff for train/inference parity.

use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::WEATHER_AVAILABILITY_LAG_DAYS;

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherObs {
    pub regency_code: String,
    pub date: NaiveDate,
    pub rainfall_mm: f64,
    pub temp_c: f64,
    pub is_forecast: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WeatherFeatureRow {
    pub cuaca_hujan_7: Option<f64>,
    pub cuaca_suhu_7: Option<f64>,
}

/// Build strictly lagged weather features using ONLY historical observations dated `<= target_date - 2d`.
pub fn build_weather_features(obs: &[WeatherObs], regency_code: &str, dates: &[NaiveDate]) -> Vec<WeatherFeatureRow> {
    let lag = TimeDelta::days(i64::from(WEATHER_AVAILABILITY_LAG_DAYS));
    let mut valid: Vec<&WeatherObs> = obs
        .iter()
        .filter(|o| o.regency_code == regency_code && !o.is_forecast)
        .collect();
    valid.sort_by_key(|o| o.date);

    dates
        .iter()
        .map(|&d| {
            let max_date = d - lag;
            let min_date = max_date - TimeDelta::days(6);
            let window: Vec<&&WeatherObs> = valid
                .iter()
                .filter(|o| o.date >= min_date && o.date <= max_date)
                .collect();
            if window.is_empty() {
                return WeatherFeatureRow {
                    cuaca_hujan_7: None,
                    cuaca_suhu_7: None,
                };
            }
            let rain_sum: f64 = window.iter().map(|o| o.rainfall_mm).sum();
            let temp_mean = window.iter().map(|o| o.temp_c).sum::<f64>() / window.len() as f64;
            WeatherFeatureRow {
                cuaca_hujan_7: Some(rain_sum),
                cuaca_suhu_7: Some(temp_mean),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weather_features_exclude_forecasts_and_enforce_t_minus_2_lag() {
        let d = |m: u32, day: u32| NaiveDate::from_ymd_opt(2026, m, day).unwrap();
        let obs = vec![
            WeatherObs { regency_code: "1171".into(), date: d(6, 10), rainfall_mm: 5.0, temp_c: 28.0, is_forecast: false },
            WeatherObs { regency_code: "1171".into(), date: d(6, 11), rainfall_mm: 999.0, temp_c: 40.0, is_forecast: false },
            WeatherObs { regency_code: "1171".into(), date: d(6, 10), rainfall_mm: 500.0, temp_c: 50.0, is_forecast: true },
        ];
        // On 2026-06-12, cutoff is 2026-06-10 -> June 11 (999mm) and forecast (500mm) MUST be excluded!
        let out = build_weather_features(&obs, "1171", &[d(6, 12)]);
        assert_eq!(out[0].cuaca_hujan_7, Some(5.0));
        assert_eq!(out[0].cuaca_suhu_7, Some(28.0));
    }
}

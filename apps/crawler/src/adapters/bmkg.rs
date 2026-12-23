//! BMKG public weather forecast adapter (ADM4 daily forecast + robots-guarded warnings).

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::NaiveDate;
use crawler_core::config::reference_catalog::{REGENCIES, bmkg_adm4_for_regency};
use crawler_core::config::source_specs::{BMKG_FORECAST_DATASET, BMKG_WARNINGS_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use crawler_core::validation::{
    REASON_INCOMPLETE_DAY, is_valid_weather_value, weather_reject_reason,
};
use serde_json::{Value, json};

/// `api.bmkg.go.id/publik/prakiraan-cuaca?adm4=` now answers 301 to this address.
pub const BMKG_FORECAST_URL: &str = "https://www.bmkg.go.id/publik/cuaca";
pub const MIN_SLOTS_PER_FULL_DAY: usize = 8;
/// The current endpoint no longer carries `tp`; report the gap instead of storing 0 mm.
pub const REASON_RAINFALL_NOT_PROVIDED: &str = "curah_hujan_tidak_disediakan";

const BMKG_INDICATORS: &[(&str, &str, &str)] = &[
    ("curah_hujan", "curah_hujan_harian", "mm"),
    ("suhu", "suhu_rata", "C"),
    ("kelembapan", "kelembapan_rata", "%"),
];

pub fn bmkg_forecast_url(adm4: &str) -> String {
    format!("{BMKG_FORECAST_URL}/{adm4}")
}

fn build_series(prefix: &str, indicator: &str, unit: &str, regency_code: &str, adm4: &str) -> TimeSeriesSpec {
    TimeSeriesSpec {
        source_code: "BMKG".into(),
        dataset_name: BMKG_FORECAST_DATASET.0.into(),
        collection: BMKG_FORECAST_DATASET.1.into(),
        series_key: format!("{prefix}:{regency_code}"),
        indicator: indicator.into(),
        unit: unit.into(),
        frequency: Frequency::Daily,
        commodity_code: None,
        regency_code: Some(regency_code.into()),
        source_url: bmkg_forecast_url(adm4),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Pure parser aggregating 3-hourly BMKG slots into complete daily rainfall, temp, and humidity.
pub fn parse_bmkg_forecast(
    payload: &Value,
    adm4_code: &str,
    regency_code: &str,
    crawl_day: NaiveDate,
    source_url: &str,
) -> Result<FetchOutcome, CrawlerError> {
    let Some(data) = payload.get("data").and_then(Value::as_array) else {
        return Err(CrawlerError::SchemaValidation(
            "respons BMKG tidak memiliki `data` prakiraan".into(),
        ));
    };
    let Some(days_block) = data.first().and_then(|d| d.get("cuaca")).and_then(Value::as_array) else {
        return Err(CrawlerError::SchemaValidation(
            "respons BMKG tidak memiliki daftar `cuaca`".into(),
        ));
    };

    let mut by_date: BTreeMap<NaiveDate, Vec<&serde_json::Map<String, Value>>> = BTreeMap::new();
    for slot_group in days_block {
        let Some(slots) = slot_group.as_array() else {
            continue;
        };
        for slot in slots {
            let Some(obj) = slot.as_object() else {
                continue;
            };
            let Some(dt_str) = obj.get("local_datetime").and_then(Value::as_str) else {
                continue;
            };
            if dt_str.len() < 10 {
                continue;
            }
            if let Ok(day) = NaiveDate::parse_from_str(&dt_str[..10], "%Y-%m-%d") {
                by_date.entry(day).or_default().push(obj);
            }
        }
    }

    let mut outcome = FetchOutcome {
        request_count: 1,
        ..FetchOutcome::default()
    };

    for (forecast_day, slots) in by_date {
        if slots.len() < MIN_SLOTS_PER_FULL_DAY {
            outcome.reject(REASON_INCOMPLETE_DAY);
            continue;
        }
        let rainfall: Vec<f64> = slots
            .iter()
            .filter_map(|s| s.get("tp").and_then(Value::as_f64))
            .collect();
        let temps: Vec<f64> = slots
            .iter()
            .filter_map(|s| s.get("t").and_then(Value::as_f64))
            .collect();
        let hums: Vec<f64> = slots
            .iter()
            .filter_map(|s| s.get("hu").and_then(Value::as_f64))
            .collect();

        if rainfall.is_empty() {
            outcome.reject(REASON_RAINFALL_NOT_PROVIDED);
        }
        let rain_val = (rainfall.len() == slots.len()).then(|| round1(rainfall.iter().sum()));
        let temp_val = (!temps.is_empty()).then(|| round1(temps.iter().sum::<f64>() / temps.len() as f64));
        let hum_val = (!hums.is_empty()).then(|| round1(hums.iter().sum::<f64>() / hums.len() as f64));

        for ((prefix, indicator, unit), maybe_val) in [
            (BMKG_INDICATORS[0], rain_val),
            (BMKG_INDICATORS[1], temp_val),
            (BMKG_INDICATORS[2], hum_val),
        ] {
            let Some(val) = maybe_val else {
                continue;
            };
            if !is_valid_weather_value(indicator, val) {
                outcome.reject(weather_reject_reason(indicator));
                continue;
            }
            let mut attrs = BTreeMap::new();
            attrs.insert("adm4".into(), json!(adm4_code));
            attrs.insert("jenis_data".into(), json!("PRAKIRAAN"));
            attrs.insert("horizon_hari".into(), json!((forecast_day - crawl_day).num_days()));
            outcome.points.push(DataPoint::fresh(
                build_series(prefix, indicator, unit, regency_code, adm4_code),
                forecast_day,
                val,
                source_url,
                attrs,
            ));
        }
    }
    Ok(outcome)
}

#[derive(Debug, Clone)]
pub struct BmkgForecastAdapter {
    regions: Vec<String>,
}

impl BmkgForecastAdapter {
    pub fn new(regions: Option<Vec<String>>) -> Self {
        Self {
            regions: regions.unwrap_or_else(|| REGENCIES.iter().map(|r| r.code.to_string()).collect()),
        }
    }
}

#[async_trait]
impl SourceAdapter for BmkgForecastAdapter {
    fn source_code(&self) -> &'static str {
        "BMKG"
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        vec![to_dataset(BMKG_FORECAST_DATASET), to_dataset(BMKG_WARNINGS_DATASET)]
    }

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        BMKG_FORECAST_URL.into()
    }

    fn expected_series(&self, dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        if dataset.name != BMKG_FORECAST_DATASET.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        for regency_code in &self.regions {
            if let Some(adm4) = bmkg_adm4_for_regency(regency_code) {
                for (prefix, indicator, unit) in BMKG_INDICATORS {
                    out.push(build_series(prefix, indicator, unit, regency_code, adm4));
                }
            }
        }
        out
    }

    async fn fetch_daily(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        if dataset.name == BMKG_WARNINGS_DATASET.0 {
            return Ok(vec![FetchOutcome::skipped(
                "robots.txt api.bmkg.go.id melarang jalur /alerts/nowcast/id",
                "gunakan prakiraan BMKG atau hubungi BMKG bila butuh feed peringatan",
            )]);
        }
        let mut combined = FetchOutcome::default();
        for regency_code in &self.regions {
            let Some(adm4) = bmkg_adm4_for_regency(regency_code) else {
                continue;
            };
            let full_url = bmkg_forecast_url(adm4);
            combined.request_count += 1;
            match client.get_json(&full_url, &[]).await {
                Ok(payload) => match parse_bmkg_forecast(&payload, adm4, regency_code, target_date, &full_url) {
                    Ok(parsed) => {
                        combined.points.extend(parsed.points);
                        for (k, v) in parsed.rejected_counts {
                            *combined.rejected_counts.entry(k).or_insert(0) += v;
                        }
                        let mut cap_params = BTreeMap::new();
                        cap_params.insert("kabupaten_kode".into(), json!(regency_code));
                        cap_params.insert("adm4".into(), json!(adm4));
                        combined.raw_captures.push(RawCapture {
                            source_code: "BMKG".into(),
                            dataset_name: dataset.name.clone(),
                            endpoint: BMKG_FORECAST_URL.into(),
                            params: cap_params,
                            payload,
                            partition_year: None,
                            capture_date: Some(target_date),
                        });
                    }
                    Err(e) => {
                        combined.failed_count += 1;
                        combined.warnings.push(format!("{regency_code}: {e}"));
                    }
                },
                Err(e @ CrawlerError::RobotsDisallowed(_)) | Err(e @ CrawlerError::Cancelled) => {
                    return Err(e);
                }
                Err(e @ CrawlerError::AntiBotChallenge(_)) if combined.points.is_empty() => {
                    return Ok(vec![FetchOutcome::skipped(
                        client.redact_secrets(&e.to_string()),
                        "minta akses API resmi ke BMKG; crawler tidak menembus verifikasi anti-bot",
                    )]);
                }
                // The site started refusing automated access: keep what we have and stop asking.
                Err(e @ CrawlerError::AntiBotChallenge(_)) => {
                    combined.failed_count += 1;
                    combined.warnings.push(client.redact_secrets(&format!("{regency_code}: {e}")));
                    break;
                }
                Err(e) => {
                    combined.failed_count += 1;
                    combined.warnings.push(client.redact_secrets(&format!("{regency_code}: {e}")));
                }
            }
        }
        Ok(vec![combined])
    }
}

//! Open-Meteo historical ERA5 climate reanalysis adapter.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{Datelike, Duration, NaiveDate};
use crawler_core::config::reference_catalog::{REGENCIES, RegencySpec, regency_by_code};
use crawler_core::config::source_specs::{OPEN_METEO_ARCHIVE_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use crawler_core::validation::{is_valid_weather_value, weather_reject_reason};
use serde_json::{Value, json};

use crate::adapters::{format_query_url, split_date_chunks};

pub const OPEN_METEO_ARCHIVE_URL: &str = "https://archive-api.open-meteo.com/v1/archive";
pub const MAX_ARCHIVE_CHUNK_DAYS: i64 = 90;

const INDICATORS: &[(&str, &str, &str, &str)] = &[
    ("precipitation_sum", "curah_hujan", "curah_hujan_harian", "mm"),
    ("temperature_2m_mean", "suhu", "suhu_rata", "C"),
    ("relative_humidity_2m_mean", "kelembapan", "kelembapan_rata", "%"),
];

fn build_series(prefix: &str, indicator: &str, unit: &str, regency_code: &str) -> TimeSeriesSpec {
    TimeSeriesSpec {
        source_code: "OPEN_METEO".into(),
        dataset_name: OPEN_METEO_ARCHIVE_DATASET.0.into(),
        collection: OPEN_METEO_ARCHIVE_DATASET.1.into(),
        series_key: format!("{prefix}:{regency_code}"),
        indicator: indicator.into(),
        unit: unit.into(),
        frequency: Frequency::Daily,
        commodity_code: None,
        regency_code: Some(regency_code.into()),
        source_url: OPEN_METEO_ARCHIVE_URL.into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

pub fn parse_open_meteo_archive(
    payload: &Value,
    regency: &RegencySpec,
    source_url: &str,
) -> Result<FetchOutcome, CrawlerError> {
    let Some(daily) = payload.get("daily").and_then(Value::as_object) else {
        return Err(CrawlerError::SchemaValidation(
            "respons Open-Meteo tidak memiliki objek `daily`".into(),
        ));
    };
    let Some(dates) = daily.get("time").and_then(Value::as_array) else {
        return Err(CrawlerError::SchemaValidation(
            "respons Open-Meteo tidak memiliki daftar `daily.time`".into(),
        ));
    };

    let mut outcome = FetchOutcome {
        request_count: 1,
        ..FetchOutcome::default()
    };

    for (field, prefix, indicator, unit) in INDICATORS {
        let Some(values) = daily.get(*field).and_then(Value::as_array) else {
            continue;
        };
        let series = build_series(prefix, indicator, unit, regency.code);
        for (raw_day, raw_val) in dates.iter().zip(values.iter()) {
            let Some(val) = raw_val.as_f64() else {
                continue;
            };
            let rounded = (val * 10.0).round() / 10.0;
            if !is_valid_weather_value(indicator, rounded) {
                outcome.reject(weather_reject_reason(indicator));
                continue;
            }
            let Some(day_str) = raw_day.as_str() else {
                continue;
            };
            if day_str.len() < 10 {
                continue;
            }
            let Ok(period) = NaiveDate::parse_from_str(&day_str[..10], "%Y-%m-%d") else {
                continue;
            };
            let mut attrs = BTreeMap::new();
            attrs.insert("sumber_sekunder".into(), json!("ERA5_REANALISIS"));
            attrs.insert("jenis_data".into(), json!("HISTORIS"));
            outcome.points.push(DataPoint::fresh(
                series.clone(),
                period,
                rounded,
                source_url,
                attrs,
            ));
        }
    }
    Ok(outcome)
}

#[derive(Debug, Clone)]
pub struct OpenMeteoArchiveAdapter {
    regions: Vec<String>,
}

impl OpenMeteoArchiveAdapter {
    pub fn new(regions: Option<Vec<String>>) -> Self {
        Self {
            regions: regions.unwrap_or_else(|| REGENCIES.iter().map(|r| r.code.to_string()).collect()),
        }
    }

    async fn fetch_window(
        &self,
        client: &dyn HttpTransport,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut combined = FetchOutcome::default();
        let daily_fields = INDICATORS
            .iter()
            .map(|(f, _, _, _)| *f)
            .collect::<Vec<_>>()
            .join(",");

        for regency_code in &self.regions {
            let Some(regency) = regency_by_code(regency_code) else {
                continue;
            };
            let params = vec![
                ("latitude", regency.lat.to_string()),
                ("longitude", regency.lon.to_string()),
                ("start_date", start_date.format("%Y-%m-%d").to_string()),
                ("end_date", end_date.format("%Y-%m-%d").to_string()),
                ("daily", daily_fields.clone()),
                ("timezone", "Asia/Jakarta".to_string()),
            ];
            let full_url = format_query_url(OPEN_METEO_ARCHIVE_URL, &params);
            combined.request_count += 1;
            match client.get_json(OPEN_METEO_ARCHIVE_URL, &params).await {
                Ok(payload) => match parse_open_meteo_archive(&payload, regency, &full_url) {
                    Ok(parsed) => {
                        combined.points.extend(parsed.points);
                        for (k, v) in parsed.rejected_counts {
                            *combined.rejected_counts.entry(k).or_insert(0) += v;
                        }
                        let mut cap_params = BTreeMap::new();
                        cap_params.insert("kabupaten_kode".into(), json!(regency_code));
                        cap_params.insert("start_date".into(), json!(start_date.format("%Y-%m-%d").to_string()));
                        cap_params.insert("end_date".into(), json!(end_date.format("%Y-%m-%d").to_string()));
                        combined.raw_captures.push(RawCapture {
                            source_code: "OPEN_METEO".into(),
                            dataset_name: OPEN_METEO_ARCHIVE_DATASET.0.into(),
                            endpoint: OPEN_METEO_ARCHIVE_URL.into(),
                            params: cap_params,
                            payload,
                            partition_year: Some(end_date.year()),
                            capture_date: Some(end_date),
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
                Err(e) => {
                    combined.failed_count += 1;
                    combined.warnings.push(client.redact_secrets(&format!("{regency_code}: {e}")));
                }
            }
        }
        Ok(combined)
    }
}

#[async_trait]
impl SourceAdapter for OpenMeteoArchiveAdapter {
    fn source_code(&self) -> &'static str {
        "OPEN_METEO"
    }

    fn supports_backfill(&self) -> bool {
        true
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        vec![to_dataset(OPEN_METEO_ARCHIVE_DATASET)]
    }

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        OPEN_METEO_ARCHIVE_URL.into()
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        let mut out = Vec::new();
        for regency_code in &self.regions {
            for (_, prefix, indicator, unit) in INDICATORS {
                out.push(build_series(prefix, indicator, unit, regency_code));
            }
        }
        out
    }

    async fn fetch_daily(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![
            self.fetch_window(client, target_date - Duration::days(7), target_date - Duration::days(2))
                .await?,
        ])
    }

    async fn fetch_backfill(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let mut out = Vec::new();
        for (s, e) in split_date_chunks(start_date, end_date, MAX_ARCHIVE_CHUNK_DAYS) {
            out.push(self.fetch_window(client, s, e).await?);
        }
        Ok(out)
    }
}

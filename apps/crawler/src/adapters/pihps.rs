//! PIHPS Bank Indonesia traditional market price adapter (daily + 30-day chunked backfill).

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{Duration, NaiveDate};
use crawler_core::config::reference_catalog::{
    PIHPS_COMMODITY_CODES, PIHPS_IGNORED_ROWS, PIHPS_REGENCIES_WITH_DATA, REGENCIES,
    commodity_by_code, normalize_alias, pihps_commodity_code, pihps_regency_id,
};
use crawler_core::config::source_specs::{PIHPS_DAILY_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use crawler_core::validation::{REASON_NOT_NUMERIC, parse_decimal, validate_price};
use serde_json::{Value, json};

use crate::adapters::{format_query_url, split_date_chunks};

pub const PIHPS_GRID_URL: &str = "https://www.bi.go.id/hargapangan/WebSite/TabelHarga/GetGridDataDaerah";
pub const PIHPS_PROVINCE_ID: i32 = 1; // Aceh
pub const PIHPS_TRADITIONAL_MARKET_TYPE: i32 = 1;
pub const PIHPS_DAILY_REPORT_TYPE: i32 = 1;
pub const MAX_BACKFILL_CHUNK_DAYS: i64 = 30;

fn build_series(commodity_code: &str, regency_code: &str, pihps_regency_id: i32) -> TimeSeriesSpec {
    let unit = commodity_by_code(commodity_code)
        .map(|c| c.unit)
        .unwrap_or("Rp/kg");
    TimeSeriesSpec {
        source_code: "PIHPS".into(),
        dataset_name: PIHPS_DAILY_DATASET.0.into(),
        collection: PIHPS_DAILY_DATASET.1.into(),
        series_key: format!("{commodity_code}:{regency_code}"),
        indicator: "harga".into(),
        unit: unit.into(),
        frequency: Frequency::Daily,
        commodity_code: Some(commodity_code.into()),
        regency_code: Some(regency_code.into()),
        source_url: format!("{PIHPS_GRID_URL}?province_id={PIHPS_PROVINCE_ID}&regency_id={pihps_regency_id}"),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

fn parse_ddmmyyyy(key: &str) -> Option<NaiveDate> {
    if key.len() != 10 {
        return None;
    }
    let bytes = key.as_bytes();
    if bytes[2] != b'/' || bytes[5] != b'/' {
        return None;
    }
    NaiveDate::parse_from_str(key, "%d/%m/%Y").ok()
}

/// Pure parser converting raw PIHPS `GetGridDataDaerah` JSON into validated `DataPoint`s.
pub fn parse_pihps_grid(
    payload: &Value,
    regency_code: &str,
    pihps_id: i32,
    source_url: &str,
) -> Result<FetchOutcome, CrawlerError> {
    let rows = match payload.get("data") {
        Some(Value::Array(rows)) => rows.as_slice(),
        // No prices for these days, as on a public holiday. Nothing is read, so nothing stored is touched.
        Some(Value::Null) => &[],
        _ => {
            return Err(CrawlerError::SchemaValidation(
                "bentuk respons PIHPS bukan objek dengan daftar `data`".into(),
            ));
        }
    };

    let mut outcome = FetchOutcome {
        request_count: 1,
        ..FetchOutcome::default()
    };

    for row in rows {
        let Some(obj) = row.as_object() else {
            continue;
        };
        let raw_name = obj.get("name").and_then(Value::as_str).unwrap_or("");
        let alias = normalize_alias(raw_name);
        if alias.is_empty() || PIHPS_IGNORED_ROWS.contains(&alias.as_str()) {
            continue;
        }
        let Some(commodity_code) = pihps_commodity_code(&alias) else {
            outcome.reject("komoditas_tak_terpetakan");
            continue;
        };
        let series = build_series(commodity_code, regency_code, pihps_id);
        for (k, cell) in obj {
            let Some(period) = parse_ddmmyyyy(k) else {
                continue;
            };
            if cell.is_null() {
                continue;
            }
            if let Some(s) = cell.as_str()
                && matches!(s.trim(), "" | "-" | "--" | "N/A" | "null")
            {
                continue;
            }
            let Some(value) = parse_decimal(cell) else {
                outcome.reject(REASON_NOT_NUMERIC);
                continue;
            };
            if let Some(reason) = validate_price(value, 0.0, "", "") {
                outcome.reject(reason);
                continue;
            }
            let mut attrs = BTreeMap::new();
            attrs.insert("pasar_tipe".into(), json!("pasar_tradisional"));
            outcome.points.push(DataPoint::fresh(
                series.clone(),
                period,
                value,
                source_url,
                attrs,
            ));
        }
    }
    Ok(outcome)
}

#[derive(Debug, Clone)]
pub struct PihpsBiAdapter {
    regions: Vec<String>,
    explicit_regions: bool,
}

impl PihpsBiAdapter {
    pub fn new(regions: Option<Vec<String>>) -> Self {
        let explicit_regions = regions.is_some();
        let regions = regions.unwrap_or_else(|| {
            REGENCIES.iter().map(|r| r.code.to_string()).collect()
        });
        Self { regions, explicit_regions }
    }

    async fn fetch_window(
        &self,
        client: &dyn HttpTransport,
        start_date: NaiveDate,
        end_date: NaiveDate,
        regency_codes: &[String],
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut combined = FetchOutcome::default();
        for regency_code in regency_codes {
            let Some(pihps_id) = pihps_regency_id(regency_code) else {
                continue;
            };
            let params = vec![
                ("price_type_id", PIHPS_TRADITIONAL_MARKET_TYPE.to_string()),
                ("comcat_id", String::new()),
                ("province_id", PIHPS_PROVINCE_ID.to_string()),
                ("regency_id", pihps_id.to_string()),
                ("market_id", String::new()),
                // Without the daily report type BI answers `200 {"data":[]}` for every region.
                ("tipe_laporan", PIHPS_DAILY_REPORT_TYPE.to_string()),
                ("start_date", start_date.format("%Y-%m-%d").to_string()),
                ("end_date", end_date.format("%Y-%m-%d").to_string()),
            ];
            let full_url = format_query_url(PIHPS_GRID_URL, &params);
            combined.request_count += 1;
            match client.get_json(PIHPS_GRID_URL, &params).await {
                Ok(payload) => match parse_pihps_grid(&payload, regency_code, pihps_id, &full_url) {
                    Ok(parsed) => {
                        let mut cap_params = BTreeMap::new();
                        for (k, v) in &params {
                            cap_params.insert((*k).to_string(), Value::String(v.clone()));
                        }
                        combined.raw_captures.push(RawCapture {
                            source_code: "PIHPS".into(),
                            dataset_name: PIHPS_DAILY_DATASET.0.into(),
                            endpoint: PIHPS_GRID_URL.into(),
                            params: cap_params,
                            payload,
                            partition_year: Some(chrono::Datelike::year(&end_date)),
                            capture_date: Some(end_date),
                        });
                        combined.points.extend(parsed.points);
                        for (k, v) in parsed.rejected_counts {
                            *combined.rejected_counts.entry(k).or_insert(0) += v;
                        }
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
impl SourceAdapter for PihpsBiAdapter {
    fn source_code(&self) -> &'static str {
        "PIHPS"
    }

    fn supports_backfill(&self) -> bool {
        true
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        vec![to_dataset(PIHPS_DAILY_DATASET)]
    }

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        PIHPS_GRID_URL.into()
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        let mut out = Vec::new();
        for regency_code in &self.regions {
            if let Some(pid) = pihps_regency_id(regency_code) {
                for commodity_code in PIHPS_COMMODITY_CODES {
                    out.push(build_series(commodity_code, regency_code, pid));
                }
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
        let window_start = target_date - Duration::days(7);
        Ok(vec![self.fetch_window(client, window_start, target_date, &self.regions).await?])
    }

    async fn fetch_backfill(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let targets: Vec<String> = if self.explicit_regions {
            self.regions.clone()
        } else {
            self.regions
                .iter()
                .filter(|code| PIHPS_REGENCIES_WITH_DATA.contains(&code.as_str()))
                .cloned()
                .collect()
        };
        let mut outcomes = Vec::new();
        for (s, e) in split_date_chunks(start_date, end_date, MAX_BACKFILL_CHUNK_DAYS) {
            outcomes.push(self.fetch_window(client, s, e, &targets).await?);
        }
        Ok(outcomes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_holiday_answer_without_prices_is_empty_and_not_an_error() {
        for payload in [json!({ "data": [] }), json!({ "data": null })] {
            let out = parse_pihps_grid(&payload, "1171", 1, "u").unwrap_or_else(|e| panic!("{payload}: {e}"));
            assert!(out.points.is_empty() && out.failed_count == 0, "{payload}");
        }
        assert!(parse_pihps_grid(&json!({ "pesan": "galat" }), "1171", 1, "u").is_err());
    }
}

//! Bapanas Panel Harga Pangan adapter (guarded unless `BAPANAS_API_KEY` is provided).

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, REGENCIES, bapanas_commodity_code, commodity_by_code, normalize_alias, regency_by_code,
};
use crawler_core::config::source_specs::{BAPANAS_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use crawler_core::validation::{REASON_NOT_NUMERIC, parse_decimal, validate_price};
use kernel::SecretString;
use serde_json::{Value, json};

pub const ACEH_PROVINCE_ID: i32 = 1;

fn resolve_regency_code(row: &serde_json::Map<String, Value>, default_code: &str) -> Option<String> {
    let raw_code = row
        .get("kabupaten_kode")
        .or_else(|| row.get("city_code"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if regency_by_code(raw_code).is_some() {
        return Some(raw_code.to_string());
    }
    let raw_name = normalize_alias(
        row.get("city_name")
            .or_else(|| row.get("kabupaten"))
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    if raw_name.is_empty() {
        return Some(default_code.to_string());
    }
    REGENCIES.iter().find(|reg| normalize_alias(reg.name).ends_with(&raw_name)).map(|reg| reg.code.to_string())
}

pub fn parse_bapanas_panel(
    payload: &Value,
    fallback_date: NaiveDate,
    source_url: &str,
    default_regency_code: &str,
) -> Result<FetchOutcome, CrawlerError> {
    let Some(rows) = payload.get("data").and_then(Value::as_array) else {
        return Err(CrawlerError::SchemaValidation(
            "respons Bapanas bukan objek dengan daftar `data`".into(),
        ));
    };

    let mut outcome = FetchOutcome {
        request_count: 1,
        ..FetchOutcome::default()
    };

    for row in rows {
        let Some(obj) = row.as_object() else {
            continue;
        };
        let raw_name = obj
            .get("name")
            .or_else(|| obj.get("komoditas"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let alias = normalize_alias(raw_name);
        let Some(commodity_code) = bapanas_commodity_code(&alias) else {
            outcome.reject("komoditas_tak_terpetakan");
            continue;
        };
        let Some(regency_code) = resolve_regency_code(obj, default_regency_code) else {
            outcome.reject("wilayah_tak_terpetakan");
            continue;
        };
        let Some(raw_price) = obj
            .get("today")
            .filter(|v| !v.is_null())
            .or_else(|| obj.get("price"))
            .or_else(|| obj.get("harga"))
        else {
            continue;
        };
        if let Some(s) = raw_price.as_str()
            && matches!(s.trim(), "" | "-" | "0")
        {
            continue;
        }
        let Some(val) = parse_decimal(raw_price) else {
            outcome.reject(REASON_NOT_NUMERIC);
            continue;
        };
        let ref_price = commodity_by_code(commodity_code)
            .map(|c| c.reference_price)
            .unwrap_or(0.0);
        if let Some(reason) = validate_price(val, ref_price, "", "") {
            outcome.reject(reason);
            continue;
        }
        let period = obj
            .get("date")
            .or_else(|| obj.get("tanggal"))
            .and_then(Value::as_str)
            .and_then(|s| s.get(..10))
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
            .unwrap_or(fallback_date);
        let unit = commodity_by_code(commodity_code)
            .map(|c| c.unit)
            .unwrap_or("Rp/kg");
        let series = TimeSeriesSpec {
            source_code: "BAPANAS".into(),
            dataset_name: BAPANAS_DATASET.0.into(),
            collection: BAPANAS_DATASET.1.into(),
            series_key: format!("{commodity_code}:{regency_code}"),
            indicator: "harga".into(),
            unit: unit.into(),
            frequency: Frequency::Daily,
            commodity_code: Some(commodity_code.into()),
            regency_code: Some(regency_code),
            source_url: source_url.into(),
            validation_status: "BELUM_DIVERIFIKASI".into(),
        };
        let mut attrs = BTreeMap::new();
        attrs.insert("panel".into(), json!("konsumen"));
        outcome
            .points
            .push(DataPoint::fresh(series, period, val, source_url, attrs));
    }
    Ok(outcome)
}

#[derive(Clone)]
pub struct BapanasPanelAdapter {
    api_key: Option<SecretString>,
    base_url: String,
}

impl std::fmt::Debug for BapanasPanelAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BapanasPanelAdapter")
            .field("has_api_key", &self.api_key.is_some())
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl BapanasPanelAdapter {
    pub fn new(api_key: Option<SecretString>, base_url: String) -> Self {
        Self {
            api_key,
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }
}

#[async_trait]
impl SourceAdapter for BapanasPanelAdapter {
    fn source_code(&self) -> &'static str {
        "BAPANAS"
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        vec![to_dataset(BAPANAS_DATASET)]
    }

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        self.base_url.clone()
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        Vec::new()
    }

    async fn fetch_daily(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let Some(api_key) = &self.api_key else {
            return Ok(vec![FetchOutcome::skipped(
                "API Panel Harga Bapanas memerlukan API key resmi atau sesi terdaftar",
                "ajukan akses resmi Bapanas dan isi BAPANAS_API_KEY",
            )]);
        };
        let endpoint = format!("{}/harga-pangan-informasi", self.base_url);
        let dt = target_date.format("%Y-%m-%d").to_string();
        let params = vec![
            ("province_id", ACEH_PROVINCE_ID.to_string()),
            ("level_harga_id", "3".to_string()),
            ("key", api_key.expose().to_string()),
            ("date", dt.clone()),
        ];
        let masked_url = client.redact_secrets(&format!("{endpoint}?province_id={ACEH_PROVINCE_ID}&date={dt}"));
        let payload = match client.get_json(&endpoint, &params).await {
            Ok(p) => p,
            Err(e @ CrawlerError::RobotsDisallowed(_)) | Err(e @ CrawlerError::Cancelled) => {
                return Err(e);
            }
            Err(e) => {
                let mut o = FetchOutcome {
                    request_count: 1,
                    failed_count: 1,
                    ..FetchOutcome::default()
                };
                o.warnings.push(client.redact_secrets(&e.to_string()));
                return Ok(vec![o]);
            }
        };
        // The request covers the whole province, so a row without a region is the province average.
        let mut outcome = parse_bapanas_panel(&payload, target_date, &masked_url, BPS_ACEH_PROVINCE_CODE)?;
        let mut cap_params = BTreeMap::new();
        cap_params.insert("province_id".into(), json!(ACEH_PROVINCE_ID));
        cap_params.insert("date".into(), json!(dt));
        outcome.raw_captures.push(RawCapture {
            source_code: "BAPANAS".into(),
            dataset_name: dataset.name.clone(),
            endpoint,
            params: cap_params,
            payload,
            partition_year: Some(target_date.year()),
            capture_date: Some(target_date),
        });
        Ok(vec![outcome])
    }
}

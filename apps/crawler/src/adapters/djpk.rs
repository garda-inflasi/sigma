//! DJPK Kemenkeu APBD portal XHR/JSON adapter plugin.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, REGENCIES, bps_to_djpk, djpk_to_bps,
};
use crawler_core::config::source_specs::{DJPK_APBD_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use crawler_core::validation::parse_decimal;
use serde_json::{Value, json};

pub const DJPK_DEFAULT_PERIODE: i32 = 12;

fn slug_indicator(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_underscore = false;
    for ch in raw.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() { "apbd_pos".into() } else { trimmed.to_string() }
}

fn build_series(region_code: &str, indicator: &str, endpoint: &str) -> TimeSeriesSpec {
    TimeSeriesSpec {
        source_code: "DJPK".into(),
        dataset_name: DJPK_APBD_DATASET.0.into(),
        collection: DJPK_APBD_DATASET.1.into(),
        series_key: format!("{indicator}:{region_code}"),
        indicator: indicator.into(),
        unit: "Rp".into(),
        frequency: Frequency::Annual,
        commodity_code: None,
        regency_code: Some(region_code.into()),
        source_url: endpoint.into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

pub fn parse_djpk_apbd_payload(
    payload: &Value,
    tahun: i32,
    provinsi: &str,
    pemda: &str,
    source_url: &str,
) -> Result<FetchOutcome, CrawlerError> {
    let Some(region_code) = djpk_to_bps(provinsi, pemda) else {
        let mut o = FetchOutcome::default();
        o.reject("wilayah_djpk_tak_terpetakan");
        return Ok(o);
    };
    let rows = if let Some(arr) = payload.as_array() {
        arr
    } else if let Some(arr) = payload
        .get("data")
        .or_else(|| payload.get("rows"))
        .or_else(|| payload.get("aaData"))
        .and_then(Value::as_array)
    {
        arr
    } else {
        return Err(CrawlerError::SchemaValidation(
            "daftar baris APBD DJPK tidak valid".into(),
        ));
    };

    let mut outcome = FetchOutcome::default();
    let period = NaiveDate::from_ymd_opt(tahun, 1, 1)
        .ok_or_else(|| CrawlerError::SchemaValidation(format!("tahun tidak valid: {tahun}")))?;

    for row in rows {
        let Some(obj) = row.as_object() else {
            continue;
        };
        let raw_name = obj
            .get("uraian")
            .or_else(|| obj.get("akun"))
            .or_else(|| obj.get("nama_akun"))
            .or_else(|| obj.get("label"))
            .and_then(Value::as_str)
            .unwrap_or("belanja_daerah")
            .trim();
        let raw_val = obj
            .get("realisasi")
            .filter(|v| !v.is_null())
            .or_else(|| obj.get("anggaran"))
            .or_else(|| obj.get("nilai"));
        let Some(val) = raw_val.and_then(parse_decimal).filter(|v| *v >= 0.0) else {
            outcome.reject("nilai_apbd_tidak_valid");
            continue;
        };
        let indicator = format!("apbd_{}", slug_indicator(raw_name));
        let mut attrs = BTreeMap::new();
        attrs.insert("provinsi".into(), json!(provinsi));
        attrs.insert("pemda".into(), json!(pemda));
        attrs.insert("tahun".into(), json!(tahun));
        attrs.insert("uraian".into(), json!(raw_name));
        outcome.points.push(DataPoint::fresh(
            build_series(region_code, &indicator, source_url),
            period,
            val,
            source_url,
            attrs,
        ));
    }
    Ok(outcome)
}

#[derive(Debug, Clone)]
pub struct DjpkKemenkeuAdapter {
    base_url: String,
    regions: Vec<String>,
}

impl DjpkKemenkeuAdapter {
    pub fn new(base_url: String, regions: Option<Vec<String>>) -> Self {
        let regions = regions.unwrap_or_else(|| {
            let mut v = Vec::with_capacity(1 + REGENCIES.len());
            v.push(BPS_ACEH_PROVINCE_CODE.into());
            v.extend(REGENCIES.iter().map(|r| r.code.to_string()));
            v
        });
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            regions,
        }
    }

    async fn fetch_years(
        &self,
        client: &dyn HttpTransport,
        years: &[i32],
        capture_date: NaiveDate,
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut combined = FetchOutcome::default();
        for region_code in &self.regions {
            let Some((provinsi, pemda)) = bps_to_djpk(region_code) else {
                continue;
            };
            for &tahun in years {
                let params = vec![
                    ("periode", DJPK_DEFAULT_PERIODE.to_string()),
                    ("provinsi", provinsi.into()),
                    ("pemda", pemda.into()),
                    ("tahun", tahun.to_string()),
                ];
                combined.request_count += 1;
                match client.get_json(&self.base_url, &params).await {
                    Ok(payload) => match parse_djpk_apbd_payload(&payload, tahun, provinsi, pemda, &self.base_url) {
                        Ok(parsed) => {
                            let mut cap_params = BTreeMap::new();
                            cap_params.insert("periode".into(), json!(DJPK_DEFAULT_PERIODE));
                            cap_params.insert("provinsi".into(), json!(provinsi));
                            cap_params.insert("pemda".into(), json!(pemda));
                            cap_params.insert("tahun".into(), json!(tahun));
                            combined.raw_captures.push(RawCapture {
                                source_code: "DJPK".into(),
                                dataset_name: DJPK_APBD_DATASET.0.into(),
                                endpoint: self.base_url.clone(),
                                params: cap_params,
                                payload,
                                partition_year: Some(tahun),
                                capture_date: Some(capture_date),
                            });
                            combined.merge(parsed);
                        }
                        Err(e) => {
                            combined.failed_count += 1;
                            combined.warnings.push(format!("DJPK {region_code} {tahun}: {e}"));
                        }
                    },
                    Err(CrawlerError::RobotsDisallowed(msg)) => {
                        combined.request_count = combined.request_count.saturating_sub(1);
                        combined.skipped_reason = Some(format!(
                            "DILEWATI: robots.txt melarang jalur {}",
                            client.redact_secrets(&msg)
                        ));
                        return Ok(combined);
                    }
                    Err(e @ CrawlerError::Cancelled) => return Err(e),
                    Err(e) => {
                        combined.failed_count += 1;
                        combined.warnings.push(client.redact_secrets(&format!("DJPK {region_code} {tahun}: {e}")));
                    }
                }
            }
        }
        Ok(combined)
    }
}

#[async_trait]
impl SourceAdapter for DjpkKemenkeuAdapter {
    fn source_code(&self) -> &'static str {
        "DJPK"
    }

    fn supports_backfill(&self) -> bool {
        true
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        vec![to_dataset(DJPK_APBD_DATASET)]
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        self.regions
            .iter()
            .map(|code| build_series(code, "apbd_belanja_daerah", &self.base_url))
            .collect()
    }

    async fn fetch_daily(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![self.fetch_years(client, &[target_date.year() - 1, target_date.year()], target_date).await?])
    }

    async fn fetch_backfill(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let years: Vec<i32> = (start_date.year()..=end_date.year()).collect();
        Ok(vec![self.fetch_years(client, &years, end_date).await?])
    }
}

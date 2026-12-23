//! BPS RI & BPS Aceh 70-table crawler plugin supporting Types 1, 2 & 3 with Aceh region filtering.

use std::collections::BTreeMap;

use async_trait::async_trait;
use chrono::{NaiveDate, Utc};
use crawler_core::config::{
    BPS_70_TABLES, BPS_ACEH_PROVINCE_CODE, BpsTableSourceSpec, REGENCIES, normalize_alias,
    reference_catalog::parse_indonesian_month,
};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use serde_json::json;

use crate::adapters::bps_html_table::{BpsExtractedRecord, extract_bps_table_from_response};

fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut prev_us = false;
    for ch in normalize_alias(text).chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() { "nilai".into() } else { trimmed.to_string() }
}

fn strip_years(text: &str) -> String {
    text.split_whitespace()
        .filter(|tok| !(tok.len() == 4 && tok.bytes().all(|b| b.is_ascii_digit()) && (tok.starts_with("19") || tok.starts_with("20"))))
        .collect::<Vec<_>>()
        .join(" ")
}

fn resolve_period(rec: &BpsExtractedRecord, fallback_date: NaiveDate) -> (NaiveDate, Frequency) {
    let year = rec.tahun.unwrap_or_else(|| chrono::Datelike::year(&fallback_date));
    if let Some(m) = parse_indonesian_month(&rec.periode) {
        let dt = NaiveDate::from_ymd_opt(year, m, 1).unwrap_or(fallback_date);
        (dt, Frequency::Monthly)
    } else {
        let dt = NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or(fallback_date);
        (dt, Frequency::Annual)
    }
}

pub fn records_to_fetch_outcome(
    records: &[BpsExtractedRecord],
    spec: &BpsTableSourceSpec,
    dataset: &DatasetDefinition,
    raw_payload: serde_json::Value,
    fmt: &str,
    target_date: NaiveDate,
) -> FetchOutcome {
    let mut outcome = FetchOutcome {
        request_count: 1,
        ..FetchOutcome::default()
    };

    for rec in records {
        let Some(nilai) = rec.nilai else {
            outcome.reject("nilai_kosong_atau_strip");
            continue;
        };
        let (period, freq) = resolve_period(rec, target_date);
        let col_ctx = slug(&strip_years(&rec.kolom));
        let mut sub_key = if !rec.komoditi.is_empty() {
            format!("{}_{col_ctx}", slug(&rec.komoditi))
        } else if col_ctx == "nilai" && !rec.sub_kelompok.is_empty() {
            slug(&rec.sub_kelompok)
        } else {
            col_ctx
        };
        sub_key.truncate(72);
        let sub_key = sub_key.trim_matches('_');
        let sub_key = if sub_key.is_empty() { "nilai" } else { sub_key };

        let unit = if let Some(satuan) = rec.extras.get("satuan") {
            satuan.as_str()
        } else if spec.category.contains("inflasi")
            || sub_key.contains("tpt")
            || spec.category.contains("prevalensi")
        {
            "persen"
        } else {
            "indeks/satuan"
        };

        let mut indicator = format!("{}_{sub_key}", spec.dataset_slug);
        indicator.truncate(80);
        let series = TimeSeriesSpec {
            source_code: "BPS_TABLES".into(),
            dataset_name: dataset.name.clone(),
            collection: dataset.collection.clone(),
            series_key: format!("{}:{sub_key}:{}", spec.dataset_slug, rec.kode_bps),
            indicator,
            unit: unit.into(),
            frequency: freq,
            commodity_code: None,
            regency_code: Some(rec.kode_bps.clone()),
            source_url: spec.url.into(),
            validation_status: "BELUM_DIVERIFIKASI".into(),
        };

        let mut attrs = BTreeMap::new();
        attrs.insert("judul_tabel".into(), json!(rec.judul_tabel));
        attrs.insert("instansi_sumber".into(), json!(rec.instansi_sumber));
        attrs.insert("url_sumber".into(), json!(rec.url_sumber));
        attrs.insert("kategori_data".into(), json!(rec.kategori_data));
        attrs.insert("waktu_crawl".into(), json!(rec.waktu_crawl));
        attrs.insert("tahun".into(), json!(rec.tahun));
        attrs.insert("periode_label".into(), json!(rec.periode));
        attrs.insert("kolom".into(), json!(rec.kolom));
        attrs.insert("sub_kelompok".into(), json!(rec.sub_kelompok));
        attrs.insert("wilayah".into(), json!(rec.wilayah));
        if !rec.komoditi.is_empty() {
            attrs.insert("komoditi".into(), json!(rec.komoditi));
        }
        for (k, v) in &rec.extras {
            attrs.insert(k.clone(), json!(v));
        }
        outcome
            .points
            .push(DataPoint::fresh(series, period, nilai, spec.url, attrs));
    }

    let mut cap_params = BTreeMap::new();
    cap_params.insert("table_index".into(), json!(spec.index));
    cap_params.insert("table_type".into(), json!(spec.table_type()));
    outcome.raw_captures.push(RawCapture {
        source_code: "BPS_TABLES".into(),
        dataset_name: dataset.name.clone(),
        endpoint: spec.url.into(),
        params: cap_params,
        payload: json!({
            "metadata": {
                "judul_tabel": spec.title,
                "instansi_sumber": spec.institution,
                "url_sumber": spec.url,
                "kategori_data": spec.category,
                "format_sumber": fmt,
            },
            "raw_payload": raw_payload,
            "record_count": records.len(),
        }),
        partition_year: None,
        capture_date: Some(target_date),
    });

    outcome
}

#[derive(Debug, Clone)]
pub struct BpsStatTablesAdapter {
    regions: Vec<String>,
    specs: &'static [BpsTableSourceSpec],
}

impl BpsStatTablesAdapter {
    pub fn new(regions: Option<Vec<String>>) -> Self {
        let regions = regions.unwrap_or_else(|| {
            let mut v = Vec::with_capacity(1 + REGENCIES.len());
            v.push(BPS_ACEH_PROVINCE_CODE.into());
            v.extend(REGENCIES.iter().map(|r| r.code.to_string()));
            v
        });
        Self {
            regions,
            specs: BPS_70_TABLES,
        }
    }

    fn find_spec(&self, dataset_name: &str) -> Option<&'static BpsTableSourceSpec> {
        self.specs.iter().find(|s| s.dataset_name() == dataset_name)
    }
}

#[async_trait]
impl SourceAdapter for BpsStatTablesAdapter {
    fn source_code(&self) -> &'static str {
        "BPS_TABLES"
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        self.specs
            .iter()
            .map(|s| DatasetDefinition::new(s.dataset_name(), s.collection, "daily", 35, 0))
            .collect()
    }

    fn target_url(&self, dataset: &DatasetDefinition) -> String {
        self.find_spec(&dataset.name).map(|s| s.url.to_string()).unwrap_or_default()
    }

    fn expected_series(&self, dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        let Some(spec) = self.find_spec(&dataset.name) else {
            return Vec::new();
        };
        let freq = if spec.category.starts_with("ihk") || spec.category.starts_with("inflasi") {
            Frequency::Monthly
        } else {
            Frequency::Annual
        };
        let codes: Vec<&str> = if spec.aceh_specific_rows {
            vec![BPS_ACEH_PROVINCE_CODE]
        } else {
            self.regions.iter().map(String::as_str).collect()
        };
        codes
            .into_iter()
            .map(|code| TimeSeriesSpec {
                source_code: "BPS_TABLES".into(),
                dataset_name: dataset.name.clone(),
                collection: dataset.collection.clone(),
                series_key: format!("{}:{code}", spec.dataset_slug),
                indicator: spec.dataset_slug.into(),
                unit: "indeks/satuan".into(),
                frequency: freq,
                commodity_code: None,
                regency_code: Some(code.into()),
                source_url: spec.url.into(),
                validation_status: "BELUM_DIVERIFIKASI".into(),
            })
            .collect()
    }

    async fn fetch_daily(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        target_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let Some(spec) = self.find_spec(&dataset.name) else {
            return Ok(vec![FetchOutcome::default()]);
        };
        let html_text = match client.get_text(spec.url, &[]).await {
            Ok(t) => t,
            Err(CrawlerError::RobotsDisallowed(msg)) => {
                let mut o = FetchOutcome::skipped(
                    format!("robots.txt melarang {}", client.redact_secrets(&msg)),
                    "gunakan WebAPI BPS resmi atau sesuaikan jadwal",
                );
                o.failed_series = self.expected_series(dataset);
                return Ok(vec![o]);
            }
            Err(e @ CrawlerError::Cancelled) => return Err(e),
            Err(e) => {
                let mut o = FetchOutcome {
                    request_count: 1,
                    failed_count: 1,
                    failed_series: self.expected_series(dataset),
                    ..FetchOutcome::default()
                };
                o.warnings.push(client.redact_secrets(&format!("#{} {}: {e}", spec.index, spec.dataset_slug)));
                return Ok(vec![o]);
            }
        };

        let crawl_iso = Utc::now().to_rfc3339();
        let (fmt, raw_payload, records, _) =
            match extract_bps_table_from_response(&html_text, spec, &crawl_iso) {
                Ok(parsed) => parsed,
                Err(e @ CrawlerError::UnsupportedLayout(_)) => {
                    let mut o = FetchOutcome::skipped(e.to_string(), "tambahkan parser khusus bila tabel ini dibutuhkan");
                    o.failed_series = self.expected_series(dataset);
                    return Ok(vec![o]);
                }
                Err(e) => {
                    let mut o = FetchOutcome {
                        request_count: 1,
                        failed_count: 1,
                        failed_series: self.expected_series(dataset),
                        ..FetchOutcome::default()
                    };
                    o.warnings.push(format!("#{} {}: {e}", spec.index, spec.dataset_slug));
                    return Ok(vec![o]);
                }
            };

        let filtered: Vec<BpsExtractedRecord> = records
            .into_iter()
            .filter(|r| self.regions.iter().any(|sel| sel == &r.kode_bps))
            .collect();
        tracing::info!(
            index = spec.index,
            format = %fmt,
            aceh_rows = filtered.len(),
            "BPS_TABLES extracted"
        );
        Ok(vec![records_to_fetch_outcome(
            &filtered,
            spec,
            dataset,
            raw_payload,
            &fmt,
            target_date,
        )])
    }
}

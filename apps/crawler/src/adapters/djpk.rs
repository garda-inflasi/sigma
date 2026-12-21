//! DJPK Kemenkeu regional budget (APBD) from the export of the "Portal Data SIKD".

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, REGENCIES, bps_to_djpk,
};
use crawler_core::config::source_specs::{DJPK_APBD_DATASET, to_dataset};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use serde_json::{Value, json};

use crate::adapters::bps_html_table::strip_html_tags;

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

/// One budget line of the export: account name, budget, realisation (Rp).
#[derive(Debug, Clone, PartialEq)]
pub struct ApbdRow {
    pub akun: String,
    pub anggaran: Option<f64>,
    pub realisasi: Option<f64>,
}

/// Read the portal's APBD export, an Excel 2003 XML workbook with full rupiah amounts.
///
/// The page itself only shows amounts rounded to billions, and there is no JSON API.
pub fn parse_apbd_export(xml: &str) -> Result<Vec<ApbdRow>, CrawlerError> {
    let unexpected = |what: &str| CrawlerError::SchemaValidation(format!("ekspor APBD DJPK: {what}"));
    if !xml.contains("<Workbook") {
        return Err(unexpected("isi bukan workbook XML"));
    }
    let mut rows = xml.split("<Row").skip(1).map(|row| {
        row.split("<Cell")
            .skip(1)
            .map(|cell| {
                let cell = cell.split("</Cell>").next().unwrap_or("");
                strip_html_tags(cell.split_once('>').map_or("", |(_, content)| content))
            })
            .collect::<Vec<String>>()
    });
    let header: Vec<String> = rows.next().unwrap_or_default().iter().map(|h| h.to_lowercase()).collect();
    if !matches!(header.as_slice(), [a, b, c, ..] if a == "akun" && b.starts_with("anggaran") && c == "realisasi") {
        return Err(unexpected(&format!("kolom berubah menjadi [{}]", header.join(", "))));
    }
    // Amounts are plain XML numbers ("1429719545380.9"), not Indonesian notation.
    let amount = |cell: Option<&String>| cell.and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
    Ok(rows
        .filter(|cells| cells.first().is_some_and(|akun| !akun.is_empty()))
        .map(|cells| ApbdRow { akun: cells[0].clone(), anggaran: amount(cells.get(1)), realisasi: amount(cells.get(2)) })
        .collect())
}

/// Budget and realisation become separate series: one must never stand in for the other.
pub fn apbd_outcome(rows: &[ApbdRow], tahun: i32, region_code: &str, source_url: &str) -> Result<FetchOutcome, CrawlerError> {
    let period = NaiveDate::from_ymd_opt(tahun, 1, 1)
        .ok_or_else(|| CrawlerError::SchemaValidation(format!("tahun tidak valid: {tahun}")))?;
    let mut outcome = FetchOutcome::default();
    if rows.is_empty() {
        outcome.reject("apbd_belum_tersedia");
    }
    let mut seen = BTreeSet::new();
    for row in rows {
        let slug = slug_indicator(&row.akun);
        // A group with a single item repeats its name ("Belanja Pegawai"); the first line is the group total.
        if !seen.insert(slug.clone()) {
            outcome.reject("rincian_bernama_sama_dengan_kelompok");
            continue;
        }
        for (jenis, nilai) in [("anggaran", row.anggaran), ("realisasi", row.realisasi)] {
            let Some(nilai) = nilai else {
                outcome.reject("nilai_apbd_tidak_valid");
                continue;
            };
            let attrs = BTreeMap::from([
                ("akun".to_string(), json!(row.akun)),
                ("jenis_nilai".to_string(), json!(jenis)),
                ("tahun".to_string(), json!(tahun)),
            ]);
            let series = build_series(region_code, &format!("apbd_{slug}_{jenis}"), source_url);
            outcome.points.push(DataPoint::fresh(series, period, nilai, source_url, attrs));
        }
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
                let params = [
                    ("type", "apbd".to_string()),
                    ("periode", DJPK_DEFAULT_PERIODE.to_string()),
                    ("tahun", tahun.to_string()),
                    ("provinsi", provinsi.into()),
                    ("pemda", pemda.into()),
                ];
                combined.request_count += 1;
                match client.get_text(&self.base_url, &params).await {
                    Ok(xml) => {
                        let parsed = parse_apbd_export(&xml).and_then(|rows| {
                            Ok((apbd_outcome(&rows, tahun, region_code, &self.base_url)?, rows))
                        });
                        match parsed {
                            Ok((outcome, rows)) => {
                                let lines: Vec<Value> =
                                    rows.iter().map(|r| json!([r.akun, r.anggaran, r.realisasi])).collect();
                                combined.raw_captures.push(RawCapture {
                                    source_code: "DJPK".into(),
                                    dataset_name: DJPK_APBD_DATASET.0.into(),
                                    endpoint: self.base_url.clone(),
                                    params: params.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect(),
                                    payload: json!({ "kolom": ["akun", "anggaran", "realisasi"], "baris": lines }),
                                    partition_year: Some(tahun),
                                    capture_date: Some(capture_date),
                                });
                                combined.merge(outcome);
                            }
                            Err(e) => {
                                combined.failed_count += 1;
                                combined.warnings.push(format!("DJPK {region_code} {tahun}: {e}"));
                            }
                        }
                    }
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
            .map(|code| build_series(code, "apbd_belanja_daerah_realisasi", &self.base_url))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crawler_core::config::reference_catalog::{DJPK_TO_BPS_REGIONS, regency_by_code};

    fn workbook(rows: &[[&str; 4]]) -> String {
        let cell = |v: &str, t: &str| format!("<Cell><Data ss:Type=\"{t}\">{v}</Data></Cell>");
        let body: String = rows
            .iter()
            .map(|r| {
                format!("<Row>{}{}{}{}</Row>", cell(r[0], "String"), cell(r[1], "Number"), cell(r[2], "Number"), cell(r[3], "String"))
            })
            .collect();
        format!(
            "<?xml version=\"1.0\"?><Workbook xmlns:ss=\"urn:x\"><Worksheet><Table>{}{body}</Table></Worksheet></Workbook>",
            "<Row><Cell><Data ss:Type=\"String\">Akun</Data></Cell><Cell><Data ss:Type=\"String\">Anggaran</Data></Cell>\
             <Cell><Data ss:Type=\"String\">Realisasi</Data></Cell><Cell><Data ss:Type=\"String\">Persentase</Data></Cell></Row>"
        )
    }

    /// Lines of the real export for Kota Banda Aceh, 2025.
    #[test]
    fn export_keeps_full_amounts_and_separates_budget_from_realisation() {
        let xml = workbook(&[
            [" Belanja Daerah", "1476360993273", "1431961040000", "96.99"],
            [" Belanja Pegawai", "568374003483", "588587030564", "103.56"],
            [" Belanja Pegawai", "568374003483", "588587030564", "103.56"],
            [" Pembiayaan Daerah", "-2800000000", "14925150481.49", "207.29"],
            [" Hibah &amp; Bantuan", "", "0", "0"],
        ]);
        let rows = parse_apbd_export(&xml).unwrap_or_default();
        assert_eq!(rows.len(), 5);
        let out = apbd_outcome(&rows, 2025, "1171", "https://djpk").unwrap_or_default();
        let got: Vec<(&str, f64)> = out.points.iter().map(|p| (p.series.series_key.as_str(), p.value.unwrap_or(f64::NAN))).collect();
        assert_eq!(
            got,
            [
                ("apbd_belanja_daerah_anggaran:1171", 1_476_360_993_273.0),
                ("apbd_belanja_daerah_realisasi:1171", 1_431_961_040_000.0),
                ("apbd_belanja_pegawai_anggaran:1171", 568_374_003_483.0),
                ("apbd_belanja_pegawai_realisasi:1171", 588_587_030_564.0),
                ("apbd_pembiayaan_daerah_anggaran:1171", -2_800_000_000.0),
                ("apbd_pembiayaan_daerah_realisasi:1171", 14_925_150_481.49),
                ("apbd_hibah_bantuan_realisasi:1171", 0.0),
            ]
        );
    }

    #[test]
    fn changed_or_missing_export_is_an_error_not_empty_data() {
        assert!(parse_apbd_export("<!DOCTYPE html><title>Portal Data SIKD</title>").is_err());
        assert!(parse_apbd_export(&workbook(&[]).replace("Realisasi", "Pagu")).is_err());
        let none = apbd_outcome(&[], 2027, "11", "https://djpk").unwrap_or_default();
        assert!(none.points.is_empty() && none.rejected_counts.contains_key("apbd_belum_tersedia"));
    }

    /// Region list of the portal (`<select name="pemda">`), read on 2026-12-21.
    #[test]
    fn region_codes_follow_the_portal() {
        let portal = [
            "Provinsi Aceh", "Kab. Aceh Barat", "Kab. Aceh Besar", "Kab. Aceh Selatan", "Kab. Aceh Singkil",
            "Kab. Aceh Tengah", "Kab. Aceh Tenggara", "Kab. Aceh Timur", "Kab. Aceh Utara", "Kab. Bireuen", "Kab. Pidie",
            "Kab. Simeulue", "Kota Banda Aceh", "Kota Sabang", "Kota Langsa", "Kota Lhokseumawe", "Kab. Gayo Lues",
            "Kab. Aceh Barat Daya", "Kab. Aceh Jaya", "Kab. Nagan Raya", "Kab. Aceh Tamiang", "Kab. Bener Meriah",
            "Kab. Pidie Jaya", "Kota Subulussalam",
        ];
        assert_eq!(DJPK_TO_BPS_REGIONS.len(), portal.len());
        for (i, name) in portal.iter().enumerate() {
            let ((provinsi, pemda), code) = DJPK_TO_BPS_REGIONS[i];
            assert_eq!((provinsi, pemda), ("01", format!("{i:02}").as_str()));
            assert_eq!(regency_by_code(code).map_or("Provinsi Aceh", |r| r.name), *name);
            assert_eq!(bps_to_djpk(code), Some((provinsi, pemda)));
        }
    }
}

//! DJPK Kemenkeu regional budgets (APBD) of every province and regency, per month, from the export of the "Portal
//! Data SIKD".
//!
//! Budget and realisation are cumulative up to the month (`periode` 1..12) and in full rupiah. The region codes are
//! read from the portal itself; Aceh is mapped to BPS codes and always comes first. The BPS code of any other region
//! is left empty, because DJPK numbers them in its own order and a guess would attach a budget to the wrong region.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate, Weekday};
use crawler_core::config::reference_catalog::{DJPK_TO_BPS_REGIONS, djpk_to_bps, regency_by_code};
use crawler_core::config::source_specs::{DJPK_APBD_DATASET, DJPK_FIRST_YEAR, to_dataset};
use crawler_core::domain::{
    BLOCKED_CAPTCHA, CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use crawler_core::incremental::{CrawlChunk, rolling_window, year_chunks};
use serde_json::{Value, json};

use crate::adapters::bps_html_table::strip_html_tags;

/// DJPK code of Aceh.
const ACEH: &str = "01";
/// Highest province code asked for; codes the portal does not list cost one request per run.
const LAST_PROVINCE: u32 = 40;
/// Months of the current year read again by a daily run: regions report late and revise.
const DAILY_MONTHS: u32 = 3;
/// Last month in which the final figures of the year before are still being revised (audited accounts are due in June).
const REVISION_UNTIL_MONTH: u32 = 6;
/// Requests in a row that may fail before the rest of a piece is left for the next run.
const MAX_CONSECUTIVE_FAILURES: usize = 4;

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

/// Region of the portal: codes, name, and the BPS code where it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DjpkRegion {
    pub provinsi: String,
    pub pemda: String,
    pub nama: String,
}

impl DjpkRegion {
    pub fn bps_code(&self) -> Option<&'static str> {
        djpk_to_bps(&self.provinsi, &self.pemda)
    }

    /// Region part of a series key: the BPS code, else `D<provinsi><pemda>`.
    fn key(&self) -> String {
        self.bps_code().map_or_else(|| format!("D{}{}", self.provinsi, self.pemda), str::to_string)
    }
}

/// `:M` marks a monthly cumulative series; runs before December 2026 stored one figure per year without it.
fn build_series(region: &DjpkRegion, indicator: &str, endpoint: &str) -> TimeSeriesSpec {
    TimeSeriesSpec {
        source_code: "DJPK".into(),
        dataset_name: DJPK_APBD_DATASET.0.into(),
        collection: DJPK_APBD_DATASET.1.into(),
        series_key: format!("{indicator}:{}:M", region.key()),
        indicator: indicator.into(),
        unit: "Rp".into(),
        frequency: Frequency::Monthly,
        commodity_code: None,
        regency_code: region.bps_code().map(str::to_string),
        source_url: endpoint.into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

/// Options of `<select name="...">` on the portal page as `(value, label)`, without the "choose one" entries.
pub fn parse_select_options(html: &str, name: &str) -> Vec<(String, String)> {
    let attribute = |tag: &str, attr: &str| -> Option<String> {
        ['"', '\''].iter().find_map(|q| {
            let start = tag.find(&format!("{attr}={q}"))? + attr.len() + 2;
            Some(tag[start..].split(*q).next()?.trim().to_string())
        })
    };
    html.split("<select")
        .skip(1)
        .filter_map(|part| {
            let (tag, rest) = part.split_once('>')?;
            (attribute(tag, "name")? == name).then(|| rest.split("</select>").next().unwrap_or(""))
        })
        .flat_map(|body| body.split("<option").skip(1))
        .filter_map(|option| {
            let (tag, rest) = option.split_once('>')?;
            let value = attribute(tag, "value")?;
            let numeric = !value.is_empty() && value.len() <= 3 && value.bytes().all(|b| b.is_ascii_digit());
            numeric.then(|| (value, strip_html_tags(rest.split("</option>").next().unwrap_or(""))))
        })
        .collect()
}

/// One budget line of the export: account name, budget and realisation (Rp), realised share (%).
#[derive(Debug, Clone, PartialEq)]
pub struct ApbdRow {
    pub akun: String,
    pub anggaran: Option<f64>,
    pub realisasi: Option<f64>,
    pub persentase: Option<f64>,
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
        .map(|cells| ApbdRow {
            akun: cells[0].clone(),
            anggaran: amount(cells.get(1)),
            realisasi: amount(cells.get(2)),
            persentase: amount(cells.get(3)),
        })
        .collect())
}

/// Budget and realisation become separate series: one must never stand in for the other.
///
/// A region without a report for the month is listed with zeros only; that is missing data, not a budget of nothing.
pub fn apbd_outcome(
    rows: &[ApbdRow],
    (tahun, periode): (i32, u32),
    region: &DjpkRegion,
    source_url: &str,
) -> Result<FetchOutcome, CrawlerError> {
    let period = NaiveDate::from_ymd_opt(tahun, periode, 1)
        .ok_or_else(|| CrawlerError::SchemaValidation(format!("periode tidak valid: {tahun}-{periode}")))?;
    let mut outcome = FetchOutcome::default();
    if rows.iter().all(|r| r.anggaran.unwrap_or(0.0) == 0.0 && r.realisasi.unwrap_or(0.0) == 0.0) {
        outcome.reject("apbd_belum_tersedia");
        return Ok(outcome);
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
                ("periode".to_string(), json!(periode)),
                ("provinsi_kode".to_string(), json!(region.provinsi)),
                ("pemda_kode".to_string(), json!(region.pemda)),
                ("pemda_nama".to_string(), json!(region.nama)),
                ("persentase_realisasi".to_string(), json!(row.persentase)),
            ]);
            let series = build_series(region, &format!("apbd_{slug}_{jenis}"), source_url);
            outcome.points.push(DataPoint::fresh(series, period, nilai, source_url, attrs));
        }
    }
    Ok(outcome)
}

/// Months `(year, month)` a daily run reads: the last few of this year, and the closing month of last year while it
/// is still being revised.
pub fn daily_periods(today: NaiveDate) -> Vec<(i32, u32)> {
    let first = today.month().saturating_sub(DAILY_MONTHS - 1).max(1);
    let mut out: Vec<(i32, u32)> = (first..=today.month()).rev().map(|m| (today.year(), m)).collect();
    if today.month() <= REVISION_UNTIL_MONTH {
        out.push((today.year() - 1, 12));
    }
    out
}

/// Provinces of a daily run: Aceh every day, every other one once a week (the slot runs Monday to Saturday).
pub fn daily_provinces(today: NaiveDate, nationwide: bool) -> Vec<String> {
    let mut out = vec![ACEH.to_string()];
    if nationwide && today.weekday() != Weekday::Sun {
        let turn = today.weekday().num_days_from_monday();
        out.extend((2..=LAST_PROVINCE).filter(|p| p % 6 == turn).map(|p| format!("{p:02}")));
    }
    out
}

pub struct DjpkKemenkeuAdapter {
    export_url: String,
    page_url: String,
    /// BPS codes to read; empty = every region of a piece.
    only: Vec<String>,
    nationwide: bool,
    catalogue: Mutex<HashMap<String, Vec<DjpkRegion>>>,
}

impl std::fmt::Debug for DjpkKemenkeuAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DjpkKemenkeuAdapter")
            .field("export_url", &self.export_url)
            .field("nationwide", &self.nationwide)
            .finish_non_exhaustive()
    }
}

impl DjpkKemenkeuAdapter {
    pub fn new(base_url: &str, nationwide: bool, regions: Option<Vec<String>>) -> Self {
        let export_url = base_url.trim_end_matches('/').to_string();
        let page_url = match export_url.strip_suffix("/csv_apbd") {
            Some(portal) => format!("{portal}/data/apbd"),
            None => export_url.clone(),
        };
        let only = regions.unwrap_or_default();
        Self { export_url, page_url, nationwide: nationwide && only.is_empty(), only, catalogue: Mutex::default() }
    }

    /// Regions of one province as the portal lists them; empty when the portal does not know the province.
    async fn regions_of(&self, client: &dyn HttpTransport, provinsi: &str, tahun: i32) -> Result<Vec<DjpkRegion>, CrawlerError> {
        let broken = || CrawlerError::SchemaValidation("cache katalog DJPK rusak".into());
        if let Some(known) = self.catalogue.lock().map_err(|_| broken())?.get(provinsi) {
            return Ok(known.clone());
        }
        let params = [
            ("periode", "12".to_string()),
            ("tahun", tahun.to_string()),
            ("provinsi", provinsi.to_string()),
            ("pemda", "00".to_string()),
        ];
        let html = client.get_text(&self.page_url, &params).await?;
        let provinces = parse_select_options(&html, "provinsi");
        if provinces.is_empty() {
            return Err(CrawlerError::SchemaValidation("halaman APBD DJPK tidak lagi memuat daftar provinsi".into()));
        }
        // For an unknown province the portal may fall back to another one; its regions must not be taken for these.
        let regions: Vec<DjpkRegion> = if provinces.iter().any(|(code, _)| code == provinsi) {
            parse_select_options(&html, "pemda")
                .into_iter()
                .filter(|(code, _)| code.len() == 2)
                .map(|(pemda, nama)| DjpkRegion { provinsi: provinsi.to_string(), pemda, nama })
                .collect()
        } else {
            Vec::new()
        };
        self.catalogue.lock().map_err(|_| broken())?.insert(provinsi.to_string(), regions.clone());
        Ok(regions)
    }

    /// Aceh never depends on the catalogue page: its codes are known.
    fn aceh_regions(&self) -> Vec<DjpkRegion> {
        DJPK_TO_BPS_REGIONS
            .iter()
            .filter(|(_, bps)| self.only.is_empty() || self.only.iter().any(|o| o == bps))
            .map(|((provinsi, pemda), bps)| DjpkRegion {
                provinsi: (*provinsi).to_string(),
                pemda: (*pemda).to_string(),
                nama: regency_by_code(bps).map_or_else(|| "Provinsi Aceh".to_string(), |r| r.name.to_string()),
            })
            .collect()
    }

    async fn fetch_province(
        &self,
        client: &dyn HttpTransport,
        provinsi: &str,
        periods: &[(i32, u32)],
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut combined = FetchOutcome::default();
        let newest_year = periods.iter().map(|(y, _)| *y).max().unwrap_or(DJPK_FIRST_YEAR);
        let regions = if provinsi == ACEH {
            self.aceh_regions()
        } else {
            combined.request_count += 1;
            match self.regions_of(client, provinsi, newest_year).await {
                Ok(regions) => regions,
                Err(e) => return stopped(client, combined, provinsi, &format!("katalog provinsi {provinsi}"), e),
            }
        };
        let mut in_a_row = 0;
        for region in &regions {
            for &(tahun, periode) in periods {
                let params = [
                    ("type", "apbd".to_string()),
                    ("periode", periode.to_string()),
                    ("tahun", tahun.to_string()),
                    ("provinsi", region.provinsi.clone()),
                    ("pemda", region.pemda.clone()),
                ];
                let what = format!("DJPK {} {tahun}-{periode:02}", region.key());
                combined.request_count += 1;
                let result = client.get_text(&self.export_url, &params).await.and_then(|xml| {
                    let rows = parse_apbd_export(&xml)?;
                    Ok((apbd_outcome(&rows, (tahun, periode), region, &self.export_url)?, rows))
                });
                match result {
                    Ok((outcome, rows)) => {
                        in_a_row = 0;
                        let lines: Vec<Value> =
                            rows.iter().map(|r| json!([r.akun, r.anggaran, r.realisasi, r.persentase])).collect();
                        combined.raw_captures.push(RawCapture {
                            source_code: "DJPK".into(),
                            dataset_name: DJPK_APBD_DATASET.0.into(),
                            endpoint: self.export_url.clone(),
                            params: params.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect(),
                            payload: json!({ "kolom": ["akun", "anggaran", "realisasi", "persentase"], "baris": lines }),
                            partition_year: Some(tahun),
                            capture_date: None,
                        });
                        combined.merge(outcome);
                    }
                    Err(e) => {
                        in_a_row += 1;
                        let refused =
                            matches!(e, CrawlerError::RobotsDisallowed(_) | CrawlerError::AntiBotChallenge(_) | CrawlerError::Cancelled);
                        if refused || in_a_row >= MAX_CONSECUTIVE_FAILURES {
                            return stopped(client, combined, provinsi, &what, e);
                        }
                        count_failure(client, &mut combined, provinsi, &what, &e);
                    }
                }
            }
        }
        Ok(combined)
    }
}

/// Status in an error text of the HTTP client ("... HTTP 500 dari https://...").
fn http_status(message: &str) -> Option<u16> {
    message.split("HTTP ").skip(1).find_map(|rest| rest.get(..3)?.parse().ok())
}

/// End a piece early. What was read is kept; a source that refuses the crawler before any data is skipped.
fn stopped(
    client: &dyn HttpTransport,
    mut got: FetchOutcome,
    provinsi: &str,
    what: &str,
    e: CrawlerError,
) -> Result<FetchOutcome, CrawlerError> {
    let reason = client.redact_secrets(&format!("{what}: {e}"));
    match e {
        CrawlerError::Cancelled => return Err(e),
        CrawlerError::AntiBotChallenge(_) if got.points.is_empty() => {
            return Ok(FetchOutcome::skipped(
                if reason.contains(BLOCKED_CAPTCHA) { reason } else { format!("{BLOCKED_CAPTCHA}: {reason}") },
                "minta akses data APBD resmi ke DJPK; crawler tidak menembus CAPTCHA",
            ));
        }
        CrawlerError::RobotsDisallowed(_) if got.points.is_empty() => {
            return Ok(FetchOutcome::skipped(reason, "minta izin akses ke DJPK"));
        }
        _ => {}
    }
    count_failure(client, &mut got, provinsi, what, &e);
    Ok(got)
}

/// Provinces besides Aceh are extra: the portal answers HTTP 500 for a few of them every time. That is reported, but
/// does not fail the run.
fn count_failure(client: &dyn HttpTransport, got: &mut FetchOutcome, provinsi: &str, what: &str, e: &CrawlerError) {
    let reason = client.redact_secrets(&format!("{what}: {e}"));
    got.failed_count += 1;
    let portal_down = matches!(e, CrawlerError::TransientFetch(_) | CrawlerError::HttpFetch(_) | CrawlerError::CircuitOpen(_));
    if provinsi == ACEH || !portal_down {
        got.warnings.push(reason);
        return;
    }
    tracing::warn!(provinsi, http_status = http_status(&reason), alasan = %reason, "data provinsi DJPK dilewati: portal gagal menjawab");
    got.tolerated_count += 1;
    got.warnings.push(format!("WARN dilewati, {reason}"));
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

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        self.export_url.clone()
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        self.aceh_regions()
            .iter()
            .map(|region| build_series(region, "apbd_belanja_daerah_realisasi", &self.export_url))
            .collect()
    }

    /// One piece per province and year. Aceh is complete before the first other province starts.
    fn backfill_chunks(&self, _dataset: &DatasetDefinition, start: NaiveDate, end: NaiveDate) -> Vec<CrawlChunk> {
        let start = NaiveDate::from_ymd_opt(DJPK_FIRST_YEAR, 1, 1).map_or(start, |first| start.max(first));
        let years = year_chunks(start, end);
        let last = if self.nationwide { LAST_PROVINCE } else { 1 };
        (1..=last)
            .flat_map(|p| years.iter().map(move |c| CrawlChunk { part: format!("{p:02}"), ..c.clone() }))
            .collect()
    }

    fn daily_chunks(&self, _dataset: &DatasetDefinition, today: NaiveDate) -> Vec<CrawlChunk> {
        let (start, end) = rolling_window(today);
        daily_provinces(today, self.nationwide).into_iter().map(|part| CrawlChunk { start, end, part }).collect()
    }

    async fn fetch_daily_chunk(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        today: NaiveDate,
        chunk: &CrawlChunk,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![self.fetch_province(client, &chunk.part, &daily_periods(today)).await?])
    }

    async fn fetch_backfill_chunk(
        &self,
        _dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        chunk: &CrawlChunk,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let year = chunk.start.year();
        let periods: Vec<(i32, u32)> = (chunk.start.month()..=chunk.end.month()).map(|m| (year, m)).collect();
        Ok(vec![self.fetch_province(client, &chunk.part, &periods).await?])
    }

    async fn fetch_daily(&self, _dataset: &DatasetDefinition, client: &dyn HttpTransport, today: NaiveDate) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![self.fetch_province(client, ACEH, &daily_periods(today)).await?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawler_core::config::reference_catalog::bps_to_djpk;

    fn region(provinsi: &str, pemda: &str) -> DjpkRegion {
        DjpkRegion { provinsi: provinsi.into(), pemda: pemda.into(), nama: "uji".into() }
    }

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
        let out = apbd_outcome(&rows, (2025, 12), &region("01", "12"), "https://djpk").unwrap_or_default();
        let got: Vec<(&str, f64)> = out.points.iter().map(|p| (p.series.series_key.as_str(), p.value.unwrap_or(f64::NAN))).collect();
        assert_eq!(
            got,
            [
                ("apbd_belanja_daerah_anggaran:1171:M", 1_476_360_993_273.0),
                ("apbd_belanja_daerah_realisasi:1171:M", 1_431_961_040_000.0),
                ("apbd_belanja_pegawai_anggaran:1171:M", 568_374_003_483.0),
                ("apbd_belanja_pegawai_realisasi:1171:M", 588_587_030_564.0),
                ("apbd_pembiayaan_daerah_anggaran:1171:M", -2_800_000_000.0),
                ("apbd_pembiayaan_daerah_realisasi:1171:M", 14_925_150_481.49),
                ("apbd_hibah_bantuan_realisasi:1171:M", 0.0),
            ]
        );
        let first = &out.points[0];
        assert_eq!(first.period, NaiveDate::from_ymd_opt(2025, 12, 1).unwrap_or_default());
        assert_eq!(first.series.regency_code.as_deref(), Some("1171"));
        for (name, value) in [
            ("provinsi_kode", json!("01")), ("pemda_kode", json!("12")), ("periode", json!(12)), ("tahun", json!(2025)),
            ("akun", json!("Belanja Daerah")), ("persentase_realisasi", json!(96.99)), ("jenis_nilai", json!("anggaran")),
        ] {
            assert_eq!(first.attributes.get(name), Some(&value), "{name}");
        }
    }

    #[test]
    fn changed_or_missing_export_is_an_error_not_empty_data() {
        assert!(parse_apbd_export("<!DOCTYPE html><title>Portal Data SIKD</title>").is_err());
        assert!(parse_apbd_export(&workbook(&[]).replace("Realisasi", "Pagu")).is_err());
        let none = apbd_outcome(&[], (2027, 1), &region("01", "00"), "https://djpk").unwrap_or_default();
        assert!(none.points.is_empty() && none.rejected_counts.contains_key("apbd_belum_tersedia"));
    }

    /// A portal that answers HTTP 500, as it does for province 39.
    struct Down;

    #[async_trait]
    impl HttpTransport for Down {
        async fn get_json(&self, url: &str, _: &[(&str, String)]) -> Result<Value, CrawlerError> {
            Err(CrawlerError::TransientFetch(format!("HTTP 500 dari {url}")))
        }
        async fn get_text(&self, url: &str, _: &[(&str, String)]) -> Result<String, CrawlerError> {
            Err(CrawlerError::TransientFetch(format!("HTTP 500 dari {url}")))
        }
        fn redact_secrets(&self, text: &str) -> String {
            text.to_string()
        }
    }

    #[tokio::test]
    async fn http_500_is_a_warning_for_province_39_and_an_error_for_aceh() {
        let adapter = DjpkKemenkeuAdapter::new("https://djpk.uji/csv_apbd", true, None);
        let other = adapter.fetch_province(&Down, "39", &[(2026, 12)]).await.unwrap_or_default();
        assert_eq!((other.failed_count, other.tolerated_count, other.skipped_reason), (1, 1, None));
        assert!(other.warnings[0].contains("provinsi 39") && other.warnings[0].contains("HTTP 500"), "{:?}", other.warnings);
        assert_eq!(http_status(&other.warnings[0]), Some(500));

        let aceh = adapter.fetch_province(&Down, ACEH, &[(2026, 12)]).await.unwrap_or_default();
        assert!(aceh.failed_count > 0 && aceh.tolerated_count == 0, "{aceh:?}");
    }

    /// Every year and month of the portal, in Aceh and in a region without a known BPS code.
    #[test]
    fn every_period_and_region_gets_its_own_row() {
        let rows = parse_apbd_export(&workbook(&[["Belanja Daerah", "100", "40.5", "40.5"]])).unwrap_or_default();
        let mut keys = BTreeSet::new();
        for tahun in DJPK_FIRST_YEAR..=2026 {
            for periode in 1..=12 {
                for (provinsi, pemda) in [("01", "00"), ("01", "12"), ("02", "05")] {
                    let out = apbd_outcome(&rows, (tahun, periode), &region(provinsi, pemda), "u").unwrap_or_default();
                    keys.extend(out.points.iter().map(|p| (p.series.series_key.clone(), p.period)));
                }
            }
        }
        assert_eq!(keys.len(), 16 * 12 * 3 * 2);
        let other = apbd_outcome(&rows, (2026, 1), &region("02", "05"), "u").unwrap_or_default();
        assert_eq!(other.points[0].series.regency_code, None, "kode BPS tidak ditebak");
        assert_eq!(other.points[0].series.series_key, "apbd_belanja_daerah_anggaran:D0205:M");
        assert!(apbd_outcome(&rows, (2026, 13), &region("01", "00"), "u").is_err());
        let zeros = parse_apbd_export(&workbook(&[["Belanja Daerah", "0", "0", "0"]])).unwrap_or_default();
        assert!(apbd_outcome(&zeros, (2026, 11), &region("01", "00"), "u").is_ok_and(|o| o.points.is_empty()));
    }

    #[test]
    fn region_catalogue_is_read_from_the_page() {
        let html = r#"<select class="x" name="provinsi"><option value="">Pilih</option><option value="01">Provinsi Aceh</option>
            <option value='02' selected>Provinsi Sumatera Utara</option></select>
            <select name="pemda" id="p"><option value="--">Semua</option><option value="00">Provinsi Sumatera Utara</option>
            <option value="01"> Kab. Asahan </option></select><select name="lain"><option value="09">x</option></select>"#;
        assert_eq!(parse_select_options(html, "provinsi").len(), 2);
        assert_eq!(
            parse_select_options(html, "pemda"),
            [("00".to_string(), "Provinsi Sumatera Utara".to_string()), ("01".to_string(), "Kab. Asahan".to_string())]
        );
    }

    /// Answers of the portal for Aceh, October 2026, read on 2026-12-22.
    #[test]
    fn real_portal_answers_are_understood() {
        let page = include_str!("../../tests/fixtures/djpk/katalog_aceh_okt2026.html");
        let provinces = parse_select_options(page, "provinsi");
        assert_eq!(provinces.first(), Some(&("01".to_string(), "Provinsi Aceh".to_string())));
        assert!(provinces.len() >= 38, "{provinces:?}");
        let regions = parse_select_options(page, "pemda");
        assert_eq!(regions.len(), DJPK_TO_BPS_REGIONS.len());
        assert!(regions.iter().all(|(code, _)| djpk_to_bps("01", code).is_some()));

        let export = include_str!("../../tests/fixtures/djpk/apbd_aceh_okt2026.xml");
        let rows = parse_apbd_export(export).unwrap_or_default();
        let income = rows.iter().find(|r| r.akun == "Pendapatan Daerah");
        let figures = income.map(|r| (r.anggaran, r.realisasi, r.persentase));
        assert_eq!(figures, Some((Some(12_507_172_911_048.0), Some(6_640_059_089_502.5), Some(53.09))));
        let outcome = apbd_outcome(&rows, (2026, 10), &region("01", "00"), "u").unwrap_or_default();
        assert!(outcome.points.iter().all(|p| p.series.regency_code.as_deref() == Some("11")));
        for needed in ["apbd_belanja_daerah_realisasi", "apbd_belanja_pegawai_anggaran", "apbd_pendapatan_daerah_anggaran"] {
            assert!(outcome.points.iter().any(|p| p.series.indicator == needed), "{needed}");
        }
    }

    #[test]
    fn daily_run_reads_recent_months_and_reaches_every_province_in_a_week() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap_or_default();
        assert_eq!(daily_periods(d(2026, 12, 22)), [(2026, 12), (2026, 11), (2026, 10)]);
        assert_eq!(daily_periods(d(2027, 1, 4)), [(2027, 1), (2026, 12)]);
        let mut seen = BTreeSet::new();
        for day in 21..=26 {
            let today = daily_provinces(d(2026, 12, day), true);
            assert_eq!(today[0], ACEH);
            seen.extend(today);
        }
        assert_eq!(seen.len(), LAST_PROVINCE as usize);
        assert_eq!(daily_provinces(d(2026, 12, 22), false), [ACEH]);
    }

    #[test]
    fn backfill_finishes_aceh_before_the_other_provinces() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap_or_default();
        let ds = to_dataset(DJPK_APBD_DATASET);
        let all = DjpkKemenkeuAdapter::new("https://x/portal/csv_apbd", true, None);
        assert_eq!(all.page_url, "https://x/portal/data/apbd");
        let chunks = all.backfill_chunks(&ds, d(2005, 1, 1), d(2026, 12, 22));
        assert_eq!(chunks.len(), 16 * LAST_PROVINCE as usize, "portal mulai 2011");
        assert!(chunks[..16].iter().all(|c| c.part == ACEH));
        assert_eq!(chunks[0].end, d(2026, 12, 22));
        let aceh = DjpkKemenkeuAdapter::new("https://x/portal/csv_apbd", false, None);
        assert_eq!(aceh.backfill_chunks(&ds, d(2011, 1, 1), d(2026, 12, 22)).len(), 16);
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

//! SP2KP Kemendag: provincial price map and national weighted price (HNT), staple prices of the 23 regencies of
//! Aceh, and ceiling/reference prices (HET/HA).
//!
//! Reads the read-only report API the public pages of sp2kp.kemendag.go.id call without a login or CAPTCHA token. When
//! an endpoint starts asking for a CAPTCHA the dataset stops with `BLOCKED_CAPTCHA`; the CAPTCHA is never solved.
//! `SP2KP_API_BASE_URL` with `SP2KP_API_KEY` switches to an official address given by the ministry.

pub mod statistik;
pub mod tabulasi;

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{Datelike, NaiveDate, Weekday};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, SP2KP_TO_BPS_REGIONS, sp2kp_commodity_code, sp2kp_to_bps,
};
use crawler_core::config::source_specs::{
    SP2KP_DATASET, SP2KP_HET_DATASET, SP2KP_MARKET_DATASET, SP2KP_PROVINCE_DATASET, SP2KP_TABULATION_DATASET,
    SP2KP_VARIANT_DATASET, is_archive_only, to_dataset,
};
use crawler_core::domain::{
    BLOCKED_CAPTCHA, CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpSession, HttpTransport, RawCapture,
    SourceAdapter, TimeSeriesSpec,
};
use crawler_core::incremental::{CrawlChunk, month_chunks, rolling_window, year_chunks};
use serde_json::{Value, json};

/// `kabupaten_kode` of the national average.
pub const NATIONAL_CODE: &str = "0000";
const PATH_LATEST: &str = "/report/api/latest-price-dates";
const PATH_STAPLES: &str = "/report/api/average-price/generate-perbandingan-harga";
const PATH_PROVINCES: &str = "/report/api/average-price/province-comparison";
const PATH_HNT: &str = "/report/api/hnt/history-series";
const PATH_HET: &str = "/report/api/het-ha/latest";
/// `tipe_komoditas_id` of "Barang Kebutuhan Pokok".
const STAPLES_TYPE: &str = "1";
/// Requests in a row that may fail before the rest of the dataset is left for the next run.
const MAX_CONSECUTIVE_FAILURES: usize = 5;

/// `(variant_id, name, unit)` of every product on the public staple-price pages.
pub const VARIANTS: &[(i64, &str, &str)] = &[
    (52, "Beras Medium", "Rp/kg"),
    (51, "Beras Premium", "Rp/kg"),
    (1, "Beras SPHP Bulog", "Rp/kg"),
    (14, "Gula Pasir Curah", "Rp/kg"),
    (17, "Minyak Goreng Sawit Kemasan Premium", "Rp/liter"),
    (16, "Minyak Goreng Sawit Curah", "Rp/liter"),
    (18, "Minyakita", "Rp/liter"),
    (19, "Daging Sapi Paha Belakang", "Rp/kg"),
    (27, "Daging Ayam Ras", "Rp/kg"),
    (25, "Telur Ayam Ras", "Rp/kg"),
    (26, "Tepung Terigu", "Rp/kg"),
    (48, "Kedelai Impor", "Rp/kg"),
    (2, "Cabai Merah Keriting", "Rp/kg"),
    (10, "Cabai Rawit Merah", "Rp/kg"),
    (9, "Cabai Merah Besar", "Rp/kg"),
    (13, "Bawang Merah", "Rp/kg"),
    (38, "Bawang Putih Honan", "Rp/kg"),
];

/// Average price of one product in one region on one day.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceObservation {
    pub variant_id: i64,
    pub variant_name: String,
    pub unit: String,
    /// Code of SP2KP: a province, the nation, or a regency by its own numbering (`SP2KP_TO_BPS_REGIONS`).
    pub region: String,
    pub region_name: Option<String>,
    pub date: NaiveDate,
    pub price: f64,
}

/// Ceiling (`HET`) or reference (`HA`) price of one product in Aceh.
#[derive(Debug, Clone, PartialEq)]
pub struct ReferencePrice {
    pub kind: String,
    /// Day the reference was issued; earlier prices were subject to another one, which SP2KP no longer publishes.
    pub since: NaiveDate,
    pub price: f64,
    pub zone: String,
}

fn schema(what: impl Into<String>) -> CrawlerError {
    CrawlerError::SchemaValidation(format!("SP2KP: {}", what.into()))
}

fn day(value: Option<&Value>) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value?.as_str()?.get(..10)?, "%Y-%m-%d").ok()
}

/// SP2KP writes 0 for a day or region without a report.
fn price(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|v| v.is_finite() && *v > 0.0)
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

fn unit_of(display: &str) -> String {
    match display.to_ascii_lowercase().as_str() {
        "lt" | "l" | "ltr" | "liter" => "Rp/liter".into(),
        "" => "Rp".into(),
        other => format!("Rp/{other}"),
    }
}

/// Parse `generate-perbandingan-harga`: every product of one region on the two requested days.
pub fn parse_staples(payload: &Value, region: &str) -> Result<Vec<PriceObservation>, CrawlerError> {
    let rows = match payload.get("data") {
        Some(Value::Array(rows)) => rows,
        Some(Value::Null) => return Ok(Vec::new()),
        _ => return Err(schema("tabel harga bapok tidak memuat daftar `data`")),
    };
    let mut out = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        let Some(variant_id) = row.get("variant_id").and_then(Value::as_i64) else {
            return Err(schema("baris harga bapok tanpa `variant_id`"));
        };
        for (date, value) in [("tanggal", "harga"), ("tanggal_pembanding", "harga_pembanding")] {
            let (Some(date), Some(price)) = (day(row.get(date)), price(row.get(value))) else {
                continue;
            };
            out.push(PriceObservation {
                variant_id,
                variant_name: text(row.get("variant_nama")),
                unit: unit_of(&text(row.get("satuan_display"))),
                region: region.to_string(),
                region_name: None,
                date,
                price,
            });
        }
    }
    Ok(out)
}

/// Parse `province-comparison`: one product in every province, on the requested day and a month before it.
pub fn parse_provinces(payload: &Value, unit: &str) -> Result<Vec<PriceObservation>, CrawlerError> {
    let data = payload.get("data").filter(|d| d.is_object()).ok_or_else(|| schema("peta provinsi tanpa `data`"))?;
    let items = match data.get("items") {
        Some(Value::Array(items)) => items,
        None | Some(Value::Null) => return Ok(Vec::new()),
        _ => return Err(schema("`items` peta provinsi bukan daftar")),
    };
    let variant_id =
        data.get("variant_id").and_then(Value::as_i64).ok_or_else(|| schema("peta provinsi tanpa `variant_id`"))?;
    let mut out = Vec::with_capacity(items.len() * 2);
    for item in items {
        let region = text(item.get("kode_provinsi"));
        if region.len() != 2 || !region.bytes().all(|b| b.is_ascii_digit()) {
            return Err(schema(format!("kode provinsi tidak dikenal: '{region}'")));
        }
        for (date, value) in [("tanggal", "harga"), ("tanggal_sebelumnya", "harga_sebelumnya")] {
            let (Some(date), Some(price)) = (day(data.get(date)), price(item.get(value))) else {
                continue;
            };
            out.push(PriceObservation {
                variant_id,
                variant_name: text(data.get("variant_nama")),
                unit: unit.to_string(),
                region: region.clone(),
                region_name: Some(text(item.get("nama_provinsi"))),
                date,
                price,
            });
        }
    }
    Ok(out)
}

/// Parse `hnt/history-series`: the national weighted price of one product per day.
pub fn parse_hnt(payload: &Value, variant: (i64, &str, &str)) -> Result<Vec<PriceObservation>, CrawlerError> {
    let rows = match payload.get("data") {
        Some(Value::Array(rows)) => rows,
        Some(Value::Null) => return Ok(Vec::new()),
        _ => return Err(schema("seri HNT tidak memuat daftar `data`")),
    };
    Ok(rows
        .iter()
        .filter_map(|r| {
            Some(PriceObservation {
                variant_id: variant.0,
                variant_name: variant.1.to_string(),
                unit: variant.2.to_string(),
                region: NATIONAL_CODE.into(),
                region_name: Some("Nasional".into()),
                date: day(r.get("tanggal_data"))?,
                price: price(r.get("harga"))?,
            })
        })
        .collect())
}

/// Parse `het-ha/latest` for Aceh; `None` for a product without a ceiling or reference price.
///
/// Some products list Aceh twice, with and without a price zone; the zoned row is the one in force there.
pub fn parse_reference(payload: &Value) -> Result<Option<ReferencePrice>, CrawlerError> {
    let Some(data) = payload.get("data").filter(|d| d.is_object()) else {
        return Ok(None);
    };
    let Some(Value::Array(items)) = data.get("items") else {
        return Ok(None);
    };
    let aceh = items
        .iter()
        .filter(|i| text(i.get("kode_provinsi")) == BPS_ACEH_PROVINCE_CODE && price(i.get("harga")).is_some())
        .max_by_key(|i| !text(i.get("group_wilayah")).is_empty());
    let Some(aceh) = aceh else {
        return Ok(None);
    };
    let kind = text(data.get("tipe"));
    if !matches!(kind.as_str(), "HET" | "HA") {
        return Err(schema(format!("jenis harga acuan tidak dikenal: '{kind}'")));
    }
    Ok(Some(ReferencePrice {
        kind,
        since: day(data.get("tanggal_het_ha")).ok_or_else(|| schema("harga acuan tanpa `tanggal_het_ha`"))?,
        price: price(aceh.get("harga")).ok_or_else(|| schema("harga acuan Aceh kosong"))?,
        zone: text(aceh.get("group_wilayah")),
    }))
}

/// Code the application knows a region by. An unknown regency gets none, rather than the name of another one.
fn bps_region(region: &str) -> Option<&str> {
    if region.len() == 2 || region == NATIONAL_CODE { Some(region) } else { sp2kp_to_bps(region) }
}

fn series(dataset: &DatasetDefinition, indicator: &str, key: String, unit: &str, variant_id: i64, region: Option<&str>, url: &str) -> TimeSeriesSpec {
    TimeSeriesSpec {
        source_code: "SP2KP".into(),
        dataset_name: dataset.name.clone(),
        collection: dataset.collection.clone(),
        series_key: key,
        indicator: indicator.into(),
        unit: unit.into(),
        frequency: Frequency::Daily,
        commodity_code: sp2kp_commodity_code(variant_id).map(str::to_string),
        regency_code: region.map(str::to_string),
        source_url: url.into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

/// Only a regency price is `harga`, the indicator models and price pages read. Averages of a province or the nation
/// carry their own names, so they can never pass for a price in a regency.
fn price_indicator(region: &str) -> &'static str {
    match region {
        NATIONAL_CODE => "harga_nasional_tertimbang",
        r if r.len() == 2 => "harga_rata_provinsi",
        _ => "harga",
    }
}

fn price_point(dataset: &DatasetDefinition, o: &PriceObservation, url: &str) -> DataPoint {
    // `sp2kp<id>:` keeps these series apart from the PIHPS series of the same commodity and regency.
    let spec = series(
        dataset,
        price_indicator(&o.region),
        format!("sp2kp{}:{}", o.variant_id, o.region),
        &o.unit,
        o.variant_id,
        bps_region(&o.region),
        url,
    );
    let mut attrs = BTreeMap::from([
        ("variant_id".to_string(), json!(o.variant_id)),
        ("variant_nama".to_string(), json!(o.variant_name)),
    ]);
    if let Some(name) = &o.region_name {
        attrs.insert("wilayah_nama".into(), json!(name));
    }
    DataPoint::fresh(spec, o.date, o.price, url, attrs)
}

/// Distance of every price to the reference, and the daily share of regencies that keep to it.
///
/// Prices from before the reference was issued get the indicator `selisih_acuan_terkini_pct`: comparing them is
/// informative, but nobody could have complied, so they never count towards compliance.
pub fn het_points(
    dataset: &DatasetDefinition,
    reference: &ReferencePrice,
    prices: &[PriceObservation],
    url: &str,
) -> Vec<DataPoint> {
    let mut out = Vec::new();
    let mut compliance: BTreeMap<(i64, NaiveDate), (usize, usize)> = BTreeMap::new();
    let above = format!("DI_ATAS_{}", reference.kind);
    for o in prices.iter().filter(|o| o.region != NATIONAL_CODE) {
        let gap = o.price - reference.price;
        let pct = (gap / reference.price * 10_000.0).round() / 100.0;
        let in_force = o.date >= reference.since;
        let (indicator, status) = match (in_force, gap > 0.0) {
            (false, _) => ("selisih_acuan_terkini_pct", "ACUAN_BELUM_BERLAKU"),
            (true, true) => ("selisih_het_pct", above.as_str()),
            (true, false) => ("selisih_het_pct", "SESUAI"),
        };
        if in_force && o.region.len() == 4 {
            let day = compliance.entry((o.variant_id, o.date)).or_default();
            day.0 += usize::from(gap <= 0.0);
            day.1 += 1;
        }
        let key = format!("{indicator}:sp2kp{}:{}", o.variant_id, o.region);
        let attrs = BTreeMap::from([
            ("variant_id".to_string(), json!(o.variant_id)),
            ("variant_nama".to_string(), json!(o.variant_name)),
            ("harga_pasar".to_string(), json!(o.price)),
            ("het_ha".to_string(), json!(reference.price)),
            ("jenis_acuan".to_string(), json!(reference.kind)),
            ("zona_acuan".to_string(), json!(reference.zone)),
            ("acuan_berlaku_sejak".to_string(), json!(reference.since.to_string())),
            ("selisih_het_rp".to_string(), json!((gap * 100.0).round() / 100.0)),
            ("selisih_het_pct".to_string(), json!(pct)),
            ("status_het".to_string(), json!(status)),
        ]);
        let spec = series(dataset, indicator, key, "persen", o.variant_id, bps_region(&o.region), url);
        out.push(DataPoint::fresh(spec, o.date, pct, url, attrs));
    }
    for ((variant_id, date), (ok, total)) in compliance {
        let attrs = BTreeMap::from([
            ("variant_id".to_string(), json!(variant_id)),
            ("jenis_acuan".to_string(), json!(reference.kind)),
            ("kabupaten_patuh".to_string(), json!(ok)),
            ("kabupaten_dinilai".to_string(), json!(total)),
        ]);
        let key = format!("kepatuhan_het_pct:sp2kp{variant_id}:{BPS_ACEH_PROVINCE_CODE}");
        let spec = series(dataset, "kepatuhan_het_pct", key, "persen", variant_id, Some(BPS_ACEH_PROVINCE_CODE), url);
        let share = (ok as f64 / total as f64 * 10_000.0).round() / 100.0;
        out.push(DataPoint::fresh(spec, date, share, url, attrs));
    }
    if let Some(o) = prices.first() {
        let attrs = BTreeMap::from([
            ("variant_id".to_string(), json!(o.variant_id)),
            ("variant_nama".to_string(), json!(o.variant_name)),
            ("jenis_acuan".to_string(), json!(reference.kind)),
            ("zona_acuan".to_string(), json!(reference.zone)),
        ]);
        let key = format!("het_ha:sp2kp{}:{BPS_ACEH_PROVINCE_CODE}", o.variant_id);
        let spec = series(dataset, "het_ha", key, &o.unit, o.variant_id, Some(BPS_ACEH_PROVINCE_CODE), url);
        out.push(DataPoint::fresh(spec, reference.since, reference.price, url, attrs));
    }
    out
}

/// Market days of `[start, end]` in pairs, because one request returns two days. Nobody reports on a Sunday.
fn day_pairs(start: NaiveDate, end: NaiveDate) -> Vec<(NaiveDate, NaiveDate)> {
    let days: Vec<NaiveDate> =
        start.iter_days().take_while(|d| *d <= end).filter(|d| d.weekday() != Weekday::Sun).collect();
    days.chunks(2).filter_map(|p| Some((*p.last()?, *p.first()?))).collect()
}

/// Days to try as the sample of a month, nearest to the 15th first.
fn month_samples(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let mut days: Vec<NaiveDate> =
        from.iter_days().take_while(|d| *d <= to).filter(|d| d.weekday() != Weekday::Sun).collect();
    days.sort_by_key(|d| (d.day().abs_diff(15), d.day()));
    days.truncate(6);
    days
}

/// Prices the staple dataset has read and the HET dataset has not used yet, per `(region, day, other day)`.
type StaplesCache = HashMap<(String, NaiveDate, NaiveDate), Vec<PriceObservation>>;

/// Answers kept for the run, so the HET dataset does not ask again for prices the staple dataset has read.
#[derive(Default)]
struct Cache {
    latest: Option<NaiveDate>,
    staples: StaplesCache,
    references: HashMap<i64, Option<ReferencePrice>>,
    master: Option<Arc<statistik::Master>>,
    /// Backfill months and whether the province has any price in them.
    months: HashMap<(NaiveDate, NaiveDate), bool>,
    session: Option<HttpSession>,
}

/// Settings of the three statistics datasets.
#[derive(Debug, Clone)]
pub struct StatisticsSettings {
    /// `tipe_komoditas_id` of the variants and markets that are read.
    pub commodity_type: u32,
    /// Earliest day a backfill asks for; SP2KP answers empty months before February 2024.
    pub since: NaiveDate,
    /// `<workbook>/<view>` of the tabulation.
    pub tableau_view: String,
}

impl Default for StatisticsSettings {
    fn default() -> Self {
        Self {
            commodity_type: 1,
            since: first_of(2020),
            tableau_view: crate::config::DEFAULT_SP2KP_TABLEAU_VIEW.into(),
        }
    }
}

fn first_of(year: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, 1, 1).unwrap_or_default()
}

/// First year of the tabulation; before it the view answers with its first day.
const TABULATION_FIRST_YEAR: i32 = 2026;

pub struct Sp2kpKemendagAdapter {
    base_url: String,
    /// Codes of SP2KP.
    regions: Vec<String>,
    /// BPS codes the operator limited the run to; `None` = every regency, also one the catalogue does not know.
    only: Option<Vec<String>>,
    statistics: StatisticsSettings,
    cache: Mutex<Cache>,
}

impl std::fmt::Debug for Sp2kpKemendagAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sp2kpKemendagAdapter").field("base_url", &self.base_url).finish_non_exhaustive()
    }
}

/// Collects the points of a dataset and decides when a failing source is left alone.
struct Collector<'a> {
    client: &'a dyn HttpTransport,
    outcome: FetchOutcome,
    in_a_row: usize,
}

impl<'a> Collector<'a> {
    fn new(client: &'a dyn HttpTransport) -> Self {
        Self { client, outcome: FetchOutcome::default(), in_a_row: 0 }
    }

    /// `Ok(Some)` with the value, `Ok(None)` after a failure that leaves the rest worth trying, `Err` to stop.
    fn take<T>(&mut self, what: &str, result: Result<T, CrawlerError>) -> Result<Option<T>, CrawlerError> {
        self.outcome.request_count += 1;
        let e = match result {
            Ok(v) => {
                self.in_a_row = 0;
                return Ok(Some(v));
            }
            Err(e @ CrawlerError::Cancelled) => return Err(e),
            Err(e) => e,
        };
        self.outcome.failed_count += 1;
        self.in_a_row += 1;
        let message = self.client.redact_secrets(&format!("{what}: {e}"));
        self.outcome.warnings.push(message);
        let refused = matches!(e, CrawlerError::AntiBotChallenge(_) | CrawlerError::RobotsDisallowed(_));
        if refused || self.in_a_row >= MAX_CONSECUTIVE_FAILURES {
            return Err(e);
        }
        Ok(None)
    }

    fn capture(&mut self, dataset: &DatasetDefinition, endpoint: &str, params: &[(&str, String)], prices: &[PriceObservation]) {
        let rows: Vec<Value> =
            prices.iter().map(|o| json!([o.variant_id, o.region, o.date.to_string(), o.price])).collect();
        self.outcome.raw_captures.push(RawCapture {
            source_code: "SP2KP".into(),
            dataset_name: dataset.name.clone(),
            endpoint: endpoint.into(),
            params: params.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect(),
            payload: json!({ "kolom": ["variant_id", "wilayah", "tanggal", "harga"], "baris": rows }),
            partition_year: None,
            capture_date: None,
        });
    }

    /// What was read before the stop is kept. A dataset refused on its first request is skipped with the reason.
    fn stop(mut self, e: CrawlerError) -> Result<FetchOutcome, CrawlerError> {
        if matches!(e, CrawlerError::Cancelled) {
            return Err(e);
        }
        if !self.outcome.points.is_empty() {
            return Ok(self.outcome);
        }
        let reason = self.client.redact_secrets(&e.to_string());
        match e {
            CrawlerError::AntiBotChallenge(_) => Ok(FetchOutcome::skipped(
                if reason.contains(BLOCKED_CAPTCHA) { reason } else { format!("{BLOCKED_CAPTCHA}: {reason}") },
                "minta akses API resmi ke Kemendag lalu isi SP2KP_API_BASE_URL dan SP2KP_API_KEY; \
                 crawler tidak menembus CAPTCHA",
            )),
            CrawlerError::RobotsDisallowed(_) => {
                Ok(FetchOutcome::skipped(reason, "minta akses API resmi ke Kemendag"))
            }
            _ => {
                self.outcome.request_count = self.outcome.request_count.max(1);
                Ok(self.outcome)
            }
        }
    }
}

impl Sp2kpKemendagAdapter {
    /// `regions` limits the regencies of Aceh that are read; the province and the nation always come along.
    pub fn new(base_url: &str, regions: Option<Vec<String>>) -> Self {
        let only = regions;
        let mut all: Vec<String> = SP2KP_TO_BPS_REGIONS
            .iter()
            .filter(|(_, bps)| only.as_ref().is_none_or(|o| o.iter().any(|c| c == bps)))
            .map(|(code, _)| (*code).to_string())
            .collect();
        all.push(BPS_ACEH_PROVINCE_CODE.into());
        all.push(NATIONAL_CODE.into());
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            regions: all,
            only,
            statistics: StatisticsSettings::default(),
            cache: Mutex::default(),
        }
    }

    #[must_use]
    pub fn with_statistics(mut self, statistics: StatisticsSettings) -> Self {
        self.statistics = statistics;
        self
    }

    fn wants(&self, bps_code: Option<&str>) -> bool {
        self.only.as_ref().is_none_or(|only| bps_code.is_some_and(|c| only.iter().any(|o| o == c)))
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base_url)
    }

    fn cached<T>(&self, read: impl FnOnce(&mut Cache) -> T) -> Result<T, CrawlerError> {
        self.cache.lock().map(|mut c| read(&mut c)).map_err(|_| schema("cache adapter rusak"))
    }

    /// Newest day with published prices: later days answer 0 for every product.
    async fn latest_day(&self, client: &dyn HttpTransport) -> Result<NaiveDate, CrawlerError> {
        if let Some(latest) = self.cached(|c| c.latest)? {
            return Ok(latest);
        }
        let payload =
            client.get_json(&self.url(PATH_LATEST), &[("tipe_komoditas_id", STAPLES_TYPE.to_string())]).await?;
        let latest = day(payload.pointer("/data/tanggal")).ok_or_else(|| schema("tanggal harga terbaru tidak ada"))?;
        self.cached(|c| c.latest = Some(latest))?;
        Ok(latest)
    }

    async fn staples(
        &self,
        client: &dyn HttpTransport,
        region: &str,
        days: (NaiveDate, NaiveDate),
        keep: bool,
    ) -> Result<Vec<PriceObservation>, CrawlerError> {
        let key = (region.to_string(), days.0, days.1);
        if let Some(known) = self.cached(|c| c.staples.remove(&key))? {
            return Ok(known);
        }
        let mut form = vec![("tanggal", days.0.to_string()), ("tanggal_pembanding", days.1.to_string())];
        if region != NATIONAL_CODE {
            form.push(("kode_provinsi", BPS_ACEH_PROVINCE_CODE.into()));
        }
        if region.len() == 4 && region != NATIONAL_CODE {
            form.push(("kode_kab_kota", region.into()));
        }
        let payload = client.post_form_json(&self.url(PATH_STAPLES), &form).await?;
        let mut prices = parse_staples(&payload, region)?;
        // A lone last day is asked for twice in one request.
        if days.0 == days.1 {
            prices.dedup_by(|a, b| a.variant_id == b.variant_id && a.date == b.date);
        }
        if keep {
            self.cached(|c| c.staples.insert(key, prices.clone()))?;
        }
        Ok(prices)
    }

    async fn reference(&self, client: &dyn HttpTransport, variant_id: i64, date: NaiveDate) -> Result<Option<ReferencePrice>, CrawlerError> {
        if let Some(known) = self.cached(|c| c.references.get(&variant_id).cloned())? {
            return Ok(known);
        }
        let params = [("variant_id", variant_id.to_string()), ("tanggal", date.to_string())];
        let found = parse_reference(&client.get_json(&self.url(PATH_HET), &params).await?)?;
        self.cached(|c| c.references.insert(variant_id, found.clone()))?;
        Ok(found)
    }

    /// Staple prices of every region in `[start, end]`.
    async fn fetch_staples(&self, ds: &DatasetDefinition, client: &dyn HttpTransport, start: NaiveDate, end: NaiveDate) -> Result<FetchOutcome, CrawlerError> {
        let mut got = Collector::new(client);
        let url = self.url(PATH_STAPLES);
        for region in &self.regions {
            for days in day_pairs(start, end) {
                let result = self.staples(client, region, days, region != NATIONAL_CODE).await;
                let prices = match got.take(&format!("{region} {}", days.0), result) {
                    Ok(prices) => prices.unwrap_or_default(),
                    Err(e) => return got.stop(e),
                };
                let params = [("wilayah", region.clone()), ("tanggal", days.0.to_string()), ("tanggal_pembanding", days.1.to_string())];
                got.capture(ds, &url, &params, &prices);
                got.outcome.points.extend(prices.iter().map(|o| price_point(ds, o, &url)));
            }
        }
        Ok(got.outcome)
    }

    /// National series over `[start, end]`, and the provincial map of the days that `samples` lists.
    ///
    /// Each inner list holds alternatives: the first day that has data is enough.
    async fn fetch_provinces(
        &self,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        (start, end): (NaiveDate, NaiveDate),
        samples: &[Vec<NaiveDate>],
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut got = Collector::new(client);
        let (hnt_url, map_url) = (self.url(PATH_HNT), self.url(PATH_PROVINCES));
        for &variant in VARIANTS {
            let params = [
                ("variant_id", variant.0.to_string()),
                ("tanggal_start", start.to_string()),
                ("tanggal_end", end.to_string()),
            ];
            let result = client.get_json(&hnt_url, &params).await.and_then(|p| parse_hnt(&p, variant));
            match got.take(&format!("HNT {}", variant.1), result) {
                Ok(prices) => {
                    let prices = prices.unwrap_or_default();
                    got.capture(ds, &hnt_url, &params, &prices);
                    got.outcome.points.extend(prices.iter().map(|o| price_point(ds, o, &hnt_url)));
                }
                Err(e) => return got.stop(e),
            }
        }
        for alternatives in samples {
            // The day that worked for one product works for the others: provinces report all products together.
            let mut days = alternatives.clone();
            for &(variant_id, name, unit) in VARIANTS {
                for (i, date) in days.clone().into_iter().enumerate() {
                    let params = [("variant_id", variant_id.to_string()), ("tanggal", date.to_string())];
                    let result = client.get_json(&map_url, &params).await.and_then(|p| parse_provinces(&p, unit));
                    let prices = match got.take(&format!("peta {name} {date}"), result) {
                        Ok(prices) => prices.unwrap_or_default(),
                        Err(e) => return got.stop(e),
                    };
                    if prices.is_empty() {
                        continue;
                    }
                    got.capture(ds, &map_url, &params, &prices);
                    got.outcome.points.extend(prices.iter().map(|o| price_point(ds, o, &map_url)));
                    days.swap(0, i);
                    break;
                }
            }
        }
        Ok(got.outcome)
    }

    /// Distance of the Aceh prices in `[start, end]` to the ceiling or reference price of each product.
    async fn fetch_references(&self, ds: &DatasetDefinition, client: &dyn HttpTransport, start: NaiveDate, end: NaiveDate) -> Result<FetchOutcome, CrawlerError> {
        let mut got = Collector::new(client);
        let mut prices: BTreeMap<i64, Vec<PriceObservation>> = BTreeMap::new();
        for region in self.regions.iter().filter(|r| *r != NATIONAL_CODE) {
            for days in day_pairs(start, end) {
                let result = self.staples(client, region, days, false).await;
                match got.take(&format!("{region} {}", days.0), result) {
                    Ok(found) => {
                        for o in found.unwrap_or_default() {
                            prices.entry(o.variant_id).or_default().push(o);
                        }
                    }
                    Err(e) => return got.stop(e),
                }
            }
        }
        let url = self.url(PATH_HET);
        let latest = self.latest_day(client).await?;
        for &(variant_id, name, _) in VARIANTS {
            let result = self.reference(client, variant_id, latest).await;
            let reference = match got.take(&format!("HET/HA {name}"), result) {
                Ok(reference) => reference.flatten(),
                Err(e) => return got.stop(e),
            };
            let (Some(reference), Some(prices)) = (reference, prices.get(&variant_id)) else {
                continue;
            };
            let params = [("variant_id", variant_id.to_string()), ("harga_acuan", reference.price.to_string())];
            got.capture(ds, &url, &params, prices);
            got.outcome.points.extend(het_points(ds, &reference, prices, &url));
        }
        Ok(got.outcome)
    }

    /// Read `[start, end]` of one dataset, never past the newest published day.
    async fn fetch_range(&self, ds: &DatasetDefinition, client: &dyn HttpTransport, start: NaiveDate, end: NaiveDate, daily: bool) -> Result<FetchOutcome, CrawlerError> {
        let latest = match self.latest_day(client).await {
            Ok(day) => day,
            Err(e) => {
                let mut got = Collector::new(client);
                return match got.take("tanggal terbaru", Err::<(), _>(e)) {
                    Ok(_) => Ok(got.outcome),
                    Err(e) => got.stop(e),
                };
            }
        };
        let end = end.min(latest);
        if start > end {
            return Ok(FetchOutcome::default());
        }
        match ds.name.as_str() {
            n if n == SP2KP_DATASET.0 => self.fetch_staples(ds, client, start, end).await,
            n if n == SP2KP_HET_DATASET.0 => self.fetch_references(ds, client, start, end).await,
            n if n == SP2KP_PROVINCE_DATASET.0 => {
                let samples: Vec<Vec<NaiveDate>> = if daily {
                    start.iter_days().take_while(|d| *d <= end).filter(|d| d.weekday() != Weekday::Sun).map(|d| vec![d]).collect()
                } else {
                    month_chunks(start, end).iter().map(|m| month_samples(m.start, m.end)).collect()
                };
                self.fetch_provinces(ds, client, (start, end), &samples).await
            }
            n if n == SP2KP_MARKET_DATASET.0 => self.fetch_statistics(ds, client, (start, end), daily, true).await,
            n if n == SP2KP_VARIANT_DATASET.0 => self.fetch_statistics(ds, client, (start, end), daily, false).await,
            n if n == SP2KP_TABULATION_DATASET.0 => self.fetch_tabulation(ds, client, start, end).await,
            other => Err(CrawlerError::Config(format!("dataset SP2KP tidak dikenal: {other}"))),
        }
    }
}

#[async_trait]
impl SourceAdapter for Sp2kpKemendagAdapter {
    fn source_code(&self) -> &'static str {
        "SP2KP"
    }

    fn supports_backfill(&self) -> bool {
        true
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        // The staple prices come before the HET dataset, which reuses them.
        [
            SP2KP_DATASET,
            SP2KP_HET_DATASET,
            SP2KP_PROVINCE_DATASET,
            SP2KP_MARKET_DATASET,
            SP2KP_VARIANT_DATASET,
            SP2KP_TABULATION_DATASET,
        ]
        .map(to_dataset)
        .to_vec()
    }

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        self.base_url.clone()
    }

    /// Only the tabulation reads the Tableau server, so the lock on the SP2KP host covers both.
    fn companion_hosts(&self, ds: &DatasetDefinition) -> Vec<String> {
        if ds.name == SP2KP_TABULATION_DATASET.0 { vec![tabulasi::TABLEAU_HOST.into()] } else { Vec::new() }
    }

    fn first_day(&self, ds: &DatasetDefinition) -> Option<NaiveDate> {
        if ds.name == SP2KP_TABULATION_DATASET.0 {
            return Some(self.statistics.since.max(first_of(TABULATION_FIRST_YEAR)));
        }
        is_archive_only(&ds.name).then_some(self.statistics.since)
    }

    fn expected_series(&self, _dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        Vec::new()
    }

    /// Staples take hundreds of requests a month, the provincial map about two hundred a year.
    fn backfill_chunks(&self, ds: &DatasetDefinition, start: NaiveDate, end: NaiveDate) -> Vec<CrawlChunk> {
        if ds.name == SP2KP_PROVINCE_DATASET.0 {
            return year_chunks(start, end);
        }
        // An earlier date from the operator does not reach back beyond what the statistics have.
        month_chunks(self.first_day(ds).map_or(start, |first| first.max(start)), end)
    }

    async fn fetch_daily(&self, ds: &DatasetDefinition, client: &dyn HttpTransport, today: NaiveDate) -> Result<Vec<FetchOutcome>, CrawlerError> {
        let (start, end) = rolling_window(today);
        Ok(vec![self.fetch_range(ds, client, start, end, true).await?])
    }

    async fn fetch_backfill(&self, ds: &DatasetDefinition, client: &dyn HttpTransport, start: NaiveDate, end: NaiveDate) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![self.fetch_range(ds, client, start, end, false).await?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/sp2kp/{name}.json", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default()).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap_or_default()
    }

    #[test]
    fn staples_give_two_days_per_request_and_drop_days_without_a_report() {
        let got = parse_staples(&fixture("bapok_1101"), "1101").unwrap_or_default();
        let medium: Vec<_> = got.iter().filter(|o| o.variant_id == 52).map(|o| (o.date, o.price)).collect();
        assert_eq!(medium, [(d(2026, 12, 18), 14_500.0), (d(2026, 12, 17), 14_500.0)]);
        assert!(got.iter().filter(|o| o.variant_id == 17).all(|o| o.unit == "Rp/liter"));
        assert!(parse_staples(&fixture("bapok_minggu"), "1171").unwrap_or_default().is_empty(), "0 bukan harga");
        assert!(parse_staples(&json!({"message": "x"}), "11").is_err());
    }

    #[test]
    fn only_regency_prices_are_named_harga() {
        let ds = to_dataset(SP2KP_DATASET);
        for (file, region, indicator) in
            [("bapok_1101", "1101", "harga"), ("bapok_1101", "11", "harga_rata_provinsi"), ("bapok_nasional", "0000", "harga_nasional_tertimbang")]
        {
            let got = parse_staples(&fixture(file), region).unwrap_or_default();
            assert!(!got.is_empty());
            for p in got.iter().map(|o| price_point(&ds, o, "u")) {
                assert_eq!(p.series.indicator, indicator);
                assert!(p.series.series_key.starts_with("sp2kp") && p.series.series_key.ends_with(region));
            }
        }
    }

    /// 1105 is Aceh Barat for SP2KP and Aceh Timur for BPS; the application must read the BPS code.
    /// Checked by name against the region list SP2KP itself publishes, so a wrong pair cannot confirm itself.
    #[test]
    fn all_23_regencies_of_aceh_map_one_to_one_to_bps() {
        use crawler_core::config::reference_catalog::{REGENCIES, regency_by_code};
        use std::collections::BTreeSet;
        let portal = fixture("statistik_kabkota");
        let rows = portal["data"].as_array().cloned().unwrap_or_default();
        let ds = to_dataset(SP2KP_DATASET);
        let (mut stored, mut moved) = (BTreeSet::new(), 0);
        for row in &rows {
            let (code, name) = (text(row.get("kode_kab_kota")), text(row.get("nama_kab_kota")));
            // The region written with every daily price, from which training takes its features.
            let spec = series(&ds, "harga", format!("BRS-MED:{code}"), "Rp/kg", 52, bps_region(&code), "u");
            let bps = spec.regency_code.unwrap_or_default();
            assert_eq!(regency_by_code(&bps).map(|r| r.name), Some(name.as_str()), "SP2KP {code}");
            moved += usize::from(bps != code);
            assert!(stored.insert(bps), "{name} memakai kode BPS yang sudah dipakai");
        }
        assert_eq!(stored, REGENCIES.iter().map(|r| r.code.to_string()).collect());
        assert_eq!((rows.len(), SP2KP_TO_BPS_REGIONS.len(), moved), (23, 23, 15));
        assert_eq!(bps_region("1199"), None, "kode asing tidak ditebak");
    }

    #[test]
    fn regencies_are_asked_for_by_sp2kp_code_and_stored_by_bps_code() {
        let adapter = Sp2kpKemendagAdapter::new("https://x", Some(vec!["1107".into()]));
        assert_eq!(adapter.regions, ["1105", "11", "0000"]);
        assert_eq!(Sp2kpKemendagAdapter::new("https://x", None).regions.len(), 25);
        let at = |region: &str| PriceObservation {
            variant_id: 52, variant_name: "Beras Medium".into(), unit: "Rp/kg".into(), region: region.into(),
            region_name: None, date: d(2026, 12, 18), price: 14_000.0,
        };
        let p = price_point(&to_dataset(SP2KP_DATASET), &at("1105"), "u");
        assert_eq!((p.series.series_key.as_str(), p.series.regency_code.as_deref()), ("sp2kp52:1105", Some("1107")));
        let code = |region: &str| price_point(&to_dataset(SP2KP_DATASET), &at(region), "u").series.regency_code;
        assert_eq!((code("11").as_deref(), code("0000").as_deref(), code("1199")), (Some("11"), Some("0000"), None));
        let reference = ReferencePrice { kind: "HET".into(), since: d(2025, 7, 1), price: 14_000.0, zone: String::new() };
        let het = het_points(&to_dataset(SP2KP_HET_DATASET), &reference, &[at("1105")], "u");
        assert_eq!(het[0].series.regency_code.as_deref(), Some("1107"));
    }

    #[test]
    fn province_map_carries_this_month_and_the_month_before() {
        let got = parse_provinces(&fixture("peta_provinsi"), "Rp/kg").unwrap_or_default();
        let aceh: Vec<_> = got.iter().filter(|o| o.region == "11").map(|o| o.date).collect();
        assert_eq!(aceh, [d(2026, 12, 18), d(2026, 11, 18)]);
        assert!(got.iter().any(|o| o.region == "91"));
        for empty in ["peta_minggu", "peta_awal_2024"] {
            assert!(parse_provinces(&fixture(empty), "Rp/kg").is_ok_and(|v| v.is_empty()), "{empty}");
        }
        let hnt = parse_hnt(&fixture("hnt_seri"), VARIANTS[0]).unwrap_or_default();
        assert_eq!((hnt.len(), hnt[0].date, hnt[0].price, hnt[0].region.as_str()), (5, d(2024, 2, 1), 13_809.0, "0000"));
    }

    #[test]
    fn reference_price_of_aceh_prefers_its_price_zone() {
        let rice = parse_reference(&fixture("het_beras")).ok().flatten();
        assert!(rice.is_some_and(|r| r.kind == "HET" && r.zone == "Region B" && r.since == d(2025, 7, 1)));
        let sugar = parse_reference(&fixture("het_gula")).ok().flatten();
        assert!(sugar.is_some_and(|r| r.kind == "HA" && r.zone == "Barat" && r.price == 17_500.0));
        assert_eq!(parse_reference(&fixture("het_tidak_ada")).ok(), Some(None));
    }

    #[test]
    fn compliance_counts_regencies_and_never_judges_prices_older_than_the_reference() {
        let reference = ReferencePrice { kind: "HET".into(), since: d(2025, 7, 1), price: 14_000.0, zone: "Region B".into() };
        let at = |region: &str, date: NaiveDate, price: f64| PriceObservation {
            variant_id: 52, variant_name: "Beras Medium".into(), unit: "Rp/kg".into(), region: region.into(),
            region_name: None, date, price,
        };
        let (now, before) = (d(2026, 12, 18), d(2024, 3, 5));
        let prices = [at("1101", now, 14_700.0), at("1171", now, 14_000.0), at("11", now, 14_300.0), at("1101", before, 13_000.0)];
        let points = het_points(&to_dataset(SP2KP_HET_DATASET), &reference, &prices, "u");
        let find = |key: &str| points.iter().find(|p| p.series.series_key == key);
        let above = find("selisih_het_pct:sp2kp52:1101");
        assert!(above.is_some_and(|p| p.value == Some(5.0)
            && p.attributes["status_het"] == json!("DI_ATAS_HET")
            && p.attributes["selisih_het_rp"] == json!(700.0)
            && p.attributes["harga_pasar"] == json!(14_700.0)
            && p.attributes["het_ha"] == json!(14_000.0)));
        assert!(find("selisih_het_pct:sp2kp52:1171").is_some_and(|p| p.attributes["status_het"] == json!("SESUAI")));
        assert!(find("selisih_acuan_terkini_pct:sp2kp52:1101")
            .is_some_and(|p| p.period == before && p.attributes["status_het"] == json!("ACUAN_BELUM_BERLAKU")));
        let share: Vec<_> = points.iter().filter(|p| p.series.indicator == "kepatuhan_het_pct").collect();
        assert_eq!(share.len(), 1, "hanya hari ketika acuan berlaku");
        assert_eq!(share[0].value, Some(50.0), "provinsi tidak ikut dihitung");
        assert!(find("het_ha:sp2kp52:11").is_some_and(|p| p.period == d(2025, 7, 1) && p.value == Some(14_000.0)));
    }

    #[test]
    fn days_are_paired_without_sundays_and_months_sampled_near_the_middle() {
        // 2026-12-20 is a Sunday.
        let pairs = day_pairs(d(2026, 12, 17), d(2026, 12, 22));
        assert_eq!(pairs, [(d(2026, 12, 18), d(2026, 12, 17)), (d(2026, 12, 21), d(2026, 12, 19)), (d(2026, 12, 22), d(2026, 12, 22))]);
        assert_eq!(month_samples(d(2026, 11, 1), d(2026, 11, 30))[0], d(2026, 11, 14), "15 November 2026 hari Minggu");
        assert_eq!(month_samples(d(2026, 12, 1), d(2026, 12, 3)).len(), 3);
    }
}

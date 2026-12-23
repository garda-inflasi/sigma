//! Statistics pages of SP2KP: daily prices of every market (Wilayah) and of every variant per regency (Komoditas).
//!
//! Which markets, variants and regencies exist is read from the master data in every run, so new ones come along by
//! themselves. SP2KP numbers the regencies its own way (1101 is Aceh Selatan there and Simeulue for BPS): its codes
//! stay in the series key and in `wilayah_kode`, while `kabupaten_kode` gets the BPS code, found by name.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{Datelike, NaiveDate, Weekday};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, REGENCIES, normalize_alias, sp2kp_to_bps,
};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, HttpTransport, RawCapture, TimeSeriesSpec,
};
use serde_json::{Value, json};

use super::{Collector, Sp2kpKemendagAdapter, day, schema, series, text, unit_of};

const PATH_VARIANTS: &str = "/master/api/variant";
const PATH_REGENCIES: &str = "/master/api/wilayah/kab-kota/11";
const PATH_MARKETS: &str = "/master/api/pasar";
const PATH_BY_AREA: &str = "/report/api/average-price/export-area-daily-json";
const PATH_BY_VARIANT: &str = "/report/api/average-price/export-variant-daily-json";
const PROVINCE: &str = "Aceh";
const REASON_OUT_OF_RANGE: &str = "tanggal_di_luar_rentang";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub id: i64,
    pub name: String,
    pub unit: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Regency {
    /// Code of SP2KP.
    pub code: String,
    pub name: String,
    /// Code of BPS, which the application uses; `None` for a name the catalogue does not know.
    pub bps_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Market {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub regency: Regency,
}

/// What SP2KP reports on, as published on the day of the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Master {
    pub variants: Vec<Variant>,
    pub regencies: Vec<Regency>,
    pub markets: Vec<Market>,
}

/// BPS code of a regency by its name ("Kab. Aceh Selatan").
pub(super) fn bps_code(name: &str) -> Option<String> {
    let name = normalize_alias(name);
    REGENCIES
        .iter()
        .find(|r| normalize_alias(r.name) == name)
        .map(|r| r.code.to_string())
}

fn list<'a>(payload: &'a Value, what: &str) -> Result<&'a Vec<Value>, CrawlerError> {
    match payload.get("data") {
        Some(Value::Array(rows)) if !rows.is_empty() => Ok(rows),
        _ => Err(schema(format!("master {what} kosong atau berubah bentuk"))),
    }
}

/// A code SP2KP sends as text here and as a number there.
fn code(value: Option<&Value>) -> String {
    match value {
        Some(Value::Number(n)) => n.to_string(),
        other => text(other),
    }
}

pub fn parse_master(variants: &Value, regencies: &Value, markets: &Value) -> Result<Master, CrawlerError> {
    let regencies: Vec<Regency> = list(regencies, "kab/kota")?
        .iter()
        .map(|r| {
            let (code, name) = (code(r.get("kode_kab_kota")), text(r.get("nama_kab_kota")));
            if code.is_empty() || name.is_empty() {
                return Err(schema("master kab/kota tanpa kode atau nama"));
            }
            Ok(Regency {
                bps_code: bps_code(&name),
                code,
                name,
            })
        })
        .collect::<Result<_, _>>()?;
    let variants = list(variants, "variant")?
        .iter()
        .map(|v| {
            Ok(Variant {
                id: v
                    .get("id")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| schema("master variant tanpa `id`"))?,
                name: text(v.get("nama")),
                unit: unit_of(&text(v.pointer("/satuan/display"))),
            })
        })
        .collect::<Result<_, CrawlerError>>()?;
    let markets = list(markets, "pasar")?
        .iter()
        .map(|m| {
            let regency = code(m.get("kode_kab_kota"));
            Ok(Market {
                id: m
                    .get("id")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| schema("master pasar tanpa `id`"))?,
                code: code(m.get("kode")),
                name: text(m.get("nama")),
                regency: regencies
                    .iter()
                    .find(|r| r.code == regency)
                    .cloned()
                    .ok_or_else(|| {
                        schema(format!("pasar di kab/kota yang tidak ada di master: '{regency}'"))
                    })?,
            })
        })
        .collect::<Result<_, CrawlerError>>()?;
    Ok(Master {
        variants,
        regencies,
        markets,
    })
}

type Days = Vec<(NaiveDate, Option<f64>)>;

/// One row of either report with its prices per day.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceRow {
    /// `variant_id` by area, region code by variant.
    pub key: String,
    pub name: String,
    pub unit: String,
    pub days: Days,
}

/// 0 is how SP2KP writes a day without a report.
fn reported(value: Option<&Value>) -> Result<Option<f64>, CrawlerError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(p) if p.is_finite() && p >= 0.0 => Ok((p > 0.0).then_some(p)),
            _ => Err(schema(format!("harga bukan angka: {v}"))),
        },
    }
}

/// Rows of a report; `data: null` is an answer without data, not a failure.
///
/// Markets do report on some weekends (April 2024), so weekends are asked for too, and only those on which no row has
/// a price are left out.
pub fn parse_report(payload: &Value, key: &str, name: &str) -> Result<Vec<PriceRow>, CrawlerError> {
    let rows = match payload.get("data") {
        Some(Value::Array(rows)) => rows,
        Some(Value::Null) => return Ok(Vec::new()),
        _ => return Err(schema("statistik harga tidak memuat `data`")),
    };
    let mut out = Vec::with_capacity(rows.len());
    let mut reported_days: BTreeMap<NaiveDate, bool> = BTreeMap::new();
    for row in rows {
        let id = code(row.get(key));
        let Some(Value::Array(prices)) = row.get("daftarHarga") else {
            return Err(schema("baris statistik tanpa `daftarHarga`"));
        };
        if id.is_empty() {
            return Err(schema(format!("baris statistik tanpa `{key}`")));
        }
        let mut days = Vec::with_capacity(prices.len());
        for p in prices {
            let date = day(p.get("date")).ok_or_else(|| schema("tanggal statistik tidak sah"))?;
            let price = reported(p.get("harga"))?;
            *reported_days.entry(date).or_default() |= price.is_some();
            days.push((date, price));
        }
        out.push(PriceRow {
            key: id,
            name: text(row.get(name)),
            unit: unit_of(&text(row.get("satuan"))),
            days,
        });
    }
    let silent = |d: &NaiveDate| {
        matches!(d.weekday(), Weekday::Sat | Weekday::Sun) && !reported_days.get(d).copied().unwrap_or(false)
    };
    out.iter_mut().for_each(|r| r.days.retain(|(d, _)| !silent(d)));
    Ok(out)
}

/// A point whose value may be missing: nobody reported, which a later report turns into a revision.
pub(super) fn nullable_point(
    spec: TimeSeriesSpec,
    date: NaiveDate,
    value: Option<f64>,
    attributes: BTreeMap<String, Value>,
) -> DataPoint {
    let source_url = spec.source_url.clone();
    DataPoint {
        series: spec,
        period: date,
        value,
        is_carried_forward: false,
        source_url,
        attributes,
    }
}

/// Price of one variant in one market. Not named `harga`: that is the price of a regency.
pub fn market_points(ds: &DatasetDefinition, market: &Market, row: &PriceRow, url: &str) -> Vec<DataPoint> {
    let variant_id: i64 = row.key.parse().unwrap_or_default();
    let key = format!("sp2kp{}:pasar{}", row.key, market.id);
    let region = market.regency.bps_code.as_deref();
    let spec = series(ds, "harga_pasar", key, &row.unit, variant_id, region, url);
    let attributes = BTreeMap::from([
        ("provinsi".to_string(), json!(PROVINCE)),
        ("kabupaten_kota".to_string(), json!(market.regency.name)),
        ("wilayah_kode".to_string(), json!(market.regency.code)),
        ("pasar".to_string(), json!(market.name)),
        ("pasar_id".to_string(), json!(market.id)),
        ("pasar_kode".to_string(), json!(market.code)),
        ("variant".to_string(), json!(row.name)),
        ("variant_id".to_string(), json!(variant_id)),
    ]);
    row.days
        .iter()
        .map(|&(d, p)| nullable_point(spec.clone(), d, p, attributes.clone()))
        .collect()
}

/// Price of one variant in one regency.
pub fn variant_points(
    ds: &DatasetDefinition,
    variant: &Variant,
    row: &PriceRow,
    url: &str,
) -> Vec<DataPoint> {
    let region = bps_code(&row.name);
    let key = format!("sp2kp{}:{}", variant.id, row.key);
    let spec = series(
        ds,
        "harga",
        key,
        &variant.unit,
        variant.id,
        region.as_deref(),
        url,
    );
    let attributes = BTreeMap::from([
        ("provinsi".to_string(), json!(PROVINCE)),
        ("kabupaten_kota".to_string(), json!(row.name)),
        ("wilayah_kode".to_string(), json!(row.key)),
        ("wilayah_pasar".to_string(), json!("")),
        ("variant".to_string(), json!(variant.name)),
        ("variant_id".to_string(), json!(variant.id)),
    ]);
    row.days
        .iter()
        .map(|&(d, p)| nullable_point(spec.clone(), d, p, attributes.clone()))
        .collect()
}

/// Leave out rows of days nobody asked for, and say how many.
pub(super) fn keep_range(
    outcome: &mut FetchOutcome,
    points: &mut Vec<DataPoint>,
    start: NaiveDate,
    end: NaiveDate,
) {
    let before = points.len();
    points.retain(|p| (start..=end).contains(&p.period));
    if points.len() < before {
        *outcome
            .rejected_counts
            .entry(REASON_OUT_OF_RANGE.into())
            .or_default() += before - points.len();
    }
}

/// What was read, compact: only its fingerprint matters, to recognise an unchanged answer.
pub(super) fn capture(
    ds: &DatasetDefinition,
    url: &str,
    params: &[(&str, String)],
    points: &[DataPoint],
) -> RawCapture {
    let mut rows: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for p in points {
        rows.entry(&p.series.series_key)
            .or_default()
            .extend([json!(p.period.num_days_from_ce()), json!(p.value)]);
    }
    RawCapture {
        source_code: "SP2KP".into(),
        dataset_name: ds.name.clone(),
        endpoint: url.into(),
        params: params.iter().map(|(k, v)| ((*k).to_string(), json!(v))).collect(),
        payload: json!({ "kolom": ["hari_ke", "harga"], "seri": rows }),
        partition_year: None,
        capture_date: None,
    }
}

impl Sp2kpKemendagAdapter {
    /// The master data of this run. Without it nobody knows what is missing, so an old list is never used instead.
    async fn master(&self, client: &dyn HttpTransport) -> Result<Arc<Master>, CrawlerError> {
        if let Some(known) = self.cached(|c| c.master.clone())? {
            return Ok(known);
        }
        let kind = self.statistics.commodity_type.to_string();
        let all = ("take", "9999".to_string());
        let read = async {
            let variants = client
                .get_json(
                    &self.url(PATH_VARIANTS),
                    &[
                        all.clone(),
                        ("tipe_komoditas_id", kind.clone()),
                        ("is_public", "true".into()),
                    ],
                )
                .await?;
            let regencies = client
                .get_json(&self.url(PATH_REGENCIES), std::slice::from_ref(&all))
                .await?;
            let markets = client
                .get_json(
                    &self.url(PATH_MARKETS),
                    &[
                        all.clone(),
                        ("kode_provinsi", BPS_ACEH_PROVINCE_CODE.into()),
                        ("kode_kab_kota", String::new()),
                        ("tipe_komoditas_id", kind.clone()),
                        ("is_nasional", "true".into()),
                    ],
                )
                .await?;
            parse_master(&variants, &regencies, &markets)
        };
        let master = Arc::new(read.await.map_err(|e| match e {
            CrawlerError::Cancelled
            | CrawlerError::AntiBotChallenge(_)
            | CrawlerError::RobotsDisallowed(_) => e,
            e => CrawlerError::HttpFetch(format!("master SP2KP tidak terbaca, dataset dihentikan: {e}")),
        })?);
        for r in master
            .regencies
            .iter()
            .filter(|r| r.bps_code.as_deref() != sp2kp_to_bps(&r.code))
        {
            tracing::error!(
                kode = r.code,
                nama = r.name,
                "kode kab/kota SP2KP berubah: periksa SP2KP_TO_BPS_REGIONS"
            );
        }
        self.cached(|c| c.master = Some(master.clone()))?;
        Ok(master)
    }

    fn report_form(&self, start: NaiveDate, end: NaiveDate, level: u8) -> Vec<(&'static str, String)> {
        vec![
            ("start_date", start.to_string()),
            ("end_date", end.to_string()),
            ("level", level.to_string()),
            ("kode_provinsi", BPS_ACEH_PROVINCE_CODE.into()),
            ("tipe_komoditas", self.statistics.commodity_type.to_string()),
            ("skip_sat_sun", "false".into()),
        ]
    }

    /// Whether the province has any price in `[start, end]`: one request instead of one per market or variant.
    async fn has_prices(
        &self,
        client: &dyn HttpTransport,
        start: NaiveDate,
        end: NaiveDate,
    ) -> Result<bool, CrawlerError> {
        if let Some(known) = self.cached(|c| c.months.get(&(start, end)).copied())? {
            return Ok(known);
        }
        let mut form = self.report_form(start, end, 1);
        form.extend([
            ("variant_ids", String::new()),
            ("kode_kab_kota", String::new()),
            ("pasar_id", String::new()),
        ]);
        let payload = client.post_form_json(&self.url(PATH_BY_AREA), &form).await?;
        let found = parse_report(&payload, "variant_id", "variant")?
            .iter()
            .any(|r| r.days.iter().any(|(_, p)| p.is_some()));
        self.cached(|c| c.months.insert((start, end), found))?;
        Ok(found)
    }

    /// Both datasets of this module in `[start, end]`.
    pub(super) async fn fetch_statistics(
        &self,
        ds: &DatasetDefinition,
        client: &dyn HttpTransport,
        (start, end): (NaiveDate, NaiveDate),
        daily: bool,
        by_market: bool,
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut got = Collector::new(client);
        if !daily {
            match got.take("cek isi bulan", self.has_prices(client, start, end).await) {
                Ok(Some(true)) => {}
                Ok(Some(false)) => {
                    got.outcome
                        .warnings
                        .push(format!("{start}..{end}: SP2KP tidak punya harga Aceh"));
                    return Ok(got.outcome);
                }
                Ok(None) => return Ok(got.outcome),
                Err(e) => return got.stop(e),
            }
        }
        let master = match self.master(client).await {
            Ok(master) => master,
            Err(e @ (CrawlerError::AntiBotChallenge(_) | CrawlerError::RobotsDisallowed(_))) => {
                return got.stop(e);
            }
            Err(e) => return Err(e),
        };
        if by_market {
            let url = self.url(PATH_BY_AREA);
            for market in master
                .markets
                .iter()
                .filter(|m| self.wants(m.regency.bps_code.as_deref()))
            {
                let mut form = self.report_form(start, end, 3);
                form.extend([
                    ("variant_ids", String::new()),
                    ("kode_kab_kota", market.regency.code.clone()),
                    ("pasar_id", market.id.to_string()),
                ]);
                let result = client
                    .post_form_json(&url, &form)
                    .await
                    .and_then(|p| parse_report(&p, "variant_id", "variant"))
                    .map(|rows| {
                        rows.iter()
                            .flat_map(|r| market_points(ds, market, r, &url))
                            .collect()
                    });
                match got.take(&market.name, result) {
                    Ok(points) => self.keep(ds, &mut got, &url, &form, points, (start, end)),
                    Err(e) => return got.stop(e),
                }
            }
            return Ok(got.outcome);
        }
        let url = self.url(PATH_BY_VARIANT);
        for variant in &master.variants {
            let mut form = self.report_form(start, end, 2);
            form.extend([
                ("variant_id", variant.id.to_string()),
                ("kode_kab_kota", String::new()),
            ]);
            let result = client
                .post_form_json(&url, &form)
                .await
                .and_then(|p| parse_report(&p, "kode", "wilayah"))
                .map(|rows| {
                    rows.iter()
                        .filter(|r| self.wants(bps_code(&r.name).as_deref()))
                        .flat_map(|r| variant_points(ds, variant, r, &url))
                        .collect()
                });
            match got.take(&variant.name, result) {
                Ok(points) => self.keep(ds, &mut got, &url, &form, points, (start, end)),
                Err(e) => return got.stop(e),
            }
        }
        Ok(got.outcome)
    }

    fn keep(
        &self,
        ds: &DatasetDefinition,
        got: &mut Collector<'_>,
        url: &str,
        form: &[(&str, String)],
        points: Option<Vec<DataPoint>>,
        (start, end): (NaiveDate, NaiveDate),
    ) {
        let mut points = points.unwrap_or_default();
        keep_range(&mut got.outcome, &mut points, start, end);
        got.outcome.raw_captures.push(capture(ds, url, form, &points));
        got.outcome.points.append(&mut points);
    }
}

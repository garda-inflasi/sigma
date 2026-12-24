//! BPS WebAPI v1 adapter plugin for macro, inflation, labor, and primary-sector datasets.

use std::collections::BTreeMap;

use async_trait::async_trait;
use base64::Engine;
use chrono::{Datelike, NaiveDate};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, REGENCIES, bps_region_code, normalize_alias, parse_indonesian_month,
};
use crawler_core::config::source_specs::{
    BPS_CITY_INFLATION_DATASET, BPS_CITY_INFLATION_FIRST_YEAR, BPS_INDEX_FIRST_YEAR, BPS_RELEASE_DATASETS,
    BpsIndicatorSpec, bps_datasets, bps_indicator_specs,
};
use crawler_core::domain::{
    CrawlerError, DataPoint, DatasetDefinition, FetchOutcome, Frequency, HttpTransport,
    RawCapture, SourceAdapter, TimeSeriesSpec,
};
use kernel::SecretString;
use serde_json::{Value, json};

use crate::config::{BPS_VARIABEL_DILEWATI, parse_bps_variable_ref};

pub const BPS_WEBAPI_BASE_URL: &str = "https://webapi.bps.go.id/v1/api";
pub const BPS_ACEH_DOMAIN: &str = "1100";
pub const BPS_BASE_YEAR: i32 = 1900;
/// Years read for an annual indicator: BPS publishes those one to two years after the fact.
pub const BPS_ANNUAL_LOOKBACK_YEARS: i32 = 2;

/// Decode a base64 BPS table path token like `MjI0NSMy` into `(var_id, table_type)`.
pub fn decode_bps_table_token(token: &str) -> Result<(String, String), CrawlerError> {
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(token.trim().trim_end_matches('='))
        .map_err(|e| CrawlerError::SchemaValidation(format!("token BPS tidak valid: {e}")))?;
    let decoded = String::from_utf8(bytes)
        .map_err(|e| CrawlerError::SchemaValidation(format!("token BPS bukan UTF-8: {e}")))?;
    let Some((var_id, table_type)) = decoded.split_once('#') else {
        return Err(CrawlerError::SchemaValidation(format!(
            "token tabel BPS tidak memuat '#': {token}"
        )));
    };
    Ok((var_id.to_string(), table_type.to_string()))
}

pub fn build_bps_data_url(domain: &str, var_id: &str, th_id: i32, api_key: &str) -> String {
    format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/{domain}/var/{var_id}/th/{th_id}/key/{api_key}")
}

/// Remove `/key/<secret>` segment from a BPS URL prior to metadata storage.
pub fn strip_bps_key(url: &str) -> String {
    if let Some(pos) = url.find("/key/") {
        let after = &url[pos + 5..];
        let rest = after.find('/').map(|i| &after[i..]).unwrap_or("");
        format!("{}{rest}", &url[..pos])
    } else {
        url.to_string()
    }
}

fn parse_frequency(raw: &str) -> Frequency {
    match raw {
        "BULANAN" => Frequency::Monthly,
        "TRIWULAN" | "TRIWULANAN" => Frequency::Quarterly,
        "TAHUNAN" => Frequency::Annual,
        _ => Frequency::Daily,
    }
}

fn build_series(dataset: &DatasetDefinition, spec: &BpsIndicatorSpec, region_code: &str) -> TimeSeriesSpec {
    TimeSeriesSpec {
        source_code: "BPS".into(),
        dataset_name: dataset.name.clone(),
        collection: dataset.collection.clone(),
        series_key: format!("{}:{region_code}", spec.key),
        indicator: spec.indicator.into(),
        unit: spec.unit.into(),
        frequency: parse_frequency(spec.frequency),
        commodity_code: None,
        regency_code: Some(region_code.into()),
        source_url: BPS_WEBAPI_BASE_URL.into(),
        validation_status: "BELUM_DIVERIFIKASI".into(),
    }
}

pub fn resolve_bps_period(year: i32, label: &str, raw_val: &Value, frequency: &str) -> Option<NaiveDate> {
    let text = normalize_alias(label);
    if frequency == "BULANAN" {
        if let Some(m) = parse_indonesian_month(&text) {
            return NaiveDate::from_ymd_opt(year, m, 1);
        }
        if text.contains("tahun") {
            return None;
        }
        let m = raw_val
            .as_u64()
            .or_else(|| raw_val.as_str().and_then(|s| s.parse().ok()))?;
        return (1..=12).contains(&m).then(|| NaiveDate::from_ymd_opt(year, m as u32, 1)).flatten();
    }
    if frequency == "TRIWULANAN" || frequency == "TRIWULAN" {
        let month = if text.contains("iv") || text.contains(" 4") {
            10
        } else if text.contains("iii") || text.contains(" 3") {
            7
        } else if text.contains("ii") || text.contains(" 2") {
            4
        } else if text.contains(" i") || text.contains(" 1") {
            1
        } else {
            return None;
        };
        return NaiveDate::from_ymd_opt(year, month, 1);
    }
    if parse_indonesian_month(&text).is_some() || text.contains("triwulan") || text.contains("semester") {
        return None;
    }
    NaiveDate::from_ymd_opt(year, 1, 1)
}

fn select_total_turvar(turvar: &[Value]) -> Option<(String, String)> {
    if turvar.is_empty() {
        return Some(("0".into(), "Tidak Ada".into()));
    }
    if turvar.len() == 1 {
        let v = &turvar[0];
        let val = val_to_key(v.get("val")?);
        let label = v.get("label").and_then(Value::as_str).unwrap_or("").to_string();
        return Some((val, label));
    }
    for item in turvar {
        let label = item.get("label").and_then(Value::as_str).unwrap_or("").to_lowercase();
        if label.contains("jumlah") || label.contains("total") || label.contains("tidak ada") {
            let val = val_to_key(item.get("val")?);
            return Some((val, label));
        }
    }
    None
}

fn val_to_key(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn within_indicator_bounds(spec: &BpsIndicatorSpec, value: f64) -> bool {
    if !value.is_finite() {
        return false;
    }
    if spec.unit == "persen" {
        value.abs() <= 100.0
    } else if spec.unit == "indeks" {
        value > 0.0 && value < 1000.0
    } else {
        value >= 0.0
    }
}

/// Pure parser translating one BPS WebAPI variable JSON payload into `DataPoint`s.
pub fn parse_bps_payload(
    payload: &Value,
    dataset: &DatasetDefinition,
    spec: &BpsIndicatorSpec,
    safe_url: &str,
) -> Result<FetchOutcome, CrawlerError> {
    parse_bps_payload_column(payload, dataset, spec, safe_url, None)
}

/// Like [`parse_bps_payload`], reading the given turvar column instead of the `Jumlah`/`Total` one.
pub fn parse_bps_payload_column(
    payload: &Value,
    dataset: &DatasetDefinition,
    spec: &BpsIndicatorSpec,
    safe_url: &str,
    turvar: Option<&str>,
) -> Result<FetchOutcome, CrawlerError> {
    let Some(obj) = payload.as_object() else {
        return Err(CrawlerError::SchemaValidation("respons BPS tidak terbaca".into()));
    };
    let status = obj.get("status").and_then(Value::as_str).unwrap_or("OK");
    if !status.eq_ignore_ascii_case("OK") {
        return Err(CrawlerError::HttpFetch(format!("BPS menjawab status '{status}'")));
    }

    let mut outcome = FetchOutcome::default();
    if obj
        .get("data-availability")
        .and_then(Value::as_str)
        .is_some_and(|s| s.contains("not-available"))
    {
        return Ok(outcome);
    }

    let vars = obj.get("var").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    if vars.len() != 1 {
        return Err(CrawlerError::SchemaValidation(format!(
            "respons BPS harus memuat tepat satu variabel, ada {}",
            vars.len()
        )));
    }
    let turvars = obj.get("turvar").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let chosen = match turvar {
        Some(wanted) => turvars
            .iter()
            .any(|t| t.get("val").map(val_to_key).as_deref() == Some(wanted))
            .then(|| wanted.to_string()),
        None => select_total_turvar(turvars).map(|(val, _)| val),
    };
    let Some(turvar_val) = chosen else {
        outcome.reject(if turvar.is_some() { "turvar_tidak_ada" } else { "turvar_ambigu" });
        return Ok(outcome);
    };
    let Some(datacontent) = obj.get("datacontent").and_then(Value::as_object) else {
        return Ok(outcome);
    };
    let var_val = val_to_key(vars[0].get("val").unwrap_or(&json!(0)));
    let var_label = vars[0].get("label").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let tahuns = obj.get("tahun").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let turtahuns = obj.get("turtahun").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let vervars = obj.get("vervar").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);

    for th in tahuns {
        let year_str = th.get("label").map(val_to_key).unwrap_or_default();
        let Ok(year) = year_str.trim().parse::<i32>() else {
            outcome.reject("tahun_rusak");
            continue;
        };
        let th_val = val_to_key(th.get("val").unwrap_or(&json!(0)));
        for tt in turtahuns {
            let tt_label = tt.get("label").and_then(Value::as_str).unwrap_or("");
            let default_zero = json!(0);
            let tt_raw = tt.get("val").unwrap_or(&default_zero);
            let Some(period) = resolve_bps_period(year, tt_label, tt_raw, spec.frequency) else {
                continue;
            };
            let tt_val = val_to_key(tt_raw);
            for vv in vervars {
                let vv_val = val_to_key(vv.get("val").unwrap_or(&json!(0)));
                let cell_key = format!("{vv_val}{var_val}{turvar_val}{th_val}{tt_val}");
                let Some(raw_cell) = datacontent.get(&cell_key) else {
                    continue;
                };
                let vv_label = vv.get("label").and_then(Value::as_str).unwrap_or("");
                let Some(region_code) = bps_region_code(vv_label) else {
                    outcome.reject("wilayah_tak_terpetakan");
                    continue;
                };
                let parsed_val = match raw_cell {
                    Value::Number(n) => n.as_f64(),
                    Value::String(s) => s.trim().parse::<f64>().ok(),
                    _ => None,
                };
                let Some(value) = parsed_val else {
                    outcome.reject("nilai_bukan_angka");
                    continue;
                };
                if !within_indicator_bounds(spec, value) {
                    outcome.reject("nilai_di_luar_batas");
                    continue;
                }
                let mut attrs = BTreeMap::new();
                attrs.insert("var_id".into(), json!(var_val));
                attrs.insert("turvar".into(), json!(turvar_val));
                if !var_label.is_empty() {
                    attrs.insert("judul_var".into(), json!(var_label));
                }
                attrs.insert("label_vervar".into(), json!(vv_label));
                attrs.insert("turtahun".into(), json!(tt_label));
                outcome.points.push(DataPoint::fresh(
                    build_series(dataset, spec, region_code),
                    period,
                    value,
                    safe_url,
                    attrs,
                ));
            }
        }
    }
    Ok(outcome)
}

#[derive(Clone)]
pub struct BpsWebApiAdapter {
    api_key: Option<SecretString>,
    variables: BTreeMap<String, String>,
    regions: Vec<String>,
}

impl std::fmt::Debug for BpsWebApiAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BpsWebApiAdapter")
            .field("has_api_key", &self.api_key.is_some())
            .field("variables_count", &self.variables.len())
            .field("regions_count", &self.regions.len())
            .finish()
    }
}

impl BpsWebApiAdapter {
    pub fn new(
        api_key: Option<SecretString>,
        variables: BTreeMap<String, String>,
        regions: Option<Vec<String>>,
    ) -> Self {
        let regions = regions.unwrap_or_else(|| {
            let mut v = Vec::with_capacity(2 + REGENCIES.len());
            v.push("0000".into());
            v.push(BPS_ACEH_PROVINCE_CODE.into());
            v.extend(REGENCIES.iter().map(|r| r.code.to_string()));
            v
        });
        Self { api_key, variables, regions }
    }

    async fn fetch_year_range(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        start_year: i32,
        end_year: i32,
        capture_date: Option<NaiveDate>,
    ) -> Result<FetchOutcome, CrawlerError> {
        let mut combined = FetchOutcome::default();
        let Some(api_key) = &self.api_key else {
            combined.skipped_reason = Some(
                "DILEWATI: BPS_API_KEY belum diisi, halaman tabel BPS tidak di-scrape sebagai gantinya; tindakan: isi BPS_API_KEY (daftar di webapi.bps.go.id)"
                    .into(),
            );
            combined.failed_series = self.expected_series(dataset);
            return Ok(combined);
        };

        let has_var_id = |key: &str| {
            self.variables.get(key).is_some_and(|v| !v.is_empty() && v != BPS_VARIABEL_DILEWATI)
        };
        let specs = bps_indicator_specs(&dataset.name);
        if specs.iter().all(|s| s.fallback_var_id.is_empty() && !has_var_id(s.key)) {
            let keys: Vec<&str> = specs.iter().map(|s| s.key).collect();
            return Ok(FetchOutcome::skipped(
                format!("id variabel BPS untuk {} belum diisi", keys.join(", ")),
                "isi BPS_VARIABEL_JSON (id variabel ada di webapi.bps.go.id)",
            ));
        }

        for spec in specs {
            let configured = self.variables.get(spec.key).map(String::as_str).filter(|s| !s.is_empty());
            if configured == Some(BPS_VARIABEL_DILEWATI) {
                combined.warnings.push(format!(
                    "{}: sengaja dilewati (BPS_VARIABEL_JSON bernilai \"-\")",
                    spec.key
                ));
                continue;
            }
            let Some(raw_ref) =
                configured.or_else(|| (!spec.fallback_var_id.is_empty()).then_some(spec.fallback_var_id))
            else {
                combined.failed_count += 1;
                combined.warnings.push(format!(
                    "{}: variabel belum dikonfigurasi pada BPS_VARIABEL_JSON",
                    spec.key
                ));
                continue;
            };
            let Some(var_ref) = parse_bps_variable_ref(raw_ref) else {
                combined.failed_count += 1;
                combined.warnings.push(format!("{}: format id variabel BPS tidak dikenali", spec.key));
                continue;
            };
            let domain = var_ref.domain.unwrap_or(if spec.domain_override.is_empty() {
                BPS_ACEH_DOMAIN
            } else {
                spec.domain_override
            });
            let (var_id, turvar) = (var_ref.var_id, var_ref.turvar);
            let first_year = if spec.frequency == "TAHUNAN" {
                start_year.min(end_year - BPS_ANNUAL_LOOKBACK_YEARS)
            } else {
                start_year
            };

            for year in first_year..=end_year {
                combined.request_count += 1;
                let th_id = year - BPS_BASE_YEAR;
                let url = build_bps_data_url(domain, var_id, th_id, api_key.expose());
                let safe_url = strip_bps_key(&url);
                match client.get_json(&url, &[]).await {
                    Ok(payload) => match parse_bps_payload_column(&payload, dataset, spec, &safe_url, turvar) {
                        Ok(parsed) => {
                            let mut cap_params = BTreeMap::new();
                            cap_params.insert("domain".into(), json!(domain));
                            cap_params.insert("var_id".into(), json!(var_id));
                            if let Some(turvar) = turvar {
                                cap_params.insert("turvar".into(), json!(turvar));
                            }
                            cap_params.insert("th".into(), json!(th_id));
                            cap_params.insert("tahun".into(), json!(year));
                            combined.raw_captures.push(RawCapture {
                                source_code: "BPS".into(),
                                dataset_name: dataset.name.clone(),
                                endpoint: safe_url,
                                params: cap_params,
                                payload,
                                partition_year: Some(year),
                                capture_date,
                            });
                            for mut pt in parsed.points {
                                if pt
                                    .series
                                    .regency_code
                                    .as_deref()
                                    .is_some_and(|c| self.regions.iter().any(|r| r == c))
                                {
                                    pt.attributes.insert("domain".into(), json!(domain));
                                    combined.points.push(pt);
                                }
                            }
                            for (k, v) in parsed.rejected_counts {
                                *combined.rejected_counts.entry(k).or_insert(0) += v;
                            }
                        }
                        Err(e) => {
                            combined.failed_count += 1;
                            combined.warnings.push(client.redact_secrets(&format!("{} {year}: {e}", spec.key)));
                        }
                    },
                    Err(CrawlerError::RobotsDisallowed(msg)) => {
                        combined.request_count = combined.request_count.saturating_sub(1);
                        combined.skipped_reason = Some(format!(
                            "DILEWATI: robots.txt melarang {}; tindakan: minta izin akses WebAPI ke BPS",
                            client.redact_secrets(&msg)
                        ));
                        return Ok(combined);
                    }
                    Err(e @ CrawlerError::Cancelled) => return Err(e),
                    Err(e) => {
                        combined.failed_count += 1;
                        combined.warnings.push(client.redact_secrets(&format!("{} {year}: {e}", spec.key)));
                    }
                }
            }
        }
        Ok(combined)
    }
}

#[async_trait]
impl SourceAdapter for BpsWebApiAdapter {
    fn source_code(&self) -> &'static str {
        "BPS"
    }

    fn supports_backfill(&self) -> bool {
        true
    }

    fn list_datasets(&self) -> Vec<DatasetDefinition> {
        bps_datasets()
    }

    fn first_day(&self, dataset: &DatasetDefinition) -> Option<NaiveDate> {
        let year = match dataset.name.as_str() {
            BPS_CITY_INFLATION_DATASET => BPS_CITY_INFLATION_FIRST_YEAR,
            name if BPS_RELEASE_DATASETS.contains(&name) => BPS_INDEX_FIRST_YEAR,
            _ => return None,
        };
        NaiveDate::from_ymd_opt(year, 1, 1)
    }

    fn target_url(&self, _dataset: &DatasetDefinition) -> String {
        BPS_WEBAPI_BASE_URL.into()
    }

    fn expected_series(&self, dataset: &DatasetDefinition) -> Vec<TimeSeriesSpec> {
        let mut out = Vec::new();
        for spec in bps_indicator_specs(&dataset.name) {
            for r in spec.regions() {
                if self.regions.iter().any(|sel| sel == r) {
                    out.push(build_series(dataset, spec, r));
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
        Ok(vec![
            self.fetch_year_range(dataset, client, target_date.year() - 1, target_date.year(), Some(target_date))
                .await?,
        ])
    }

    async fn fetch_backfill(
        &self,
        dataset: &DatasetDefinition,
        client: &dyn HttpTransport,
        start_date: NaiveDate,
        end_date: NaiveDate,
    ) -> Result<Vec<FetchOutcome>, CrawlerError> {
        Ok(vec![
            self.fetch_year_range(dataset, client, start_date.year(), end_date.year(), Some(end_date))
                .await?,
        ])
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Cut-down answer of `domain/0000/var/1/th/123`, with the labels and cell keys as BPS sends them.
    fn city_table() -> Value {
        json!({
            "status": "OK",
            "data-availability": "available",
            "var": [{ "val": 1, "label": "Inflasi Bulanan (M-to-M)", "unit": "Persen" }],
            "turvar": [{ "val": 0, "label": "Tidak ada" }],
            "vervar": [
                { "val": 1106, "label": "KAB ACEH TENGAH" },
                { "val": 1107, "label": "KOTA MEULABOH" },
                { "val": 1171, "label": "KOTA BANDA ACEH" },
                { "val": 1275, "label": "KOTA MEDAN" },
                { "val": 9999, "label": "INDONESIA" }
            ],
            "tahun": [{ "val": 123, "label": "2023" }],
            "turtahun": [{ "val": 1, "label": "Januari" }, { "val": 12, "label": "Desember" }, { "val": 13, "label": "Tahunan" }],
            "datacontent": {
                "1107101231": 0.76, "11071012312": -0.67, "11071012313": 1.42,
                "1171101231": 0.61, "11711012313": 1.53, "1275101231": 0.4,
                "9999101231": 0.34, "99991012313": 2.61
            }
        })
    }

    #[test]
    fn city_table_gives_monthly_rates_and_the_annual_column_separately() {
        let datasets = bps_datasets();
        let dataset = datasets.iter().find(|d| d.name == BPS_CITY_INFLATION_DATASET).unwrap();
        let read = |key: &str| {
            let spec = bps_indicator_specs(&dataset.name).iter().find(|s| s.key == key).unwrap();
            let out = parse_bps_payload(&city_table(), dataset, spec, "https://uji").unwrap();
            out.points
                .iter()
                .map(|p| (p.series.regency_code.clone().unwrap(), p.period.to_string(), p.value.unwrap()))
                .collect::<Vec<_>>()
        };
        let t = |w: &str, p: &str, v: f64| (w.to_string(), p.to_string(), v);
        // Aceh Tengah had no figure in 2023: no row, not zero.
        assert_eq!(
            read("inflasi_mtm_kota"),
            [t("1107", "2023-01-01", 0.76), t("1171", "2023-01-01", 0.61), t("0000", "2023-01-01", 0.34), t("1107", "2023-12-01", -0.67)]
        );
        assert_eq!(
            read("inflasi_tahunan_kota"),
            [t("1107", "2023-01-01", 1.42), t("1171", "2023-01-01", 1.53), t("0000", "2023-01-01", 2.61)]
        );
    }

    #[test]
    fn a_backfill_starts_where_each_inflation_table_starts() {
        let bps = BpsWebApiAdapter::new(None, BTreeMap::new(), None);
        let first = |name: &str| {
            bps.list_datasets().iter().find(|d| d.name == name).and_then(|d| bps.first_day(d)).map(|d| d.year())
        };
        assert_eq!(first(BPS_CITY_INFLATION_DATASET), Some(2019));
        assert_eq!(first("ihk_150_kabkota"), Some(2024));
        assert_eq!(first("bps_neraca"), None);
        assert!(BPS_RELEASE_DATASETS.iter().all(|d| first(d).is_some()));
    }
}

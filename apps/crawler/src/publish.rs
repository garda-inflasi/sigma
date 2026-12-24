//! Publishes official prices, weather, monthly headline inflation (BPS WebAPI) and every BPS indicator (WebAPI and
//! web tables) of a finished crawl to the tables the application reads.
//!
//! Parquet remains the archive for training. The pages (trend, heatmap, early warning, indicator catalogue,
//! executive summary) read PostgreSQL, so without this step they stay empty even though the crawl succeeded.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use crawler_core::config::bps_table_catalog::{BPS_70_TABLES, BpsTableSourceSpec};
use crawler_core::config::reference_catalog::{
    BPS_ACEH_PROVINCE_CODE, master_commodity_code, normalize_alias, parse_indonesian_month,
};
use crawler_core::config::source_specs::bps_indicator_specs;
use crawler_core::domain::{DataPoint, Frequency};
use kernel::KernelError;
use kernel::inflasi::laju_ihk;
use pg_shared::{CuacaHarianRow, HargaEksternalRow, HargaRataRow, IndikatorMakroRow, InflasiBulananRow, KatalogIndikatorRow, published_inflation, stored_headline_figures, upsert_cuaca_harian, upsert_harga_eksternal, upsert_harga_rata_wilayah, upsert_indikator_makro, upsert_inflasi_bulanan};
use serde_json::Value;
use sqlx::PgPool;

use crate::adapters::bps::{BPS_WEBAPI_BASE_URL, strip_bps_key};

/// Source code of the BPS WebAPI adapter, whose `bps_inflasi` dataset carries the monthly headline inflation.
const BPS_WEBAPI: &str = "BPS";
/// Source code of the BPS web tables adapter (70 tables of `bps_table_catalog.rs`).
const BPS_TABLES: &str = "BPS_TABLES";
/// Widest `indikator_makro.kunci` / `indikator` (`VARCHAR(160)`).
const MAKS_KUNCI: usize = 160;
/// `inflasi_bulanan.sumber` of what BPS published.
const SUMBER_BPS: &str = "BPS";

/// `sumber_data.kode` of the sources whose points are daily consumer prices.
fn price_source(source_code: &str) -> Option<&'static str> {
    match source_code {
        "PIHPS" => Some("SRC-BI"),
        "BAPANAS" => Some("SRC-BAPANAS"),
        "SP2KP" => Some("SRC-SP2KP"),
        _ => None,
    }
}

/// `cuaca_harian.sumber` of the weather sources.
fn weather_source(source_code: &str) -> Option<&'static str> {
    match source_code {
        "BMKG" => Some("BMKG"),
        "OPEN_METEO" => Some("OPEN_METEO"),
        _ => None,
    }
}

/// Fresh price points in master codes; products the master does not have are left out.
pub fn price_rows(points: &[DataPoint]) -> Vec<HargaEksternalRow> {
    points
        .iter()
        .filter(|p| !p.is_carried_forward && p.series.indicator == "harga")
        .filter_map(|p| {
            Some(HargaEksternalRow {
                komoditas_kode: master_commodity_code(p.series.commodity_code.as_deref()?)?.to_string(),
                kabupaten_kode: p.series.regency_code.clone()?,
                tanggal: p.period,
                harga: p.value?,
            })
        })
        .collect()
}

/// Weather days with all three measurements. A day without rainfall is left out: 0 mm would be a false reading.
pub fn weather_rows(points: &[DataPoint]) -> Vec<CuacaHarianRow> {
    let mut days: BTreeMap<(&str, NaiveDate), [Option<f64>; 3]> = BTreeMap::new();
    for p in points.iter().filter(|p| !p.is_carried_forward) {
        let slot = match p.series.indicator.as_str() {
            "curah_hujan_harian" => 0,
            "suhu_rata" => 1,
            "kelembapan_rata" => 2,
            _ => continue,
        };
        if let Some(regency) = p.series.regency_code.as_deref() {
            days.entry((regency, p.period)).or_default()[slot] = p.value;
        }
    }
    days.into_iter()
        .filter_map(|((regency, tanggal), [hujan, suhu, lembap])| {
            Some(CuacaHarianRow {
                kabupaten_kode: regency.to_string(),
                tanggal,
                curah_hujan_mm: hujan?,
                suhu_c: suhu?,
                kelembapan: lembap?.round() as i32,
            })
        })
        .collect()
}

/// `inflasi_bulanan.wilayah_kode` of a BPS region: the province (`11`, which the WebAPI also writes `1100`) or one of
/// its regencies (`11xx`); any other region (the nation, another province) is not ours.
fn aceh_region(code: &str) -> Option<String> {
    let code = code.trim();
    if code == BPS_ACEH_PROVINCE_CODE || code == "1100" {
        return Some(BPS_ACEH_PROVINCE_CODE.to_string());
    }
    (code.len() == 4 && code.starts_with(BPS_ACEH_PROVINCE_CODE) && code.bytes().all(|b| b.is_ascii_digit()))
        .then(|| code.to_string())
}

/// CPI, m-to-m, y-on-y, y-to-d and the CPI of the 150-city series of one region and month.
type HeadlineMonths = BTreeMap<(String, NaiveDate), [Option<f64>; 5]>;

/// Months with the index and the monthly rate, per region; a month missing either is left out.
///
/// BPS fills its year-on-year and year-to-date tables days after the index of the same month. Until then both rates are
/// computed from the index, which is how BPS computes them, and the row is marked `turunan`. The 150-city index
/// (`ihk_150_kabkota`) only fills the index when the headline one is absent, so on its own it never makes a row.
pub fn inflation_rows(points: &[DataPoint]) -> Vec<InflasiBulananRow> {
    rows_of(&headline_months(points))
}

fn headline_months(points: &[DataPoint]) -> HeadlineMonths {
    let mut months = HeadlineMonths::new();
    for p in points.iter().filter(|p| !p.is_carried_forward) {
        let slot = match p.series.indicator.as_str() {
            "indeks_harga_konsumen" => 0,
            "inflasi_month_to_month" => 1,
            "inflasi_year_on_year" => 2,
            "inflasi_year_to_date" => 3,
            "indeks_harga_konsumen_150_kabkota" => 4,
            _ => continue,
        };
        let (Some(region), Some(value)) = (p.series.regency_code.as_deref().and_then(aceh_region), p.value)
        else {
            continue;
        };
        let Some(month) = p.period.with_day(1) else {
            continue;
        };
        months.entry((region, month)).or_default()[slot] = Some(value);
    }
    months
}

fn rows_of(months: &HeadlineMonths) -> Vec<InflasiBulananRow> {
    months
        .iter()
        .filter_map(|((wilayah_kode, periode), &[ihk, mtm, yoy, ytd, ihk_150])| {
            let since = |base: Option<NaiveDate>| {
                let old = months.get(&(wilayah_kode.clone(), base?))?;
                // The headline and the 150-city index are never mixed in one rate.
                match (ihk, old[0], ihk_150, old[4]) {
                    (Some(now), Some(then), ..) | (None, _, Some(now), Some(then)) => laju_ihk(now, then),
                    _ => None,
                }
            };
            Some(InflasiBulananRow {
                wilayah_kode: wilayah_kode.clone(),
                periode: *periode,
                ihk: ihk.or(ihk_150)?,
                inflasi_mtm: mtm?,
                inflasi_yoy: yoy.or_else(|| since(periode.checked_sub_months(Months::new(12))))?,
                inflasi_ytd: ytd.or_else(|| since(NaiveDate::from_ymd_opt(periode.year() - 1, 12, 1)))?,
                turunan: yoy.is_none() || ytd.is_none(),
            })
        })
        .collect()
}

/// Provincial and national averages of a price source (SP2KP), for `harga_rata_wilayah`.
pub fn regional_price_rows(points: &[DataPoint]) -> Vec<HargaRataRow> {
    points
        .iter()
        .filter(|p| {
            !p.is_carried_forward
                && matches!(p.series.indicator.as_str(), "harga_rata_provinsi" | "harga_nasional_tertimbang")
        })
        .filter_map(|p| {
            Some(HargaRataRow {
                kode_produk: attribute_text(p, "variant_id")?,
                nama_produk: attribute_text(p, "variant_nama")?,
                komoditas_kode: p.series.commodity_code.as_deref().and_then(master_commodity_code).map(str::to_string),
                wilayah_kode: p.series.regency_code.clone()?,
                tanggal: p.period,
                harga: p.value?,
                satuan: p.series.unit.clone(),
            })
        })
        .collect()
}

/// Publish provincial and national averages; returns how many rows were new or changed.
pub async fn publish_regional_prices(
    pool: &PgPool,
    source_code: &str,
    points: &[DataPoint],
) -> Result<u64, KernelError> {
    let rows = regional_price_rows(points);
    if rows.is_empty() {
        return Ok(0);
    }
    upsert_harga_rata_wilayah(pool, source_code, &rows).await
}

/// `(kunci, name)` of the fiscal ratios derived from the budget accounts of a region, all in percent.
pub const FISCAL_INDICATORS: [(&str, &str); 3] = [
    ("apbd_serapan_belanja", "Serapan belanja daerah (realisasi kumulatif / anggaran)"),
    ("apbd_ruang_fiskal", "Ruang fiskal (pendapatan di luar belanja pegawai dan bunga / pendapatan, anggaran)"),
    ("apbd_porsi_subsidi_bansos", "Porsi belanja subsidi dan bantuan sosial (dari anggaran belanja daerah)"),
];

/// Fiscal ratios per region with a BPS code and month. A ratio whose accounts are missing is left out, not zero.
pub fn fiscal_rows(points: &[DataPoint]) -> (Vec<IndikatorMakroRow>, Vec<KatalogIndikatorRow>) {
    let mut accounts: BTreeMap<(&str, NaiveDate), BTreeMap<&str, f64>> = BTreeMap::new();
    for p in points.iter().filter(|p| !p.is_carried_forward) {
        if let (Some(region), Some(value)) = (p.series.regency_code.as_deref(), p.value) {
            accounts.entry((region, p.period)).or_default().insert(p.series.indicator.as_str(), value);
        }
    }
    let url = points.first().map(|p| p.source_url.clone()).unwrap_or_default();
    let dataset = points.first().map(|p| p.series.dataset_name.clone()).unwrap_or_default();
    let mut rows = Vec::new();
    for ((region, periode), values) in accounts {
        let get = |name: &str| values.get(name).copied();
        let ratio = |part: f64, whole: f64| (whole > 0.0).then(|| part / whole * 100.0);
        let spending = get("apbd_belanja_daerah_anggaran");
        let absorbed = spending.zip(get("apbd_belanja_daerah_realisasi")).and_then(|(b, r)| ratio(r, b));
        let room = get("apbd_pendapatan_daerah_anggaran").zip(get("apbd_belanja_pegawai_anggaran")).and_then(
            |(income, staff)| ratio(income - staff - get("apbd_belanja_bunga_anggaran").unwrap_or(0.0), income),
        );
        let (subsidy, aid) = (get("apbd_belanja_subsidi_anggaran"), get("apbd_belanja_bantuan_sosial_anggaran"));
        let support = spending
            .filter(|_| subsidy.is_some() || aid.is_some())
            .and_then(|b| ratio(subsidy.unwrap_or(0.0) + aid.unwrap_or(0.0), b));
        for ((kunci, _), nilai) in FISCAL_INDICATORS.iter().zip([absorbed, room, support]) {
            let Some(nilai) = nilai else { continue };
            rows.push(IndikatorMakroRow {
                dataset: dataset.clone(),
                kunci: (*kunci).to_string(),
                indikator: (*kunci).to_string(),
                wilayah_kode: region.to_string(),
                periode,
                frekuensi: "BULANAN".into(),
                nilai: (nilai * 10_000.0).round() / 10_000.0,
                satuan: "persen".into(),
                url_sumber: url.clone(),
            });
        }
    }
    let catalogue = FISCAL_INDICATORS
        .iter()
        .filter(|(kunci, _)| rows.iter().any(|r| r.kunci == *kunci))
        .map(|(kunci, nama)| KatalogIndikatorRow {
            kunci: (*kunci).to_string(),
            dataset: dataset.clone(),
            indikator: (*kunci).to_string(),
            nama: (*nama).to_string(),
            kategori: "EKONOMI_REGIONAL".into(),
            satuan: "persen".into(),
            frekuensi: "BULANAN".into(),
            domain_bps: None,
            var_id: None,
            turvar: None,
            judul_tabel: Some("APBD, Portal Data SIKD DJPK Kemenkeu".into()),
            url_tabel: Some(url.clone()),
        })
        .collect();
    (rows, catalogue)
}

/// Fresh price points whose product the master does not have, per product code.
pub fn unmapped_prices(points: &[DataPoint]) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for p in points.iter().filter(|p| !p.is_carried_forward && p.series.indicator == "harga") {
        let code = p.series.commodity_code.as_deref().unwrap_or("(tanpa kode)");
        if master_commodity_code(code).is_none() {
            *counts.entry(code.to_string()).or_default() += 1;
        }
    }
    counts
}

/// Products left out of the application tables, only for sources that publish prices.
pub fn unmapped_of(source_code: &str, points: &[DataPoint]) -> BTreeMap<String, u64> {
    price_source(source_code).map(|_| unmapped_prices(points)).unwrap_or_default()
}

/// Publish the points of one dataset; `None` when this source has nothing for the application tables.
pub async fn publish_points(
    pool: &PgPool,
    source_code: &str,
    points: &[DataPoint],
) -> Result<Option<u64>, KernelError> {
    if let Some(kode) = price_source(source_code) {
        return upsert_harga_eksternal(pool, kode, &price_rows(points)).await.map(Some);
    }
    if let Some(sumber) = weather_source(source_code) {
        return upsert_cuaca_harian(pool, sumber, &weather_rows(points)).await.map(Some);
    }
    if source_code == BPS_WEBAPI {
        let crawled = headline_months(points);
        // The other BPS datasets (consumption, accounts, labour, …) have no table of their own here.
        if crawled.is_empty() {
            return Ok(None);
        }
        // One run may hold a single year, while the annual rates compare with the year before.
        let mut months = HeadlineMonths::new();
        for (slot, region, month, value) in stored_headline_figures(pool).await? {
            if let Some(cell) = usize::try_from(slot).ok().and_then(|i| months.entry((region, month)).or_default().get_mut(i)) {
                *cell = Some(value);
            }
        }
        for (key, figures) in &crawled {
            let cells = months.entry(key.clone()).or_default();
            for (cell, new) in cells.iter_mut().zip(figures) {
                *cell = new.or(*cell);
            }
        }
        let published = published_inflation(pool).await?;
        let mut rows = rows_of(&months);
        // Other months are written only when they have no official row yet, or their computed rates moved.
        rows.retain(|r| {
            let key = (r.wilayah_kode.clone(), r.periode);
            crawled.contains_key(&key) || published.get(&key).is_none_or(|old| old.turunan && old != r)
        });
        if rows.is_empty() {
            return Ok(None);
        }
        return upsert_inflasi_bulanan(pool, SUMBER_BPS, &rows).await.map(Some);
    }
    Ok(None)
}

/// `indikator_makro.frekuensi` of a point.
fn frequency_code(frequency: Frequency) -> &'static str {
    match frequency {
        Frequency::Daily => "HARIAN",
        Frequency::Monthly => "BULANAN",
        Frequency::Quarterly => "TRIWULANAN",
        Frequency::Annual => "TAHUNAN",
    }
}

/// Region of a point as `indikator_makro.wilayah_kode`: digits only, the province as `11` (the WebAPI also writes
/// `1100`), the nation as `0000`.
fn indicator_region(code: &str) -> Option<String> {
    let code = code.trim();
    if code == "1100" {
        return Some(BPS_ACEH_PROVINCE_CODE.to_string());
    }
    (!code.is_empty() && code.len() <= 16 && code.bytes().all(|b| b.is_ascii_digit())).then(|| code.to_string())
}

/// Text of an attribute (`"1741"` or `1741`), without surrounding blanks; empty counts as absent.
fn attribute_text(point: &DataPoint, name: &str) -> Option<String> {
    let text = match point.attributes.get(name)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// At most `max` characters of `text`.
fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Lower-case ASCII words joined by `_`, at most `max` characters; `nilai` when nothing is left.
fn slug(text: &str, max: usize) -> String {
    let mut out = String::new();
    for ch in normalize_alias(text).chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
        if out.len() >= max {
            break;
        }
    }
    let out = out.trim_matches('_');
    if out.is_empty() { "nilai".into() } else { out.to_string() }
}

/// Catalogue group of a BPS web table (`BpsTableSourceSpec::category`).
fn table_category(category: &str) -> &'static str {
    match category {
        c if c.starts_with("ihk") || c.starts_with("inflasi") => "INFLASI_HARGA",
        c if c.starts_with("konsumsi") || c.starts_with("pengeluaran") => "KONSUMSI",
        "kerawanan_pangan" => "PERTANIAN",
        "tenaga_kerja" => "KETENAGAKERJAAN",
        _ => "LAINNYA",
    }
}

fn is_year(token: &str) -> bool {
    token.len() == 4 && token.bytes().all(|b| b.is_ascii_digit()) && (token.starts_with("19") || token.starts_with("20"))
}

/// Name of one series of a BPS web table: its commodity and column header, without the year and, for a monthly
/// figure, the month (both are the period), e.g. `Makanan, Minuman dan Tembakau`. Empty for a single-series table.
fn table_series_label(point: &DataPoint) -> String {
    let period_label = attribute_text(point, "periode_label").map(|p| normalize_alias(&p)).unwrap_or_default();
    let monthly = parse_indonesian_month(&period_label).is_some();
    let mut parts: Vec<String> = attribute_text(point, "komoditi").into_iter().collect();
    for segment in attribute_text(point, "kolom").unwrap_or_default().split('>') {
        let segment = segment.split_whitespace().filter(|t| !is_year(t)).collect::<Vec<_>>().join(" ");
        let norm = normalize_alias(&segment);
        if norm.is_empty() || norm == "tidak ada" || (monthly && norm == period_label) {
            continue;
        }
        if !parts.iter().any(|p| normalize_alias(p) == norm) {
            parts.push(segment);
        }
    }
    parts.join(" — ")
}

/// `(kunci, indikator, nama)` of a point of a BPS web table: `<table slug>:<series>`, stable across crawls.
fn table_series(spec: &BpsTableSourceSpec, point: &DataPoint) -> (String, String, String) {
    let label = table_series_label(point);
    let series = slug(&label, 100);
    let nama = if label.is_empty() { spec.title.to_string() } else { format!("{} — {label}", spec.title) };
    (
        clip(&format!("{}:{series}", spec.dataset_slug), MAKS_KUNCI),
        clip(&format!("{}_{series}", spec.dataset_slug), MAKS_KUNCI),
        nama,
    )
}

/// Catalogue row of a BPS WebAPI indicator, from its spec and the variable the crawl read.
fn webapi_catalogue(point: &DataPoint, key: &str) -> KatalogIndikatorRow {
    let spec = bps_indicator_specs(&point.series.dataset_name).iter().find(|s| s.key == key);
    let domain = attribute_text(point, "domain");
    let var_id = attribute_text(point, "var_id");
    let url_tabel = match (&domain, &var_id) {
        (Some(d), Some(v)) => Some(format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/{d}/var/{v}")),
        _ => None,
    };
    KatalogIndikatorRow {
        kunci: key.to_string(),
        dataset: point.series.dataset_name.clone(),
        indikator: clip(&point.series.indicator, MAKS_KUNCI),
        nama: spec.map_or_else(|| point.series.indicator.clone(), |s| s.label.to_string()),
        kategori: spec.map_or("LAINNYA", |s| s.kategori).to_string(),
        satuan: point.series.unit.clone(),
        frekuensi: frequency_code(point.series.frequency).to_string(),
        domain_bps: domain,
        var_id,
        turvar: attribute_text(point, "turvar"),
        judul_tabel: attribute_text(point, "judul_var"),
        url_tabel,
    }
}

/// Observations and catalogue rows of a BPS WebAPI (`BPS`) or BPS web table (`BPS_TABLES`) crawl.
///
/// Carried-forward points and values that are not finite numbers are left out. The catalogue row of a key is taken
/// from its point with the latest period, so a renamed unit or column follows the newest table.
pub fn indicator_rows(source_code: &str, points: &[DataPoint]) -> (Vec<IndikatorMakroRow>, Vec<KatalogIndikatorRow>) {
    let mut rows = Vec::new();
    let mut catalogue: BTreeMap<String, (NaiveDate, KatalogIndikatorRow)> = BTreeMap::new();
    for p in points.iter().filter(|p| !p.is_carried_forward) {
        let Some(nilai) = p.value.filter(|v| v.is_finite()) else {
            continue;
        };
        let Some(wilayah_kode) = p.series.regency_code.as_deref().and_then(indicator_region) else {
            continue;
        };
        let (kunci, indikator, entry) = match source_code {
            BPS_WEBAPI => {
                // `series_key` is `<key>:<region>`.
                let key = p.series.series_key.split(':').next().unwrap_or_default().trim();
                if key.is_empty() {
                    continue;
                }
                (key.to_string(), clip(&p.series.indicator, MAKS_KUNCI), webapi_catalogue(p, key))
            }
            BPS_TABLES => {
                let Some(spec) = BPS_70_TABLES.iter().find(|s| s.dataset_name() == p.series.dataset_name) else {
                    continue;
                };
                let (kunci, indikator, nama) = table_series(spec, p);
                let entry = KatalogIndikatorRow {
                    kunci: kunci.clone(),
                    dataset: p.series.dataset_name.clone(),
                    indikator: indikator.clone(),
                    nama,
                    kategori: table_category(spec.category).to_string(),
                    satuan: p.series.unit.clone(),
                    frekuensi: frequency_code(p.series.frequency).to_string(),
                    domain_bps: None,
                    var_id: None,
                    turvar: None,
                    judul_tabel: Some(spec.title.to_string()),
                    url_tabel: Some(strip_bps_key(spec.url)),
                };
                (kunci, indikator, entry)
            }
            _ => continue,
        };
        match catalogue.get(&kunci) {
            Some((latest, _)) if *latest > p.period => {}
            _ => {
                catalogue.insert(kunci.clone(), (p.period, entry));
            }
        }
        rows.push(IndikatorMakroRow {
            dataset: p.series.dataset_name.clone(),
            kunci,
            indikator,
            wilayah_kode,
            periode: p.period,
            frekuensi: frequency_code(p.series.frequency).to_string(),
            nilai,
            satuan: p.series.unit.clone(),
            url_sumber: strip_bps_key(&p.source_url),
        });
    }
    (rows, catalogue.into_values().map(|(_, k)| k).collect())
}

/// Publish the indicators of a BPS WebAPI or BPS web table crawl to `indikator_makro` and `katalog_indikator`;
/// `None` for any other source or a crawl without a usable point.
pub async fn publish_indicators(
    pool: &PgPool,
    source_code: &str,
    run_id: &str,
    points: &[DataPoint],
) -> Result<Option<u64>, KernelError> {
    let (rows, catalogue) = match source_code {
        BPS_WEBAPI | BPS_TABLES => indicator_rows(source_code, points),
        "DJPK" => fiscal_rows(points),
        _ => return Ok(None),
    };
    if rows.is_empty() {
        return Ok(None);
    }
    upsert_indikator_makro(pool, source_code, run_id, &rows, &catalogue).await.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fiscal_ratios_need_their_accounts_and_a_bps_region() {
        let at = |indicator: &str, region: Option<&str>, value: f64| {
            let mut p = point(indicator, None, "11", 1, value);
            p.series.regency_code = region.map(str::to_string);
            p
        };
        let points = [
            at("apbd_belanja_daerah_anggaran", Some("1171"), 1_000.0),
            at("apbd_belanja_daerah_realisasi", Some("1171"), 750.0),
            at("apbd_pendapatan_daerah_anggaran", Some("1171"), 900.0),
            at("apbd_belanja_pegawai_anggaran", Some("1171"), 360.0),
            at("apbd_belanja_bantuan_sosial_anggaran", Some("1171"), 25.0),
            at("apbd_belanja_daerah_anggaran", Some("1101"), 500.0),
            at("apbd_belanja_daerah_realisasi", None, 1.0),
        ];
        let (rows, catalogue) = fiscal_rows(&points);
        let got: Vec<_> = rows.iter().map(|r| (r.wilayah_kode.as_str(), r.kunci.as_str(), r.nilai)).collect();
        assert_eq!(
            got,
            [("1171", "apbd_serapan_belanja", 75.0), ("1171", "apbd_ruang_fiskal", 60.0), ("1171", "apbd_porsi_subsidi_bansos", 2.5)]
        );
        assert_eq!(catalogue.len(), 3);
    }
    use crawler_core::domain::TimeSeriesSpec;

    fn point(indicator: &str, commodity: Option<&str>, regency: &str, day: u32, value: f64) -> DataPoint {
        let series = TimeSeriesSpec {
            source_code: "UJI".into(),
            dataset_name: "ds".into(),
            collection: "c".into(),
            series_key: "k".into(),
            indicator: indicator.into(),
            unit: "Rp/kg".into(),
            frequency: Frequency::Daily,
            commodity_code: commodity.map(Into::into),
            regency_code: Some(regency.into()),
            source_url: String::new(),
            validation_status: String::new(),
        };
        let period = NaiveDate::from_ymd_opt(2026, 12, day).unwrap_or_default();
        DataPoint::fresh(series, period, value, "", BTreeMap::new())
    }

    #[test]
    fn prices_use_master_codes_and_skip_products_the_master_lacks() {
        let mut carried = point("harga", Some("BWM"), "1171", 19, 40_000.0);
        carried.is_carried_forward = true;
        let rows = price_rows(&[
            point("harga", Some("BRS-PRE"), "1171", 20, 16_000.0),
            point("harga", Some("MYK"), "1171", 20, 21_000.0),
            point("harga", Some("CBM-BSR"), "1171", 20, 50_000.0),
            carried,
        ]);
        let got: Vec<_> = rows.iter().map(|r| (r.komoditas_kode.as_str(), r.harga)).collect();
        assert_eq!(got, [("BRS-PRM", 16_000.0)]);
    }

    fn monthly(indicator: &str, region: &str, month: u32, day: u32, value: f64) -> DataPoint {
        let mut p = point(indicator, None, region, 1, value);
        p.period = NaiveDate::from_ymd_opt(2026, month, day).unwrap_or_default();
        p
    }

    #[test]
    fn inflation_is_published_per_region_and_month_only_when_complete() {
        let mut carried = monthly("inflasi_year_to_date", "1171", 10, 1, 1.2);
        carried.is_carried_forward = true;
        let rows = inflation_rows(&[
            // Province as the WebAPI writes it, with a period that is not the first of the month.
            monthly("indeks_harga_konsumen", "1100", 11, 15, 108.52),
            monthly("inflasi_month_to_month", "1100", 11, 1, 0.31),
            monthly("inflasi_year_on_year", "11", 11, 1, 2.14),
            monthly("inflasi_year_to_date", "11", 11, 30, 1.97),
            // Banda Aceh in October lacks the year-to-date rate: no row.
            monthly("indeks_harga_konsumen", "1171", 10, 1, 107.9),
            monthly("inflasi_month_to_month", "1171", 10, 1, 0.2),
            monthly("inflasi_year_on_year", "1171", 10, 1, 1.8),
            carried,
            // Regions outside Aceh are not ours.
            monthly("indeks_harga_konsumen", "0000", 11, 1, 106.0),
            monthly("inflasi_month_to_month", "1271", 11, 1, 0.5),
            // The 150-city index fills the index of Lhokseumawe.
            monthly("indeks_harga_konsumen_150_kabkota", "1173", 11, 1, 109.1),
            monthly("inflasi_month_to_month", "1173", 11, 1, 0.1),
            monthly("inflasi_year_on_year", "1173", 11, 1, 2.0),
            monthly("inflasi_year_to_date", "1173", 11, 1, 1.5),
            monthly("harga", "1173", 11, 1, 12_000.0),
        ]);
        let nov = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap_or_default();
        assert_eq!(
            rows,
            [
                InflasiBulananRow {
                    wilayah_kode: "11".into(),
                    periode: nov,
                    ihk: 108.52,
                    inflasi_mtm: 0.31,
                    inflasi_yoy: 2.14,
                    inflasi_ytd: 1.97,
                    turunan: false,
                },
                InflasiBulananRow {
                    wilayah_kode: "1173".into(),
                    periode: nov,
                    ihk: 109.1,
                    inflasi_mtm: 0.1,
                    inflasi_yoy: 2.0,
                    inflasi_ytd: 1.5,
                    turunan: false,
                },
            ]
        );
        assert_eq!(aceh_region("1100").as_deref(), Some("11"));
        for asing in ["0000", "12", "1271", "11a1", "111", ""] {
            assert_eq!(aceh_region(asing), None, "{asing}");
        }
    }

    #[test]
    fn missing_annual_rates_are_computed_from_the_index_until_bps_publishes_them() {
        let mut points = vec![
            monthly("indeks_harga_konsumen", "1171", 11, 1, 114.55),
            monthly("inflasi_month_to_month", "1171", 11, 1, -0.30),
        ];
        // Without the index of a year ago nothing can be said.
        assert!(inflation_rows(&points).is_empty());
        for (month, index) in [(11, 109.53), (12, 112.90)] {
            let mut p = monthly("indeks_harga_konsumen", "1171", month, 1, index);
            p.period = NaiveDate::from_ymd_opt(2025, month, 1).unwrap_or_default();
            points.push(p);
        }
        let rows = inflation_rows(&points);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].inflasi_yoy, rows[0].inflasi_ytd, rows[0].turunan), (4.58, 1.46, true));
        // The published figures win as soon as they exist.
        points.push(monthly("inflasi_year_on_year", "1171", 11, 1, 4.59));
        points.push(monthly("inflasi_year_to_date", "1171", 11, 1, 1.47));
        let rows = inflation_rows(&points);
        assert_eq!((rows[0].inflasi_yoy, rows[0].inflasi_ytd, rows[0].turunan), (4.59, 1.47, false));
    }

    fn bps_point(dataset: &str, key: &str, region: &str, period: NaiveDate, value: f64) -> DataPoint {
        let spec = bps_indicator_specs(dataset).iter().find(|s| s.key == key).copied();
        let series = TimeSeriesSpec {
            source_code: "BPS".into(),
            dataset_name: dataset.into(),
            collection: "raw_bps_makro".into(),
            series_key: format!("{key}:{region}"),
            indicator: spec.map_or("tak_dikenal", |s| s.indicator).into(),
            unit: spec.map_or("", |s| s.unit).into(),
            frequency: Frequency::Monthly,
            commodity_code: None,
            regency_code: Some(region.into()),
            source_url: format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/1100/var/1741/th/126/key/RAHASIA"),
            validation_status: String::new(),
        };
        let attrs = BTreeMap::from([
            ("var_id".to_string(), serde_json::json!("1741")),
            ("turvar".to_string(), serde_json::json!("6")),
            ("domain".to_string(), serde_json::json!("1100")),
            ("judul_var".to_string(), serde_json::json!("Nilai Tukar Petani Menurut Subsektor")),
        ]);
        DataPoint::fresh(series, period, value, format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/1100/var/1741/th/126"), attrs)
    }

    fn date(y: i32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, 1).unwrap_or_default()
    }

    #[test]
    fn webapi_points_become_indicator_rows_keyed_by_spec_key_without_the_api_key() {
        let mut carried = bps_point("bps_pertanian", "ntp", "11", date(2026, 9), 127.0);
        carried.is_carried_forward = true;
        let mut leaked = bps_point("bps_pertanian", "ntp", "11", date(2026, 10), 128.9);
        leaked.source_url = format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/1100/var/1741/th/126/key/RAHASIA");
        let (rows, catalogue) = indicator_rows(
            "BPS",
            &[
                carried,
                leaked,
                bps_point("bps_pertanian", "ntp", "1100", date(2026, 11), 128.92),
                bps_point("bps_pertanian", "ntp", "0000", date(2026, 11), 123.1),
                bps_point("bps_pertanian", "ntp", "11", date(2026, 8), f64::NAN),
                bps_point("bps_pertanian", "ntp", "", date(2026, 8), 1.0),
            ],
        );
        let got: Vec<_> = rows.iter().map(|r| (r.kunci.as_str(), r.wilayah_kode.as_str(), r.periode, r.nilai)).collect();
        assert_eq!(
            got,
            [
                ("ntp", "11", date(2026, 10), 128.9),
                ("ntp", "11", date(2026, 11), 128.92),
                ("ntp", "0000", date(2026, 11), 123.1),
            ]
        );
        assert!(rows.iter().all(|r| !r.url_sumber.contains("/key/") && !r.url_sumber.contains("RAHASIA")), "{rows:?}");
        assert!(rows.iter().all(|r| r.frekuensi == "BULANAN" && r.dataset == "bps_pertanian" && r.satuan == "indeks"));
        assert_eq!(
            catalogue,
            [KatalogIndikatorRow {
                kunci: "ntp".into(),
                dataset: "bps_pertanian".into(),
                indikator: "nilai_tukar_petani".into(),
                nama: "Nilai Tukar Petani (NTP, 2018=100)".into(),
                kategori: "PERTANIAN".into(),
                satuan: "indeks".into(),
                frekuensi: "BULANAN".into(),
                domain_bps: Some("1100".into()),
                var_id: Some("1741".into()),
                turvar: Some("6".into()),
                judul_tabel: Some("Nilai Tukar Petani Menurut Subsektor".into()),
                url_tabel: Some(format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/1100/var/1741")),
            }]
        );
    }

    #[test]
    fn every_webapi_key_has_a_known_category_and_a_name() {
        for (dataset, _, _, _, specs) in crawler_core::config::source_specs::BPS_DATASET_SPECS {
            for spec in *specs {
                assert!(pg_shared::KATEGORI_INDIKATOR.contains(&spec.kategori), "{dataset}/{}", spec.key);
                assert!(spec.kategori != "LAINNYA" && !spec.label.is_empty(), "{dataset}/{}", spec.key);
            }
        }
    }

    fn table_point(dataset: &str, kolom: &str, periode: &str, komoditi: &str, period: NaiveDate, freq: Frequency) -> DataPoint {
        let spec = BPS_70_TABLES.iter().find(|s| s.dataset_name() == dataset).copied();
        let series = TimeSeriesSpec {
            source_code: "BPS_TABLES".into(),
            dataset_name: dataset.into(),
            collection: "raw_bps_makro".into(),
            series_key: "berubah:per:bulan".into(),
            indicator: "berubah_per_bulan".into(),
            unit: "indeks/satuan".into(),
            frequency: freq,
            commodity_code: None,
            regency_code: Some("1171".into()),
            source_url: spec.map_or("", |s| s.url).into(),
            validation_status: String::new(),
        };
        let mut attrs = BTreeMap::from([
            ("kolom".to_string(), serde_json::json!(kolom)),
            ("periode_label".to_string(), serde_json::json!(periode)),
        ]);
        if !komoditi.is_empty() {
            attrs.insert("komoditi".into(), serde_json::json!(komoditi));
        }
        DataPoint::fresh(series, period, 110.5, spec.map_or("", |s| s.url), attrs)
    }

    #[test]
    fn a_monthly_table_series_keeps_one_key_across_months_and_years() {
        let ds = "bps_tbl_01_ihk_01_makanan";
        let (rows, catalogue) = indicator_rows(
            "BPS_TABLES",
            &[
                table_point(ds, "Makanan, Minuman dan Tembakau > 2026 > Oktober", "Oktober", "", date(2026, 10), Frequency::Monthly),
                table_point(ds, "Makanan, Minuman dan Tembakau > 2026 > November", "November", "", date(2026, 11), Frequency::Monthly),
                table_point(ds, "Makanan, Minuman dan Tembakau > 2025 > Tahunan", "Tahunan", "", date(2025, 1), Frequency::Annual),
                table_point(ds, "Sayur-sayuran > 2026 > November", "November", "", date(2026, 11), Frequency::Monthly),
            ],
        );
        let keys: Vec<&str> = rows.iter().map(|r| r.kunci.as_str()).collect();
        assert_eq!(
            keys,
            [
                "ihk_01_makanan:makanan_minuman_dan_tembakau",
                "ihk_01_makanan:makanan_minuman_dan_tembakau",
                "ihk_01_makanan:makanan_minuman_dan_tembakau_tahunan",
                "ihk_01_makanan:sayur_sayuran",
            ]
        );
        let first = &catalogue[0];
        assert_eq!(first.kunci, "ihk_01_makanan:makanan_minuman_dan_tembakau");
        assert!(first.nama.starts_with("Indeks Harga Konsumen (2022=100)") && first.nama.ends_with(" — Makanan, Minuman dan Tembakau"), "{}", first.nama);
        assert_eq!((first.kategori.as_str(), first.frekuensi.as_str()), ("INFLASI_HARGA", "BULANAN"));
        assert_eq!((first.domain_bps.as_deref(), first.var_id.as_deref()), (None, None));
        assert!(first.url_tabel.as_deref().is_some_and(|u| u.starts_with("https://www.bps.go.id/")));
        assert_eq!(catalogue.len(), 3);
        assert_eq!(catalogue[1].frekuensi, "TAHUNAN");

        // A commodity table: the commodity names the series, the year in the header is the period.
        let (rows, catalogue) = indicator_rows(
            "BPS_TABLES",
            &[table_point("bps_tbl_47_konsumsi_ikan_komoditas_2025", "Konsumsi > 2025 > Aceh", "2025", "Tongkol", date(2025, 1), Frequency::Annual)],
        );
        assert_eq!(rows[0].kunci, "konsumsi_ikan_komoditas_2025:tongkol_konsumsi_aceh");
        assert_eq!(catalogue[0].kategori, "KONSUMSI");
        // Points of an unknown table or another source are never published as indicators.
        assert!(indicator_rows("BPS_TABLES", &[table_point("bps_tbl_99_x", "a", "2025", "", date(2025, 1), Frequency::Annual)]).0.is_empty());
        assert!(indicator_rows("PIHPS", &[point("harga", Some("BRS-PRE"), "1171", 20, 16_000.0)]).0.is_empty());
    }

    #[test]
    fn a_day_without_rainfall_is_not_published() {
        let rows = weather_rows(&[
            point("curah_hujan_harian", None, "1171", 20, 61.2),
            point("suhu_rata", None, "1171", 20, 26.4),
            point("kelembapan_rata", None, "1171", 20, 88.6),
            point("suhu_rata", None, "1171", 21, 27.0),
            point("kelembapan_rata", None, "1171", 21, 80.0),
        ]);
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].curah_hujan_mm, rows[0].kelembapan), (61.2, 89));
    }
}

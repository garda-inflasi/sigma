//! Publishes official prices and weather of a finished crawl to the tables the application reads.
//!
//! Parquet remains the archive for training. The pages (trend, heatmap, early warning) read PostgreSQL, so
//! without this step they stay empty even though the crawl succeeded.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use crawler_core::config::reference_catalog::master_commodity_code;
use crawler_core::domain::DataPoint;
use kernel::KernelError;
use pg_shared::{CuacaHarianRow, HargaEksternalRow, upsert_cuaca_harian, upsert_harga_eksternal};
use sqlx::PgPool;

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
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crawler_core::domain::{Frequency, TimeSeriesSpec};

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

//! Publishes official prices, weather and monthly headline inflation (BPS WebAPI) of a finished crawl to the
//! tables the application reads.
//!
//! Parquet remains the archive for training. The pages (trend, heatmap, early warning) read PostgreSQL, so
//! without this step they stay empty even though the crawl succeeded.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use crawler_core::config::reference_catalog::{BPS_ACEH_PROVINCE_CODE, master_commodity_code};
use crawler_core::domain::DataPoint;
use kernel::KernelError;
use pg_shared::{
    CuacaHarianRow, HargaEksternalRow, InflasiBulananRow, upsert_cuaca_harian, upsert_harga_eksternal,
    upsert_inflasi_bulanan,
};
use sqlx::PgPool;

/// Source code of the BPS WebAPI adapter, whose `bps_inflasi` dataset carries the monthly headline inflation.
const BPS_WEBAPI: &str = "BPS";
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

/// Months with the index and all three inflation rates, per region; a month missing any of them is left out,
/// because every column of `inflasi_bulanan` is required. The 150-city index (`ihk_150_kabkota`) only fills the
/// index when the headline one is absent, so on its own it never makes a row.
pub fn inflation_rows(points: &[DataPoint]) -> Vec<InflasiBulananRow> {
    // ihk, mtm, yoy, ytd, ihk of the 150-city series.
    let mut months: BTreeMap<(String, NaiveDate), [Option<f64>; 5]> = BTreeMap::new();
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
        .into_iter()
        .filter_map(|((wilayah_kode, periode), [ihk, mtm, yoy, ytd, ihk_150])| {
            Some(InflasiBulananRow {
                wilayah_kode,
                periode,
                ihk: ihk.or(ihk_150)?,
                inflasi_mtm: mtm?,
                inflasi_yoy: yoy?,
                inflasi_ytd: ytd?,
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
    if source_code == BPS_WEBAPI {
        let rows = inflation_rows(points);
        // The other BPS datasets (consumption, accounts, labour, …) have no table of their own here.
        if rows.is_empty() {
            return Ok(None);
        }
        return upsert_inflasi_bulanan(pool, SUMBER_BPS, &rows).await.map(Some);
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
                },
                InflasiBulananRow {
                    wilayah_kode: "1173".into(),
                    periode: nov,
                    ihk: 109.1,
                    inflasi_mtm: 0.1,
                    inflasi_yoy: 2.0,
                    inflasi_ytd: 1.5,
                },
            ]
        );
        assert_eq!(aceh_region("1100").as_deref(), Some("11"));
        for asing in ["0000", "12", "1271", "11a1", "111", ""] {
            assert_eq!(aceh_region(asing), None, "{asing}");
        }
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

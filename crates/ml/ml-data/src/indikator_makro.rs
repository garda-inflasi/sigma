//! Official BPS indicators of a cycle: read from `public.indikator_makro` (source `BPS`, published by the crawler,
//! migration 000149) and summarised into the cycle's macro block (`ml_macro_indicators`).
//!
//! The table is optional: when it is missing (image rolled out before the migration), unreadable or empty, the
//! cycle runs without BPS indicators and reports why.
//!
//! The block keeps the newest periods of every series (24 monthly, 6 annual), at most [`MAX_ROWS_PER_DOMAIN`]
//! rows per domain and [`MAX_ROWS`] in all: exactly what the block reader (`BlokSiklus::Makro`) can show. When a
//! domain has more, every series keeps its newest values first, the province and Indonesia before regencies.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use ml_domain::entities::MacroIndicatorRow;
use ml_domain::indicators::MacroObservation;
use sqlx::{PgPool, Row};

/// `indikator_makro.sumber` of the BPS WebAPI crawler.
pub const SUMBER_BPS: &str = "BPS";
/// `indikator_makro.sumber` of the budget ratios derived from the DJPK crawler.
pub const SUMBER_DJPK: &str = "DJPK";
/// Years of history read: enough for annual features over a year of prices and six annual periods in the block.
const HISTORY_YEARS: i32 = 8;
/// Rows the block reader shows per domain and in all.
pub const MAX_ROWS_PER_DOMAIN: usize = 200;
pub const MAX_ROWS: usize = 600;
/// Column limits of `ml_macro_indicators` (migration 000135).
const MAX_INDIKATOR_CHARS: usize = 120;
const MAX_SATUAN_CHARS: usize = 32;
const MAX_WILAYAH_CHARS: usize = 16;

/// Observations read for one cycle and what to tell the operator about them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MacroLoad {
    pub observations: Vec<MacroObservation>,
    pub status: String,
}

impl MacroLoad {
    fn empty(status: impl Into<String>) -> Self {
        Self {
            observations: Vec::new(),
            status: status.into(),
        }
    }
}

/// `0000`, `11` and `11xx` as published; the WebAPI province code `1100` becomes `11`.
fn region(code: &str) -> Option<String> {
    let code = code.trim();
    match code {
        "1100" | "11" => Some("11".into()),
        "0000" => Some(code.into()),
        c if c.len() == 4 && c.starts_with("11") && c.bytes().all(|b| b.is_ascii_digit()) => Some(c.into()),
        _ => None,
    }
}

async fn read(pool: &PgPool, today: NaiveDate) -> Result<Vec<MacroObservation>, sqlx::Error> {
    let from = NaiveDate::from_ymd_opt(today.year() - HISTORY_YEARS, 1, 1).unwrap_or(NaiveDate::MIN);
    let rows = sqlx::query(
        r#"
        SELECT dataset, kunci, indikator, wilayah_kode, periode, frekuensi, nilai, satuan
        FROM public.indikator_makro
        WHERE sumber = ANY($1) AND periode >= $2 AND periode <= $3
        ORDER BY kunci, wilayah_kode, periode
        "#,
    )
    .bind([SUMBER_BPS, SUMBER_DJPK].as_slice())
    .bind(from)
    .bind(today)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let wilayah: String = r.try_get("wilayah_kode")?;
        let nilai: f64 = r.try_get("nilai")?;
        let Some(wilayah_kode) = region(&wilayah).filter(|_| nilai.is_finite()) else {
            continue;
        };
        out.push(MacroObservation {
            dataset: r.try_get("dataset")?,
            kunci: r.try_get("kunci")?,
            indikator: r.try_get("indikator")?,
            wilayah_kode,
            periode: r.try_get("periode")?,
            frekuensi: r.try_get("frekuensi")?,
            nilai,
            satuan: r.try_get("satuan")?,
        });
    }
    Ok(out)
}

/// Read the BPS indicators of the last [`HISTORY_YEARS`] years; never fails the cycle.
pub async fn load_bps_indicators(pool: &PgPool, today: NaiveDate) -> MacroLoad {
    let exists: Result<bool, sqlx::Error> =
        sqlx::query_scalar("SELECT to_regclass('public.indikator_makro') IS NOT NULL")
            .fetch_one(pool)
            .await;
    match exists {
        Ok(true) => {}
        Ok(false) => {
            return MacroLoad::empty(
                "tabel indikator_makro belum ada (migrasi 000149); indikator BPS dilewati",
            );
        }
        Err(e) => {
            tracing::warn!(error = %e, "indikator_makro tidak dapat diperiksa; indikator BPS dilewati");
            return MacroLoad::empty("indikator_makro tidak terbaca; indikator BPS dilewati");
        }
    }
    match read(pool, today).await {
        Ok(observations) if observations.is_empty() => {
            MacroLoad::empty("belum ada data BPS di indikator_makro; jalankan crawl BPS")
        }
        Ok(observations) => {
            let keys: BTreeSet<&str> = observations.iter().map(|o| o.kunci.as_str()).collect();
            let status = format!(
                "{} titik dari {} indikator BPS/DJPK (indikator_makro)",
                observations.len(),
                keys.len()
            );
            MacroLoad { observations, status }
        }
        Err(e) => {
            tracing::warn!(error = %e, "indikator_makro tidak terbaca; indikator BPS dilewati");
            MacroLoad::empty("indikator_makro tidak terbaca; indikator BPS dilewati")
        }
    }
}

/// Dataset of the DJPK crawler.
const DATASET_APBD: &str = "apbd_pemda";

/// Source of a dataset in the cycle's macro block.
fn cycle_source(dataset: &str) -> &'static str {
    if dataset == DATASET_APBD { SUMBER_DJPK } else { SUMBER_BPS }
}

/// Domain of a BPS dataset in the cycle's macro block.
pub fn cycle_domain(dataset: &str) -> &'static str {
    match dataset {
        "bps_inflasi" | "bps_inflasi_kota" | "ihk_150_kabkota" => "INFLASI",
        "bps_tenaga_kerja" => "TENAGA_KERJA",
        "bps_neraca" | DATASET_APBD => "NERACA_EKONOMI",
        "bps_konsumsi_pendapatan" => "KONSUMSI_PENDAPATAN",
        "bps_pertanian" => "PERTANIAN",
        "bps_kehutanan" => "KEHUTANAN",
        "bps_perikanan" => "PERIKANAN",
        _ => "LAINNYA",
    }
}

/// Newest periods of one series kept in the block.
fn periods_kept(frekuensi: &str) -> usize {
    match frekuensi {
        "TAHUNAN" => 6,
        "TRIWULANAN" => 8,
        _ => 24,
    }
}

fn is_percent(satuan: &str) -> bool {
    let s = satuan.trim();
    s.eq_ignore_ascii_case("persen") || s == "%"
}

/// Change against the previous period: points for a percentage, percent otherwise.
fn change(satuan: &str, prev: f64, cur: f64) -> Option<f64> {
    let v = if is_percent(satuan) {
        cur - prev
    } else if prev != 0.0 {
        (cur / prev - 1.0) * 100.0
    } else {
        return None;
    };
    v.is_finite().then(|| (v * 10_000.0).round() / 10_000.0)
}

fn region_rank(code: &str) -> u8 {
    match code {
        "11" => 0,
        "0000" => 1,
        _ => 2,
    }
}

fn truncate(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// Rows of the cycle's macro block (see the module docs), sorted by domain, indicator, region and newest period.
pub fn cycle_macro_rows(observations: &[MacroObservation]) -> Vec<MacroIndicatorRow> {
    // Series (key, region) -> period -> observation.
    let mut series: BTreeMap<(&str, &str), BTreeMap<NaiveDate, &MacroObservation>> = BTreeMap::new();
    for o in observations.iter().filter(|o| {
        o.nilai.is_finite()
            && !o.indikator.trim().is_empty()
            && o.wilayah_kode.chars().count() <= MAX_WILAYAH_CHARS
    }) {
        series
            .entry((o.kunci.as_str(), o.wilayah_kode.as_str()))
            .or_default()
            .insert(o.periode, o);
    }
    // Candidates per domain with their recency rank (0 = newest period of the series).
    let mut by_domain: BTreeMap<&'static str, Vec<(usize, MacroIndicatorRow)>> = BTreeMap::new();
    for points in series.values() {
        let points: Vec<&MacroObservation> = points.values().copied().collect();
        let Some(last) = points.last() else {
            continue;
        };
        let keep = periods_kept(&last.frekuensi);
        let first_kept = points.len().saturating_sub(keep);
        for (i, o) in points.iter().enumerate().skip(first_kept) {
            let rank = points.len() - 1 - i;
            let prev = i.checked_sub(1).map(|j| points[j].nilai);
            by_domain.entry(cycle_domain(&o.dataset)).or_default().push((
                rank,
                MacroIndicatorRow {
                    domain: cycle_domain(&o.dataset).into(),
                    indikator: truncate(&o.indikator, MAX_INDIKATOR_CHARS),
                    wilayah_kode: o.wilayah_kode.clone(),
                    periode: o.periode,
                    nilai: o.nilai,
                    satuan: truncate(&o.satuan, MAX_SATUAN_CHARS),
                    perubahan: prev.and_then(|p| change(&o.satuan, p, o.nilai)),
                    sumber: cycle_source(&o.dataset).into(),
                    is_carried_forward: false,
                    last_available_date: Some(last.periode),
                },
            ));
        }
    }
    // Share the total fairly: small domains keep everything, large ones split what is left.
    let mut demand: Vec<(&'static str, usize)> = by_domain
        .iter()
        .map(|(d, rows)| (*d, rows.len().min(MAX_ROWS_PER_DOMAIN)))
        .collect();
    demand.sort_by_key(|(d, n)| (*n, *d));
    let mut budget: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut left = MAX_ROWS;
    for (i, (domain, n)) in demand.iter().enumerate() {
        let share = left.div_ceil(demand.len() - i);
        let take = (*n).min(share);
        budget.insert(domain, take);
        left -= take;
    }
    let mut out = Vec::new();
    for (domain, mut rows) in by_domain {
        rows.sort_by(|(ra, a), (rb, b)| {
            ra.cmp(rb)
                .then(region_rank(&a.wilayah_kode).cmp(&region_rank(&b.wilayah_kode)))
                .then(a.indikator.cmp(&b.indikator))
                .then(a.wilayah_kode.cmp(&b.wilayah_kode))
        });
        rows.truncate(budget.get(domain).copied().unwrap_or(0));
        out.extend(rows.into_iter().map(|(_, r)| r));
    }
    out.sort_by(|a, b| {
        a.domain
            .cmp(&b.domain)
            .then(a.indikator.cmp(&b.indikator))
            .then(region_rank(&a.wilayah_kode).cmp(&region_rank(&b.wilayah_kode)))
            .then(a.wilayah_kode.cmp(&b.wilayah_kode))
            .then(b.periode.cmp(&a.periode))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(
        dataset: &str,
        kunci: &str,
        wilayah: &str,
        frek: &str,
        periode: NaiveDate,
        nilai: f64,
    ) -> MacroObservation {
        MacroObservation {
            dataset: dataset.into(),
            kunci: kunci.into(),
            indikator: format!("ind_{kunci}"),
            wilayah_kode: wilayah.into(),
            periode,
            frekuensi: frek.into(),
            nilai,
            satuan: if kunci == "ntp" { "indeks" } else { "persen" }.into(),
        }
    }

    fn month(i: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2024 + (i / 12) as i32, i % 12 + 1, 1).unwrap()
    }

    #[test]
    fn regions_are_normalised_and_limited_to_aceh_and_indonesia() {
        assert_eq!(region("1100").as_deref(), Some("11"));
        assert_eq!(region(" 1171 ").as_deref(), Some("1171"));
        assert_eq!(region("0000").as_deref(), Some("0000"));
        assert_eq!(region("1271"), None);
        assert_eq!(region("11ab"), None);
    }

    #[test]
    fn block_keeps_newest_periods_with_changes_and_domains() {
        let mut o = Vec::new();
        for i in 0..30 {
            o.push(obs(
                "bps_pertanian",
                "ntp",
                "11",
                "BULANAN",
                month(i),
                100.0 + f64::from(i),
            ));
        }
        for y in 2015..=2025 {
            let p = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
            o.push(obs(
                "bps_tenaga_kerja",
                "tpt",
                "1171",
                "TAHUNAN",
                p,
                5.0 + f64::from(y - 2015) / 10.0,
            ));
        }
        o.push(obs("bps_baru", "x", "11", "TAHUNAN", month(0), 1.0));
        let rows = cycle_macro_rows(&o);
        let ntp: Vec<&MacroIndicatorRow> = rows.iter().filter(|r| r.indikator == "ind_ntp").collect();
        assert_eq!(ntp.len(), 24, "24 newest months");
        assert_eq!(ntp[0].periode, month(29), "newest first");
        assert_eq!(ntp[0].domain, "PERTANIAN");
        assert_eq!(ntp[0].last_available_date, Some(month(29)));
        // Index: percent change against the previous month, also for the oldest kept month.
        assert_eq!(
            ntp[0].perubahan,
            Some(((129.0 / 128.0 - 1.0) * 100.0_f64 * 10_000.0).round() / 10_000.0)
        );
        assert!(ntp[23].perubahan.is_some());
        let tpt: Vec<&MacroIndicatorRow> = rows.iter().filter(|r| r.indikator == "ind_tpt").collect();
        assert_eq!(tpt.len(), 6, "6 newest years");
        assert_eq!(tpt[0].domain, "TENAGA_KERJA");
        assert_eq!(tpt[0].perubahan, Some(0.1), "percent: change in points");
        assert!(rows.iter().all(|r| r.sumber == "BPS" && !r.is_carried_forward));
        assert!(
            rows.iter()
                .any(|r| r.domain == "LAINNYA" && r.perubahan.is_none())
        );
    }

    #[test]
    fn block_fits_the_reader_and_keeps_every_series_newest_value_first() {
        let mut o = Vec::new();
        // Inflation: 4 keys x 7 regions x 30 months = 840 candidates (24 kept per series = 672).
        let regions = ["11", "0000", "1106", "1107", "1114", "1171", "1174"];
        for kunci in ["inflasi_mtm", "inflasi_yoy", "inflasi_ytd", "ihk"] {
            for r in regions {
                for i in 0..30 {
                    o.push(obs(
                        "bps_inflasi",
                        kunci,
                        r,
                        "BULANAN",
                        month(i),
                        1.0 + f64::from(i),
                    ));
                }
            }
        }
        // GDP: 3 keys x 23 regencies x 8 years.
        for kunci in ["pdrb_adhb", "pdrb_adhk", "pertumbuhan_ekonomi"] {
            for k in 1..=23 {
                for y in 2018..=2025 {
                    let p = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
                    o.push(obs(
                        "bps_neraca",
                        kunci,
                        &format!("11{k:02}"),
                        "TAHUNAN",
                        p,
                        f64::from(y),
                    ));
                }
            }
        }
        // Labour: 3 keys x 24 regions x 6 years; a small domain keeps everything.
        for kunci in ["tpt", "tpak", "upah_buruh"] {
            for k in 0..=23 {
                for y in 2020..=2025 {
                    let p = NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
                    let r = if k == 0 {
                        "11".to_string()
                    } else {
                        format!("11{k:02}")
                    };
                    o.push(obs("bps_tenaga_kerja", kunci, &r, "TAHUNAN", p, f64::from(y)));
                }
            }
        }
        o.push(obs(
            "bps_kehutanan",
            "produksi_kayu",
            "11",
            "TAHUNAN",
            month(0),
            7.0,
        ));
        let rows = cycle_macro_rows(&o);
        let count = |d: &str| rows.iter().filter(|r| r.domain == d).count();
        assert_eq!(count("KEHUTANAN"), 1);
        assert_eq!(count("INFLASI"), MAX_ROWS_PER_DOMAIN);
        assert_eq!(count("NERACA_EKONOMI"), MAX_ROWS_PER_DOMAIN);
        assert_eq!(count("TENAGA_KERJA"), 199, "what is left of the total");
        assert_eq!(rows.len(), MAX_ROWS);
        // Every inflation series keeps its newest month before any series gets an older one.
        let newest: BTreeSet<(&str, &str)> = rows
            .iter()
            .filter(|r| r.domain == "INFLASI" && r.periode == month(29))
            .map(|r| (r.indikator.as_str(), r.wilayah_kode.as_str()))
            .collect();
        assert_eq!(newest.len(), 28);
        assert!(
            rows.iter()
                .filter(|r| r.domain == "INFLASI")
                .all(|r| r.periode >= month(29 - 7)),
            "200 rows over 28 series: 7 full months and part of the 8th"
        );
        // Every regency's GDP growth has its newest year.
        assert_eq!(
            rows.iter()
                .filter(|r| r.indikator == "ind_pertumbuhan_ekonomi" && r.periode.year() == 2025)
                .count(),
            23
        );
    }

    #[test]
    fn long_names_and_units_are_cut_to_the_column_limits() {
        let mut o = obs("bps_inflasi", "ihk", "11", "BULANAN", month(0), 1.0);
        o.indikator = "i".repeat(200);
        o.satuan = "s".repeat(50);
        let rows = cycle_macro_rows(&[o]);
        assert_eq!(rows[0].indikator.chars().count(), MAX_INDIKATOR_CHARS);
        assert_eq!(rows[0].satuan.chars().count(), MAX_SATUAN_CHARS);
    }
}

//! Raw dataset filtering & vintage deduplication (replaces MongoDB `unseen_reader.py`).
//!
//! Enforces every anti-bias & anti-leakage contract rule on Parquet records read from `raw/`.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use ml_domain::constants::{FIELD_CONSUMER_TYPE, OFFICIAL_PRICE_SOURCES, field_status_weight};
use ml_domain::entities::CrawlRunMetadata;

use crate::schemas::{RawPriceRecord, SilverPriceRow};

/// `indikator` of a consumer price in one regency.
const PRICE_INDICATOR: &str = "harga";

/// Filter raw crawler price records into clean, deduplicated, leakage-free Silver rows.
///
/// Rules enforced:
/// 1. Only genuine observations (`is_carried_forward == false` and `nilai > 0`, finite).
/// 2. Excludes forecasts (`jenis_data == "PRAKIRAAN"`).
/// 3. Excludes demo seed entries (`HRG-D*`), rejected field entries, and producer (non-consumer) prices.
/// 4. Applies incremental watermark (`periode > watermark`) when provided.
/// 5. Keeps latest `crawled_at` vintage per `(kunci_seri, periode)` (revisions replace older snapshots).
/// 6. Official rows must be the price itself (`harga`): averages of a province and distances to a ceiling price
///    share the files' layout but not their meaning.
/// 7. Prefers official sources in order `PIHPS -> SP2KP -> BAPANAS`.
///
/// Takes the records by value: a year of daily prices is over 100,000 of them, too many to hold twice in the worker.
pub fn filter_and_dedup_raw_prices(
    records: Vec<RawPriceRecord>,
    watermark: Option<NaiveDate>,
) -> Vec<SilverPriceRow> {
    let mut best_by_key: BTreeMap<(String, NaiveDate), RawPriceRecord> = BTreeMap::new();

    for rec in records {
        if rec.is_carried_forward {
            continue;
        }
        let Some(val) = rec.nilai else {
            continue;
        };
        if !val.is_finite() || val <= 0.0 {
            continue;
        }
        if rec.jenis_data.eq_ignore_ascii_case("PRAKIRAAN") {
            continue;
        }
        if rec.record_id.starts_with("HRG-D") || rec.kunci_seri.starts_with("HRG-D") {
            continue;
        }
        if let Some(wm) = watermark
            && rec.periode <= wm
        {
            continue;
        }
        if rec.sumber != "LAPANGAN" && rec.indikator != PRICE_INDICATOR {
            continue;
        }
        if rec.sumber == "LAPANGAN" {
            // Series keys read `<komoditas>:<kabupaten>:<tipe>:E<id>`; producer prices sit at another level.
            if rec.kunci_seri.split(':').nth(2).is_some_and(|tipe| tipe != FIELD_CONSUMER_TYPE) {
                continue;
            }
            let status = rec.status_validasi.as_deref().unwrap_or("");
            if field_status_weight(status).is_none() {
                continue;
            }
        }

        let key = (rec.kunci_seri.clone(), rec.periode);
        match best_by_key.get(&key) {
            None => {
                best_by_key.insert(key, rec);
            }
            Some(existing) => {
                let rec_newer = rec.crawled_at > existing.crawled_at;
                let rec_same_time = rec.crawled_at == existing.crawled_at;
                let rec_better_source =
                    source_priority(&rec.sumber) < source_priority(&existing.sumber);
                if rec_newer || (rec_same_time && rec_better_source) {
                    best_by_key.insert(key, rec);
                }
            }
        }
    }

    best_by_key
        .into_values()
        .filter_map(|rec| {
            let kom = rec.komoditas_kode?;
            let kab = rec.kabupaten_kode?;
            let nilai = rec.nilai?;
            let weight = if rec.sumber == "LAPANGAN" {
                field_status_weight(rec.status_validasi.as_deref().unwrap_or(""))?
            } else {
                1.0
            };
            Some(SilverPriceRow {
                kunci_seri: rec.kunci_seri,
                sumber: rec.sumber,
                komoditas_kode: kom,
                kabupaten_kode: kab,
                periode: rec.periode,
                nilai,
                satuan: rec.satuan,
                weight,
                crawled_at: rec.crawled_at,
            })
        })
        .collect()
}

/// Filter `crawl_runs` for source freshness assessment (excludes `BACKFILL` and `DILEWATI:` runs).
pub fn filter_runs_for_freshness(runs: &[CrawlRunMetadata]) -> Vec<&CrawlRunMetadata> {
    runs.iter()
        .filter(|r| !r.trigger.eq_ignore_ascii_case("BACKFILL"))
        .filter(|r| !r.message.starts_with("DILEWATI:"))
        .collect()
}

fn source_priority(source: &str) -> usize {
    OFFICIAL_PRICE_SOURCES
        .iter()
        .position(|&s| s == source)
        .unwrap_or(OFFICIAL_PRICE_SOURCES.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use ml_domain::enums::SourceStatus;

    struct RecArgs<'a> {
        id: &'a str,
        sumber: &'a str,
        day: u32,
        nilai: Option<f64>,
        hour: u32,
        carried: bool,
        jenis: &'a str,
        validasi: Option<&'a str>,
    }

    fn mk(a: RecArgs<'_>) -> RawPriceRecord {
        let periode = NaiveDate::from_ymd_opt(2026, 6, a.day).unwrap();
        RawPriceRecord {
            record_id: a.id.into(),
            sumber: a.sumber.into(),
            dataset: "harga_pangan_harian".into(),
            kunci_seri: "CBM-KRT:1171".into(),
            indikator: "harga".into(),
            komoditas_kode: Some("CBM-KRT".into()),
            kabupaten_kode: Some("1171".into()),
            satuan: "Rp/kg".into(),
            frekuensi: "HARIAN".into(),
            periode,
            nilai: a.nilai,
            is_carried_forward: a.carried,
            last_available_date: Some(periode),
            crawled_at: Utc.with_ymd_and_hms(2026, 6, a.day, a.hour, 0, 0).unwrap(),
            crawl_date: format!("2026-06-{:02}", a.day),
            source_status: SourceStatus::Fresh,
            run_id: format!("R-{}", a.hour),
            jenis_data: a.jenis.into(),
            status_validasi: a.validasi.map(Into::into),
        }
    }

    #[test]
    fn enforces_all_anti_bias_anti_leakage_and_vintage_rules() {
        let records = vec![
            // Older vintage — must be replaced by newer revision below.
            mk(RecArgs { id: "old", sumber: "PIHPS", day: 10, nilai: Some(40_000.0), hour: 6, carried: false, jenis: "HISTORIS", validasi: None }),
            mk(RecArgs { id: "new", sumber: "PIHPS", day: 10, nilai: Some(41_500.0), hour: 12, carried: false, jenis: "HISTORIS", validasi: None }),
            // Carried-forward & null error rows — excluded.
            mk(RecArgs { id: "cf", sumber: "PIHPS", day: 11, nilai: Some(41_500.0), hour: 6, carried: true, jenis: "HISTORIS", validasi: None }),
            mk(RecArgs { id: "err", sumber: "PIHPS", day: 11, nilai: None, hour: 7, carried: false, jenis: "HISTORIS", validasi: None }),
            // Forecast row — excluded from historical features.
            mk(RecArgs { id: "fc", sumber: "BMKG", day: 12, nilai: Some(28.0), hour: 6, carried: false, jenis: "PRAKIRAAN", validasi: None }),
            // Demo & rejected field entries — excluded.
            mk(RecArgs { id: "HRG-D01", sumber: "LAPANGAN", day: 13, nilai: Some(45_000.0), hour: 6, carried: false, jenis: "HISTORIS", validasi: Some("DIPUBLIKASI") }),
            mk(RecArgs { id: "rej", sumber: "LAPANGAN", day: 13, nilai: Some(45_000.0), hour: 6, carried: false, jenis: "HISTORIS", validasi: Some("DITOLAK") }),
            // Valid submitted field entry — kept with weight 0.3.
            mk(RecArgs { id: "sub", sumber: "LAPANGAN", day: 13, nilai: Some(44_000.0), hour: 8, carried: false, jenis: "HISTORIS", validasi: Some("DIAJUKAN") }),
            // Producer price — excluded, it is not a consumer price level.
            RawPriceRecord {
                kunci_seri: "CBM-KRT:1171:PRODUSEN:E9".into(),
                ..mk(RecArgs { id: "prod", sumber: "LAPANGAN", day: 14, nilai: Some(30_000.0), hour: 8, carried: false, jenis: "HISTORIS", validasi: Some("DIPUBLIKASI") })
            },
            // Below watermark — excluded.
            mk(RecArgs { id: "before_wm", sumber: "PIHPS", day: 5, nilai: Some(39_000.0), hour: 6, carried: false, jenis: "HISTORIS", validasi: None }),
        ];

        let wm = Some(NaiveDate::from_ymd_opt(2026, 6, 8).unwrap());
        let out = filter_and_dedup_raw_prices(records, wm);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].periode, NaiveDate::from_ymd_opt(2026, 6, 10).unwrap());
        assert!((out[0].nilai - 41_500.0).abs() < 1e-6);
        assert!((out[0].weight - 1.0).abs() < 1e-6);

        assert_eq!(out[1].periode, NaiveDate::from_ymd_opt(2026, 6, 13).unwrap());
        assert!((out[1].nilai - 44_000.0).abs() < 1e-6);
        assert!((out[1].weight - 0.3).abs() < 1e-6);
    }

    #[test]
    fn excludes_backfill_and_skipped_runs_from_freshness() {
        let mk_run = |id: &str, trigger: &str, msg: &str| CrawlRunMetadata {
            run_id: id.into(),
            crawler: "c".into(),
            sumber: "PIHPS".into(),
            dataset: "harga".into(),
            crawl_date: "2026-06-30".into(),
            started_at: Utc::now(),
            finished_at: None,
            status: SourceStatus::Fresh,
            new_rows: 10,
            carried_forward_rows: 0,
            last_available_date: None,
            s3_prefix: "raw/...".into(),
            schema_version: "v1".into(),
            message: msg.into(),
            trigger: trigger.into(),
        };
        let runs = vec![
            mk_run("1", "JADWAL", "ok"),
            mk_run("2", "BACKFILL", "ok"),
            mk_run("3", "JADWAL", "DILEWATI: robots"),
        ];
        let kept = filter_runs_for_freshness(&runs);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].run_id, "1");
    }
}

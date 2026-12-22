//! BPS indicators of a cycle against real PostgreSQL: reading `indikator_makro` (migration 000149) and writing the
//! cycle's macro block `ml_macro_indicators`. Skipped unless `TEST_DATABASE_URL` is set.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate};
use ml_data::indikator_makro::{cycle_macro_rows, load_bps_indicators};
use ml_data::serving_writer::commit_to_postgres_with_origin;
use ml_domain::entities::{CycleOutputs, CycleSummary};
use ml_domain::enums::CycleStatus;
use ml_domain::indicators::MacroObservation;
use serde_json::{Value, json};
use sqlx::PgPool;

const CYCLE: &str = "C19991221T03Z";
const KEY_PREFIX: &str = "uji_ml_makro_";

fn d(y: i32, m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, 1).unwrap()
}

#[tokio::test]
async fn bps_indicators_are_read_from_indikator_makro_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let clear = async || {
        sqlx::query("DELETE FROM indikator_makro WHERE kunci LIKE $1")
            .bind(format!("{KEY_PREFIX}%"))
            .execute(&pool)
            .await
            .unwrap();
    };
    clear().await;
    let today = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
    for (sumber, kunci, wilayah, periode, nilai) in [
        ("BPS", "ntp", "1100", d(2026, 10), 128.9),
        ("BPS", "ntp", "1100", d(2026, 11), 128.92),
        ("BPS", "ntp", "0000", d(2026, 11), 123.1),
        ("BPS", "ntp", "1171", d(2017, 12), 99.0), // older than the history read
        ("BPS", "ntp", "1271", d(2026, 11), 120.0), // outside Aceh
        ("BPS_TABLES", "ntp", "1100", d(2026, 11), 1.0), // another source
    ] {
        sqlx::query(
            "INSERT INTO indikator_makro (sumber, dataset, kunci, indikator, wilayah_kode, periode, frekuensi,
                                          nilai, satuan, run_id)
             VALUES ($1, 'bps_pertanian', $2, 'nilai_tukar_petani', $3, $4, 'BULANAN', $5, 'indeks', 'uji')",
        )
        .bind(sumber)
        .bind(format!("{KEY_PREFIX}{kunci}"))
        .bind(wilayah)
        .bind(periode)
        .bind(nilai)
        .execute(&pool)
        .await
        .unwrap();
    }
    let load = load_bps_indicators(&pool, today).await;
    clear().await;

    let mine: Vec<&MacroObservation> = load
        .observations
        .iter()
        .filter(|o| o.kunci.starts_with(KEY_PREFIX))
        .collect();
    assert_eq!(mine.len(), 3, "{:?}", load.status);
    assert!(load.status.contains("titik dari"), "{}", load.status);
    let province: Vec<(NaiveDate, f64)> = mine
        .iter()
        .filter(|o| o.wilayah_kode == "11")
        .map(|o| (o.periode, o.nilai))
        .collect();
    assert_eq!(
        province,
        [(d(2026, 10), 128.9), (d(2026, 11), 128.92)],
        "1100 is the province"
    );
    let o = mine[0];
    assert_eq!(
        (
            o.dataset.as_str(),
            o.indikator.as_str(),
            o.frekuensi.as_str(),
            o.satuan.as_str()
        ),
        ("bps_pertanian", "nilai_tukar_petani", "BULANAN", "indeks")
    );
    assert!(mine.iter().any(|o| o.wilayah_kode == "0000"));
}

fn outputs(macro_indicators: Vec<ml_domain::entities::MacroIndicatorRow>) -> CycleOutputs {
    CycleOutputs {
        summary: CycleSummary {
            cycle_id: CYCLE.into(),
            // Old timestamps, so no reader of the shared test database takes this as the latest cycle.
            cycle_timestamp: DateTime::parse_from_rfc3339("1999-12-21T03:00:00Z")
                .unwrap()
                .to_utc(),
            data_cutoff: NaiveDate::from_ymd_opt(1999, 12, 21).unwrap(),
            duration_ms: Some(1),
            status: CycleStatus::Succeeded,
            message: "uji makro".into(),
            code_version: "uji".into(),
            target_inflasi: Some("INDEKS_PANGAN".into()),
            counts: BTreeMap::new(),
            model_metrics: json!({}),
        },
        forecasts: vec![],
        clusters: vec![],
        risk_predictions: vec![],
        xai: vec![],
        ews_signals: vec![],
        macro_indicators,
    }
}

fn obs(
    dataset: &str,
    kunci: &str,
    indikator: &str,
    wilayah: &str,
    periode: NaiveDate,
    nilai: f64,
) -> MacroObservation {
    let annual = dataset == "bps_neraca";
    MacroObservation {
        dataset: dataset.into(),
        kunci: kunci.into(),
        indikator: indikator.into(),
        wilayah_kode: wilayah.into(),
        periode,
        frekuensi: if annual { "TAHUNAN" } else { "BULANAN" }.into(),
        nilai,
        satuan: if kunci == "ntp" { "indeks" } else { "persen" }.into(),
    }
}

#[tokio::test]
async fn cycle_commit_writes_the_macro_block_once_and_drops_it_with_the_cycle_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let delete_cycle = async || {
        sqlx::query("DELETE FROM ml_training_cycles WHERE cycle_id = $1")
            .bind(CYCLE)
            .execute(&pool)
            .await
            .unwrap();
    };
    delete_cycle().await;

    let mut observations = Vec::new();
    for m in 1..=11 {
        observations.push(obs(
            "bps_pertanian",
            "ntp",
            "nilai_tukar_petani",
            "11",
            d(2026, m),
            120.0 + f64::from(m),
        ));
        observations.push(obs(
            "bps_inflasi",
            "inflasi_yoy",
            "inflasi_year_on_year",
            "1171",
            d(2026, m),
            2.0 + f64::from(m) / 10.0,
        ));
    }
    observations.push(obs(
        "bps_neraca",
        "pertumbuhan_ekonomi",
        "laju_pertumbuhan_pdrb",
        "1106",
        d(2025, 1),
        4.4,
    ));
    let rows = cycle_macro_rows(&observations);
    assert_eq!(rows.len(), 23);
    // The same cycle twice (a second run within the hour): rows are replaced, not duplicated. A synthetic
    // cycle writes the block the same way and leaves the model registry of the shared database alone.
    for _ in 0..2 {
        commit_to_postgres_with_origin(&pool, &outputs(rows.clone()), "uji", "p", "m", true, "shadow")
            .await
            .unwrap();
    }

    // The query of the block reader (`BlokSiklus::Makro` in postgres-primary).
    let block: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(t) FROM (
             SELECT domain, indikator, NULLIF(wilayah_kode, '') AS wilayah_kode, periode, nilai, satuan,
                    perubahan, sumber, is_carried_forward, last_available_date
               FROM (SELECT *, ROW_NUMBER() OVER (PARTITION BY domain ORDER BY periode DESC, id) AS urutan
                       FROM ml_macro_indicators WHERE cycle_id = $1) m
              WHERE urutan <= 200 ORDER BY domain, indikator, wilayah_kode, periode DESC LIMIT 600) t",
    )
    .bind(CYCLE)
    .fetch_all(&pool)
    .await
    .unwrap();
    let cycle_ts: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT to_char(m.cycle_timestamp AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24')
           FROM ml_macro_indicators m JOIN ml_training_cycles c USING (cycle_id)
          WHERE m.cycle_id = $1 AND m.cycle_timestamp = c.cycle_timestamp",
    )
    .bind(CYCLE)
    .fetch_all(&pool)
    .await
    .unwrap();
    delete_cycle().await;
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ml_macro_indicators WHERE cycle_id = $1")
        .bind(CYCLE)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(block.len(), 23, "one row per period, no duplicates");
    assert_eq!(cycle_ts, ["1999-12-21 03"], "same timestamp as the cycle header");
    let domains: Vec<&str> = block.iter().filter_map(|r| r["domain"].as_str()).collect();
    assert_eq!(domains.iter().filter(|d| **d == "INFLASI").count(), 11);
    assert_eq!(domains.iter().filter(|d| **d == "PERTANIAN").count(), 11);
    assert_eq!(domains.iter().filter(|d| **d == "NERACA_EKONOMI").count(), 1);
    let first = &block[0];
    assert_eq!(first["indikator"], "inflasi_year_on_year");
    assert_eq!(first["wilayah_kode"], "1171");
    assert_eq!(first["periode"], "2026-11-01");
    assert_eq!(first["last_available_date"], "2026-11-01");
    assert_eq!(first["satuan"], "persen");
    assert_eq!(first["sumber"], "BPS");
    assert_eq!(first["is_carried_forward"], false);
    assert!(
        (first["perubahan"].as_f64().unwrap() - 0.1).abs() < 1e-9,
        "points for a percentage"
    );
    let ntp = block
        .iter()
        .find(|r| r["indikator"] == "nilai_tukar_petani" && r["periode"] == "2026-11-01")
        .unwrap();
    assert!((ntp["perubahan"].as_f64().unwrap() - (131.0 / 130.0 - 1.0) * 100.0).abs() < 1e-3);
    let growth = block.iter().find(|r| r["domain"] == "NERACA_EKONOMI").unwrap();
    assert!(growth["perubahan"].is_null(), "no previous year");
    assert_eq!(left, 0, "rows follow their cycle");
}

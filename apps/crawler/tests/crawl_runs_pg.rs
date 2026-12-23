#![allow(clippy::expect_used)]
//! `public.crawl_runs` contract against real PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use chrono::{NaiveDate, Utc};
use crawler::adapters::{DEFAULT_ACTIVE_SOURCES, active_sources};
use pg_shared::{CrawlDetails, CrawlRunUpsert, has_duplicate_source_sha, latest_successful_crawl_date, upsert_crawl_run};
use sqlx::PgPool;

const SOURCE: &str = "UJI_KONTRAK";

fn row(run_id: &str, status: &str, new_count: i32, source_sha: &str) -> CrawlRunUpsert {
    CrawlRunUpsert {
        run_id: run_id.into(),
        crawler: "uji".into(),
        source_code: SOURCE.into(),
        dataset_name: "ds".into(),
        crawl_date: NaiveDate::from_ymd_opt(2026, 12, 21).expect("date"),
        started_at: Utc::now(),
        finished_at: Some(Utc::now()),
        status: status.into(),
        new_count,
        carried_forward_count: 0,
        duplicate_count: 0,
        last_available_date: None,
        s3_prefix: format!("s3://dev/raw/run_id={run_id}/"),
        schema_version: "v1".into(),
        payload_sha256: String::new(),
        source_sha256: source_sha.into(),
        message: String::new(),
        trigger: "MANUAL".into(),
        details: CrawlDetails::default(),
    }
}

#[tokio::test]
async fn statuses_long_ids_and_duplicate_detection_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.expect("koneksi");
    let clear = || sqlx::query("DELETE FROM public.crawl_runs WHERE sumber = $1").bind(SOURCE).execute(&pool);
    clear().await.expect("bersih");

    // An empty response stored earlier must not mark later data as a duplicate.
    let sha = "a".repeat(64);
    upsert_crawl_run(&pool, &row("kosong", "STALE_CARRIED_FORWARD", 0, &sha)).await.expect("stale");
    let is_duplicate = |root: &'static str| has_duplicate_source_sha(&pool, SOURCE, "ds", &sha, root);
    assert!(!is_duplicate("s3://dev/").await.expect("cek"));
    upsert_crawl_run(&pool, &row("isi", "FRESH", 10, &sha)).await.expect("fresh");
    assert!(is_duplicate("s3://dev/").await.expect("cek"));
    // After a switch to another bucket the same data has to be stored there again.
    assert!(!is_duplicate("s3://staging/").await.expect("cek"));
    assert!(!is_duplicate("s3://de/").await.expect("cek"));

    // The longest BPS table names produce run ids beyond the old 80-character limit.
    let long_id = "2026-12-21T114654:BPS_TABLES:bps_tbl_49_konsumsi_telur_susu_komoditas_2025_x:BACKFILL";
    assert!(long_id.len() > 80);
    upsert_crawl_run(&pool, &row(long_id, "SKIPPED_DUPLICATE", 0, "")).await.expect("id panjang");
    upsert_crawl_run(&pool, &row("dilewati", "SKIPPED", 0, "")).await.expect("skipped");
    assert!(latest_successful_crawl_date(&pool, SOURCE).await.expect("tanggal").is_some());
    clear().await.expect("bersih");
}

#[tokio::test]
async fn a_paused_source_is_left_out_and_row_counts_are_kept_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.expect("koneksi");
    let clear = async || {
        sqlx::query("DELETE FROM sumber_data WHERE kode = 'SRC-UJI-JEDA'").execute(&pool).await.expect("bersih");
        sqlx::query("DELETE FROM public.crawl_runs WHERE sumber = 'UJI_RINCIAN'").execute(&pool).await.expect("bersih");
    };
    clear().await;
    sqlx::query(
        "INSERT INTO sumber_data (kode, nama, penyedia, jenis, cakupan, jadwal_cron, atribusi, status, sumber_crawl)
         SELECT 'SRC-UJI-JEDA', 'Uji', 'Uji', jenis, 'Aceh', '0 6 * * *', 'Uji', 'DIJEDA', '{DJPK}' FROM sumber_data LIMIT 1",
    )
    .execute(&pool)
    .await
    .expect("sumber");
    let active = active_sources(Some(&pool)).await;
    assert!(!active.iter().any(|s| s == "DJPK") && active.iter().any(|s| s == "PIHPS"), "{active:?}");
    assert_eq!(active_sources(None).await.len(), DEFAULT_ACTIVE_SOURCES.len());

    let details = CrawlDetails {
        silver: 7,
        unmapped: [("com_99".to_string(), 2)].into(),
        rejected: [("harga di luar batas".to_string(), 1)].into(),
        ..CrawlDetails::default()
    };
    let run = CrawlRunUpsert { source_code: "UJI_RINCIAN".into(), details, ..row("rincian", "FRESH", 7, "") };
    upsert_crawl_run(&pool, &run).await.expect("simpan");
    let stored: serde_json::Value =
        sqlx::query_scalar("SELECT rincian FROM public.crawl_runs WHERE run_id = 'rincian'").fetch_one(&pool).await.expect("rincian");
    assert_eq!(
        stored,
        serde_json::json!({ "silver": 7, "tak_terpetakan": { "com_99": 2 }, "tidak_valid": { "harga di luar batas": 1 } })
    );
    clear().await;
}

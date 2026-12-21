#![allow(clippy::expect_used)]
//! `public.crawl_runs` contract against real PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use chrono::{NaiveDate, Utc};
use pg_shared::{CrawlRunUpsert, has_duplicate_source_sha, latest_successful_crawl_date, upsert_crawl_run};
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
        last_available_date: None,
        s3_prefix: format!("s3://dev/raw/run_id={run_id}/"),
        schema_version: "v1".into(),
        payload_sha256: String::new(),
        source_sha256: source_sha.into(),
        message: String::new(),
        trigger: "MANUAL".into(),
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

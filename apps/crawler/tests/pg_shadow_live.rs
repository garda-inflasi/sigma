#![allow(clippy::expect_used, clippy::unwrap_used)]

use bytes::Bytes;
use crawler::adapters::field_entries::sync_field_entries;
use crawler::storage::Zone1ParquetWriter;
use crawler_core::domain::TriggerType;
use pg_shared::{PgPoolConfig, build_pool, try_lock_crawler_job};

#[tokio::test]
#[ignore = "requires live PostgreSQL via DATABASE_URL"]
async fn live_pg_shadow_sync_and_advisory_lock_and_ml_data_decode() {
    let dsn = std::env::var("DATABASE_URL").expect("DATABASE_URL required");
    let pool = build_pool(&PgPoolConfig::new("crawler-shadow-test", dsn, 2))
        .await
        .expect("pool");

    // 1. Advisory lock mutual exclusion check
    let mut tx_a = pool.begin().await.expect("tx_a");
    let mut tx_b = pool.begin().await.expect("tx_b");
    assert!(try_lock_crawler_job(&mut tx_a, "shadow_test").await.expect("lock a"));
    assert!(!try_lock_crawler_job(&mut tx_b, "shadow_test").await.expect("lock b"));
    tx_a.rollback().await.expect("rb a");
    tx_b.rollback().await.expect("rb b");

    // 2. Live read from ml.v_raw_harga -> ZSTD Parquet Zone 1 -> public.crawl_runs -> ml-data decode
    let tmp = std::env::temp_dir().join(format!("garda-crawler-shadow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let writer = Zone1ParquetWriter::local_only(&tmp, "data-raw", "");

    let outcome = sync_field_entries(&pool, &writer, TriggerType::Manual)
        .await
        .expect("sync_field_entries");
    assert!(outcome.written_count > 0, "expected real rows from ml.v_raw_harga");

    // Verify manifest & Parquet exist and ml-data can decode the full real dataset
    let manifest_path = tmp.join(format!("_manifests/run_id={}.json", outcome.run_id));
    let manifest_raw = std::fs::read_to_string(&manifest_path).expect("manifest exists");
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).expect("manifest json");
    let parquet_key = manifest["parquet_key"].as_str().expect("parquet_key");
    let pq_bytes = std::fs::read(tmp.join(parquet_key)).expect("parquet exists");
    let decoded = ml_data::medallion::decode_raw_prices_parquet(Bytes::from(pq_bytes))
        .expect("ml-data decode full live shadow parquet");
    assert_eq!(decoded.len(), outcome.written_count);

    // Cleanup shadow artifacts & DB row
    sqlx::query("DELETE FROM public.crawl_runs WHERE run_id = $1")
        .bind(&outcome.run_id)
        .execute(&pool)
        .await
        .expect("cleanup crawl_runs");
    let _ = std::fs::remove_dir_all(&tmp);
    println!(
        "SHADOW_OK run_id={} written={} rejected={} parquet_bytes={}",
        outcome.run_id,
        outcome.written_count,
        outcome.rejected_count,
        manifest["byte_size"]
    );
}

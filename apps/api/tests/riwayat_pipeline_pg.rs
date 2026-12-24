#![allow(clippy::expect_used, clippy::unwrap_used)]
//! New rows per source of one crawl in the pipeline history. Needs `TEST_DATABASE_URL`; skipped without it.

use postgres_primary::riwayat_ops::{FilterRiwayat, PgRiwayatOps};
use serde_json::json;
use sqlx::PgPool;

#[tokio::test]
async fn a_crawl_row_shows_the_new_rows_of_every_source_in_its_cycle_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let clear = || sqlx::query("DELETE FROM crawl_runs WHERE run_id LIKE 'uji-siklus-%'").execute(&pool);
    clear().await.unwrap();
    for (id, source, day, new_rows) in
        [("a", "UJI_X", 10, 460), ("b", "UJI_X", 10, 5), ("c", "UJI_Y", 10, 0), ("d", "UJI_X", 11, 7)]
    {
        sqlx::query(
            "INSERT INTO crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status,
                                     jumlah_baru, s3_prefix, pemicu)
             VALUES ($1, 'garda-crawler', $2, 'ds', make_date(2031, 3, $3), make_date(2031, 3, $3),
                     make_date(2031, 3, $3) + interval '1 minute', 'FRESH', $4, '', 'JADWAL')",
        )
        .bind(format!("uji-siklus-{id}"))
        .bind(source)
        .bind(day)
        .bind(new_rows)
        .execute(&pool)
        .await
        .unwrap();
    }
    let filter = FilterRiwayat { sumber: Some("UJI_X".into()), ..FilterRiwayat::default() };
    let (rows, total) = PgRiwayatOps::new(pool.clone()).daftar(&filter, 1, 10).await.unwrap();
    clear().await.unwrap();
    assert_eq!(total, 3);
    let per_source: Vec<_> = rows.iter().map(|r| r["baris_baru_siklus"].clone()).collect();
    let first_day = json!({ "UJI_X": 465, "UJI_Y": 0 });
    assert_eq!(per_source, [json!({ "UJI_X": 7 }), first_day.clone(), first_day]);
}

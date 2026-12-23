//! Discovery of raw runs against real PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use chrono::NaiveDate;
use ml_data::raw_discovery::list_fresh_runs;
use sqlx::PgPool;

const SOURCE: &str = "UJI_TEMUAN";

#[tokio::test]
async fn only_fresh_non_synthetic_runs_are_listed_newest_first_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let clear = || sqlx::query("DELETE FROM public.crawl_runs WHERE sumber = $1").bind(SOURCE).execute(&pool);
    clear().await.unwrap();
    for (id, crawler, status, new_rows, prefix, minute) in [
        ("lama", "garda-crawler", "FRESH", 5, "s3://b/raw/lama/", 1),
        ("baru", "garda-crawler", "FRESH", 5, "s3://b/raw/baru/", 2),
        ("sintetis-1", "mlv2-shadow-seed", "FRESH", 1680, "raw/x.parquet", 3),
        ("sintetis-2", "garda-crawler", "FRESH", 1680, "_shadow/mlv2/raw/x.parquet", 4),
        ("kosong", "garda-crawler", "FRESH", 0, "", 5),
        ("duplikat", "garda-crawler", "SKIPPED_DUPLICATE", 0, "", 6),
        ("gagal", "garda-crawler", "ERROR", 0, "", 7),
    ] {
        sqlx::query(
            "INSERT INTO public.crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai,
                                            status, jumlah_baru, s3_prefix, pemicu)
             VALUES ($1, $2, $3, 'ds', '2026-12-21', now(), now() + make_interval(mins => $4), $5, $6, $7, 'MANUAL')",
        )
        .bind(format!("uji-temuan-{id}"))
        .bind(crawler)
        .bind(SOURCE)
        .bind(minute)
        .bind(status)
        .bind(new_rows)
        .bind(prefix)
        .execute(&pool)
        .await
        .unwrap();
    }
    // The SP2KP statistics repeat prices that training already reads.
    for name in ["sp2kp_harga_pasar_aceh", "sp2kp_harga_variant_aceh", "sp2kp_tabulasi_harga_aceh"] {
        sqlx::query(
            "INSERT INTO public.crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai,
                                            status, jumlah_baru, s3_prefix, pemicu)
             VALUES ($1, 'garda-crawler', $2, $3, '2026-12-21', now(), now(), 'FRESH', 5, $4, 'MANUAL')",
        )
        .bind(format!("uji-temuan-{name}"))
        .bind(SOURCE)
        .bind(name)
        .bind(format!("s3://b/raw/{name}/"))
        .execute(&pool)
        .await
        .unwrap();
    }
    let today = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
    let ids: Vec<String> =
        list_fresh_runs(&pool, &[SOURCE], today, 400).await.unwrap().into_iter().map(|r| r.run_id).collect();
    clear().await.unwrap();
    assert_eq!(ids, ["uji-temuan-baru", "uji-temuan-lama"]);
}

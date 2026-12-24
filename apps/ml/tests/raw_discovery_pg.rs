//! Discovery of raw runs against real PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use chrono::NaiveDate;
use ml::worker::has_new_prices;
use ml_data::raw_discovery::{PRICE_SOURCES, list_fresh_runs, settle_runs};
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

/// A startup or hourly cycle trains only when a price run arrived that no successful training has settled.
#[tokio::test]
async fn training_is_skipped_until_a_price_run_changes_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    // Far from the real rows of the test database, so only the runs below are in the window.
    let today = NaiveDate::from_ymd_opt(2031, 3, 10).unwrap();
    let clear = async || {
        sqlx::query("DELETE FROM public.crawl_runs WHERE run_id LIKE 'uji-latih-%'").execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM public.ml_training_inputs WHERE crawl_run_id LIKE 'uji-latih-%'")
            .execute(&pool)
            .await
            .unwrap();
    };
    let crawl = async |id: &str, source: &str, dataset: &str, sha: &str| {
        sqlx::query(
            "INSERT INTO public.crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status,
                                            jumlah_baru, s3_prefix, payload_sha256, pemicu)
             VALUES ($1, 'garda-crawler', $2, $3, '2031-03-10', now(), now(), 'FRESH', 5, 's3://b/raw/x/', $4, 'JADWAL')
             ON CONFLICT (run_id) DO UPDATE SET payload_sha256 = EXCLUDED.payload_sha256",
        )
        .bind(format!("uji-latih-{id}"))
        .bind(source)
        .bind(dataset)
        .bind(sha)
        .execute(&pool)
        .await
        .unwrap();
    };
    let due = async || has_new_prices(&pool, today, 5).await.unwrap();
    let train = async || {
        let runs = list_fresh_runs(&pool, PRICE_SOURCES, today, 5).await.unwrap();
        settle_runs(&pool, &runs).await.unwrap();
    };

    clear().await;
    crawl("harga-1", "SP2KP", "sp2kp_kemendag_harian", "a").await;
    let first = due().await;
    train().await;
    let unchanged = due().await;
    crawl("cuaca", "BMKG", "bmkg_prakiraan_cuaca", "c").await;
    crawl("pasar", "SP2KP", "sp2kp_harga_pasar_aceh", "p").await;
    let weather_only = due().await;
    crawl("harga-2", "PIHPS", "pihps_harga_pangan_harian", "b").await;
    let new_price = due().await;
    train().await;
    let trained_again = due().await;
    crawl("harga-1", "SP2KP", "sp2kp_kemendag_harian", "a2").await;
    let rewritten = due().await;
    clear().await;
    assert!(first && new_price && rewritten, "{first} {new_price} {rewritten}");
    assert!(!unchanged && !weather_only && !trained_again, "{unchanged} {weather_only} {trained_again}");
}

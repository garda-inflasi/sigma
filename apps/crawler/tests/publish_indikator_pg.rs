#![allow(clippy::expect_used)]
//! Indicators a BPS crawl publishes to `public.indikator_makro` / `public.katalog_indikator`, against real
//! PostgreSQL with migration 000149. Skipped unless `TEST_DATABASE_URL` is set; rewrites the `ntp` rows of `BPS` and
//! one `BPS_TABLES` series, so give it a throwaway database.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use crawler::adapters::bps::BPS_WEBAPI_BASE_URL;
use crawler::publish::publish_indicators;
use crawler_core::config::bps_table_catalog::BPS_70_TABLES;
use crawler_core::domain::{DataPoint, Frequency, TimeSeriesSpec};
use sqlx::PgPool;

const TABEL: &str = "bps_tbl_01_ihk_01_makanan";

fn bulan(m: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, 1).expect("tanggal")
}

fn ntp(region: &str, period: NaiveDate, value: f64) -> DataPoint {
    let series = TimeSeriesSpec {
        source_code: "BPS".into(),
        dataset_name: "bps_pertanian".into(),
        collection: "raw_bps_makro".into(),
        series_key: format!("ntp:{region}"),
        indicator: "nilai_tukar_petani".into(),
        unit: "indeks".into(),
        frequency: Frequency::Monthly,
        commodity_code: None,
        regency_code: Some(region.into()),
        source_url: String::new(),
        validation_status: String::new(),
    };
    let attrs = BTreeMap::from([
        ("var_id".to_string(), serde_json::json!("1741")),
        ("turvar".to_string(), serde_json::json!("6")),
        ("domain".to_string(), serde_json::json!("1100")),
    ]);
    // The key must never reach the table, whatever URL the adapter recorded.
    let url = format!("{BPS_WEBAPI_BASE_URL}/list/model/data/lang/ind/domain/1100/var/1741/th/126/key/RAHASIA");
    DataPoint::fresh(series, period, value, url, attrs)
}

fn tabel(month: u32, nama_bulan: &str, value: f64) -> DataPoint {
    let url = BPS_70_TABLES.iter().find(|s| s.dataset_name() == TABEL).map_or("", |s| s.url);
    let series = TimeSeriesSpec {
        source_code: "BPS_TABLES".into(),
        dataset_name: TABEL.into(),
        collection: "raw_bps_makro".into(),
        series_key: format!("sayur:{month}"),
        indicator: format!("sayur_{month}"),
        unit: String::new(),
        frequency: Frequency::Monthly,
        commodity_code: None,
        regency_code: Some("1171".into()),
        source_url: url.into(),
        validation_status: String::new(),
    };
    let attrs = BTreeMap::from([
        ("kolom".to_string(), serde_json::json!(format!("Sayur-sayuran > 2026 > {nama_bulan}"))),
        ("periode_label".to_string(), serde_json::json!(nama_bulan)),
    ]);
    DataPoint::fresh(series, bulan(month), value, url, attrs)
}

async fn bersihkan(pool: &PgPool) {
    sqlx::query("DELETE FROM public.indikator_makro WHERE (sumber = 'BPS' AND kunci = 'ntp') OR dataset = $1")
        .bind(TABEL)
        .execute(pool)
        .await
        .expect("bersih");
    sqlx::query("DELETE FROM public.katalog_indikator WHERE sumber = 'BPS_TABLES' AND dataset = $1")
        .bind(TABEL)
        .execute(pool)
        .await
        .expect("bersih katalog");
}

#[tokio::test]
async fn a_bps_crawl_publishes_its_indicators_once_and_without_the_api_key_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.expect("koneksi");
    bersihkan(&pool).await;

    let mut carried = ntp("11", bulan(9), 126.0);
    carried.is_carried_forward = true;
    let points = [carried, ntp("1100", bulan(10), 128.9), ntp("1100", bulan(11), 128.92), ntp("0000", bulan(11), 123.1)];
    assert_eq!(publish_indicators(&pool, "BPS", "uji-crawler:1", &points).await.expect("publish"), Some(3));
    // The same crawl again changes nothing; other sources publish nothing here.
    assert_eq!(publish_indicators(&pool, "BPS", "uji-crawler:2", &points).await.expect("ulang"), Some(0));
    assert_eq!(publish_indicators(&pool, "PIHPS", "uji-crawler:3", &points).await.expect("pihps"), None);

    let rows: Vec<(String, NaiveDate, f64, String, String)> = sqlx::query_as(
        "SELECT wilayah_kode::text, periode, nilai, url_sumber, run_id::text FROM public.indikator_makro
          WHERE sumber = 'BPS' AND kunci = 'ntp' ORDER BY periode, wilayah_kode",
    )
    .fetch_all(&pool)
    .await
    .expect("baca");
    let got: Vec<_> = rows.iter().map(|(w, p, n, _, r)| (w.as_str(), *p, *n, r.as_str())).collect();
    assert_eq!(
        got,
        [
            ("11", bulan(10), 128.9, "uji-crawler:1"),
            ("0000", bulan(11), 123.1, "uji-crawler:1"),
            ("11", bulan(11), 128.92, "uji-crawler:1"),
        ]
    );
    assert!(rows.iter().all(|(_, _, _, url, _)| !url.contains("/key/") && !url.contains("RAHASIA")), "{rows:?}");
    let katalog: (String, Option<String>, Option<String>, Option<String>, String) = sqlx::query_as(
        "SELECT nama, var_id::text, turvar::text, domain_bps::text, kategori::text FROM public.katalog_indikator
          WHERE sumber = 'BPS' AND kunci = 'ntp'",
    )
    .fetch_one(&pool)
    .await
    .expect("katalog");
    assert_eq!(
        katalog,
        (
            "Nilai Tukar Petani (NTP, 2018=100)".to_string(),
            Some("1741".to_string()),
            Some("6".to_string()),
            Some("1100".to_string()),
            "PERTANIAN".to_string()
        )
    );

    // A monthly web table keeps one key across its months.
    let tabel_rows = [tabel(10, "Oktober", 110.5), tabel(11, "November", 111.2)];
    assert_eq!(publish_indicators(&pool, "BPS_TABLES", "uji-crawler:4", &tabel_rows).await.expect("tabel"), Some(2));
    let kunci: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT DISTINCT m.kunci::text, k.kategori::text, k.url_tabel FROM public.indikator_makro m
           JOIN public.katalog_indikator k ON k.sumber = m.sumber AND k.kunci = m.kunci
          WHERE m.sumber = 'BPS_TABLES' AND m.dataset = $1",
    )
    .bind(TABEL)
    .fetch_all(&pool)
    .await
    .expect("kunci tabel");
    assert_eq!(kunci.len(), 1, "{kunci:?}");
    assert_eq!(kunci[0].0, "ihk_01_makanan:sayur_sayuran");
    assert_eq!(kunci[0].1, "INFLASI_HARGA");
    assert!(kunci[0].2.as_deref().is_some_and(|u| u.starts_with("https://") && !u.contains("/key/")), "{kunci:?}");

    bersihkan(&pool).await;
}

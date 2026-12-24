//! Storing an evaluation in PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use chrono::NaiveDate;
use ml::evaluasi_terbit::{Record, Row, store};
use serde_json::json;
use sqlx::PgPool;

const CODE: &str = "uji-evaluasi-simpan";

fn row(kode: Option<&str>, horizon: u32) -> Row {
    Row {
        komoditas_kode: kode.map(str::to_string),
        hari_besar: false,
        horizon,
        n_titik: 12,
        n_minggu: 4,
        ukuran: json!({ "rasio": 1.03 }),
    }
}

fn record(rows: Vec<Row>) -> Record {
    let day = |y| NaiveDate::from_ymd_opt(y, 1, 1).unwrap();
    Record {
        versi_kode: CODE.into(),
        konfigurasi: json!({ "window_days": 900 }),
        data_mulai: day(1998),
        uji_mulai: day(1999),
        uji_selesai: day(2000),
        kalender_versi: Some(1),
        kalender_hash: Some("abc".into()),
        jumlah_seri: 2,
        rincian: json!({}),
        durasi_ms: 5,
        rows,
    }
}

#[tokio::test]
async fn an_evaluation_is_stored_whole_or_not_at_all_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let clear = || {
        sqlx::query("DELETE FROM ml_evaluasi_model WHERE versi_kode = $1")
            .bind(CODE)
            .execute(&pool)
    };
    let count = || async {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT COUNT(DISTINCT e.id), COUNT(u.evaluasi_id) FROM ml_evaluasi_model e
               LEFT JOIN ml_evaluasi_model_ukuran u ON u.evaluasi_id = e.id WHERE e.versi_kode = $1",
        )
        .bind(CODE)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    clear().await.unwrap();
    store(&pool, &record(vec![row(None, 0), row(Some("CBM-KRT"), 7)]))
        .await
        .unwrap();
    assert_eq!(count().await, (1, 2));

    // The second row breaks the table's rules: its header goes too, and the earlier evaluation stays.
    assert!(
        store(&pool, &record(vec![row(None, 0), row(None, 9)]))
            .await
            .is_err()
    );
    // Without a single scored point there is nothing worth showing.
    assert!(store(&pool, &record(vec![])).await.is_err());
    let after = count().await;
    clear().await.unwrap();
    assert_eq!(after, (1, 2));
}

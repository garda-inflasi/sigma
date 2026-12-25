//! `/v1/inflasi` over HTTP and the hourly forecast behind it, against PostgreSQL.
//!
//! The database part needs `TEST_DATABASE_URL` with migrations up to 000157; it replaces every BPS inflation figure and
//! the SP2KP prices of the inflation cities, so give it a throwaway database.

#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::{Datelike, Months, NaiveDate, Utc};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use ingestion::jadwal_rilis::hari_ini_wib;
use kernel::Principal;
use pg_shared::{HargaEksternalRow, IndikatorMakroRow, upsert_harga_eksternal, upsert_indikator_makro};
use postgres_primary::{PgConfig, PgOps0510, PgWorkerOps, connect_pool};
use serde_json::Value;
use tower::ServiceExt;

const KOTA: [&str; 5] = ["1106", "1107", "1114", "1171", "1174"];

async fn get(app: &Router, izin: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::builder().uri("/v1/inflasi").body(Body::empty()).unwrap();
    if let Some(izin) = izin {
        req.extensions_mut().insert(Principal {
            user_id: uuid::Uuid::new_v4().to_string(),
            role: "MANAJER_DATA".into(),
            permissions: vec![izin.into()],
            session_id: Some("s-inflasi".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        });
    }
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let isi = to_bytes(resp.into_body(), 8 * 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&isi).unwrap_or(Value::Null))
}

fn router(live: G1LiveDeps) -> Router {
    build_live_router(AdminAccessConfig::default(), None, live, None, 1000).unwrap()
}

#[tokio::test]
async fn gate_refuses_before_any_read() {
    let app = router(G1LiveDeps::default());
    assert_eq!(get(&app, None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&app, Some("harga.lihat")).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        get(&app, Some("dashboard.eksekutif")).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

fn titik(kunci: &str, wilayah: &str, periode: NaiveDate, nilai: f64) -> IndikatorMakroRow {
    IndikatorMakroRow {
        dataset: "uji_inflasi".into(),
        kunci: kunci.into(),
        indikator: kunci.into(),
        wilayah_kode: wilayah.into(),
        periode,
        frekuensi: "BULANAN".into(),
        nilai,
        satuan: "persen".into(),
        url_sumber: "https://webapi.bps.go.id/uji".into(),
    }
}

#[tokio::test]
async fn forecast_stops_for_a_month_as_soon_as_bps_publishes_it_pg() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(&url))
        .await
        .expect("koneksi basis data uji");
    for sql in [
        "DELETE FROM prediksi_inflasi",
        "DELETE FROM indikator_makro WHERE sumber = 'BPS' AND (kunci LIKE 'inflasi%' OR kunci LIKE 'ihk%') AND kunci NOT LIKE '%:%'",
        "DELETE FROM harga_eksternal WHERE kabupaten_kode IN ('1106', '1107', '1114', '1171', '1174')
            AND sumber_id = (SELECT id FROM sumber_data WHERE kode = 'SRC-SP2KP')",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    let hari = hari_ini_wib(Utc::now());
    let bulan_ini = hari.with_day(1).unwrap();
    // 30 months of prices and inflation that follow each other, up to last month; this month has prices only.
    let (mut inflasi, mut harga) = (Vec::new(), Vec::new());
    for (i, kota) in KOTA.iter().enumerate() {
        let (mut tingkat, mut ihk) = (30_000.0_f64, 100.0_f64);
        for m in 0..=30u32 {
            let bulan = bulan_ini - Months::new(30 - m);
            let gerak = 0.04 * (f64::from((m * 7 + i as u32 * 3) % 9) - 4.0) / 4.0;
            tingkat *= gerak.exp();
            for h in bulan
                .iter_days()
                .take_while(|d| d.month() == bulan.month() && *d <= hari)
            {
                harga.push(HargaEksternalRow {
                    komoditas_kode: "BWM".into(),
                    kabupaten_kode: (*kota).into(),
                    tanggal: h,
                    harga: tingkat.round(),
                });
            }
            if m < 30 {
                let mtm = ((0.2 + 5.0 * gerak) * 100.0).round() / 100.0;
                ihk *= 1.0 + mtm / 100.0;
                inflasi.push(titik("inflasi_mtm_kota", kota, bulan, mtm));
                inflasi.push(titik("ihk_150", kota, bulan, (ihk * 100.0).round() / 100.0));
            }
        }
    }
    upsert_harga_eksternal(&pool, "SRC-SP2KP", &harga).await.unwrap();
    upsert_indikator_makro(&pool, "BPS", "uji-inflasi", &inflasi, &[])
        .await
        .unwrap();

    let worker = PgWorkerOps::new(pool.clone());
    let jalan = async || {
        worker
            .run_inflasi_prediksi(98_765_157)
            .await
            .unwrap()
            .expect("lock is free")
    };
    let hasil = jalan().await;
    assert_eq!(hasil["diprediksi"], serde_json::json!([bulan_ini]), "{hasil}");
    assert_eq!(hasil["baris"], 6, "five cities and the province");
    assert_eq!(jalan().await["baris"], 6);
    let baris: i64 = sqlx::query_scalar("SELECT count(*) FROM prediksi_inflasi")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(baris, 6, "a second run on the same day replaces the forecast");

    let app = router(G1LiveDeps {
        ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
        ..G1LiveDeps::default()
    });
    let (status, isi) = get(&app, Some("dashboard.eksekutif")).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let data = &isi["data"];
    assert_eq!(data["rilis"]["periode_berikutnya"], bulan_ini.to_string());
    assert_eq!(data["prediksi"].as_array().unwrap().len(), 6);
    let p = data["prediksi"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["wilayah_kode"] == "1171")
        .unwrap();
    assert_eq!(p["periode"], bulan_ini.to_string());
    assert!(p["yoy"].is_number() && p["ytd"].is_number(), "{p}");
    assert!(
        p["akurasi"]["galat"].as_f64() < p["akurasi"]["galat_dasar"].as_f64(),
        "{p}"
    );
    assert_eq!(p["faktor"][0]["komoditas_kode"], "BWM");
    let kota = data["wilayah"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["kode"] == "1171")
        .unwrap();
    assert_eq!(kota["bulanan"].as_array().unwrap().len(), 30);
    assert_eq!(kota["bulanan"][29]["yoy"]["metode"], "RASIO_IHK");

    // BPS publishes this month: the forecast becomes history and is not made again.
    let rilis: Vec<_> = KOTA
        .iter()
        .map(|k| titik("inflasi_mtm_kota", k, bulan_ini, 0.33))
        .collect();
    upsert_indikator_makro(&pool, "BPS", "uji-inflasi", &rilis, &[])
        .await
        .unwrap();
    assert_eq!(jalan().await["diprediksi"], serde_json::json!([]));
    let (_, isi) = get(&app, Some("dashboard.eksekutif")).await;
    let sisa: Vec<&str> = isi["data"]["prediksi"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["wilayah_kode"].as_str())
        .collect();
    assert_eq!(sisa, ["11"], "the province has a release of its own");
    let riwayat = isi["data"]["riwayat_prediksi"].as_array().unwrap();
    assert_eq!(riwayat.len(), 5);
    assert!(riwayat.iter().all(|r| r["aktual"] == 0.33), "{riwayat:?}");
}

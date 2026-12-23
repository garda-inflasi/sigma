//! `/v1/harga/hnt` over HTTP: the permission gate, refused requests, and against PostgreSQL the official averages, a
//! survey, the newest forecast, inflation and the budget ratios of one commodity in one answer.
//!
//! The database part needs `TEST_DATABASE_URL` with migrations up to 000151; give it a throwaway database.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::{Duration, Utc};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use ingestion::jadwal_rilis::hari_ini_wib;
use kernel::Principal;
use pg_shared::{HargaRataRow, IndikatorMakroRow, upsert_harga_rata_wilayah, upsert_indikator_makro};
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::Value;
use tower::ServiceExt;

async fn get(app: &Router, alamat: &str, izin: Option<&str>) -> (StatusCode, Value) {
    let mut req = Request::builder().uri(alamat).body(Body::empty()).unwrap();
    if let Some(izin) = izin {
        req.extensions_mut().insert(Principal {
            user_id: uuid::Uuid::new_v4().to_string(),
            role: "MANAJER_DATA".into(),
            permissions: vec![izin.into()],
            session_id: Some("s-hnt".into()),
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
async fn gate_and_bad_requests_are_refused_before_any_read() {
    let app = router(G1LiveDeps::default());
    assert_eq!(get(&app, "/v1/harga/hnt", None).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(get(&app, "/v1/harga/hnt", Some("sumber.lihat")).await.0, StatusCode::FORBIDDEN);
    for q in ["wilayah=0000", "wilayah=aceh", "hari=0", "hari=9999", "komoditas=%27%3B--"] {
        let (status, isi) = get(&app, &format!("/v1/harga/hnt?{q}"), Some("harga.lihat")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{q}: {isi}");
    }
    assert_eq!(get(&app, "/v1/harga/hnt", Some("harga.lihat")).await.0, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn one_answer_holds_prices_inflation_and_budget_pg() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(&url)).await.expect("koneksi basis data uji");
    let hari = hari_ini_wib(Utc::now());
    let bersih = || async {
        for sql in [
            "DELETE FROM harga_rata_wilayah WHERE sumber = 'UJIHNT'",
            "DELETE FROM indikator_makro WHERE sumber = 'DJPK' AND kunci = 'apbd_serapan_belanja' AND url_sumber LIKE '%uji-hnt%'",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
    };
    bersih().await;
    let rata = |wilayah: &str, mundur: i64, harga: f64| HargaRataRow {
        kode_produk: "uji-1".into(),
        nama_produk: "Produk uji".into(),
        komoditas_kode: None,
        wilayah_kode: wilayah.into(),
        tanggal: hari - Duration::days(mundur),
        harga,
        satuan: "kg".into(),
    };
    let baris = [rata("0000", 40, 1.0), rata("0000", 10, 10_000.0), rata("0000", 1, 11_000.0), rata("11", 1, 12_000.0), rata("12", 1, 9_000.0)];
    upsert_harga_rata_wilayah(&pool, "UJIHNT", &baris).await.unwrap();
    let fiskal = IndikatorMakroRow {
        dataset: "apbd_pemda".into(),
        kunci: "apbd_serapan_belanja".into(),
        indikator: "serapan".into(),
        wilayah_kode: "11".into(),
        periode: hari - Duration::days(1),
        frekuensi: "BULANAN".into(),
        nilai: 61.234,
        satuan: "persen".into(),
        url_sumber: "https://djpk.kemenkeu.go.id/portal/data/apbd?uji-hnt".into(),
    };
    upsert_indikator_makro(&pool, "DJPK", "uji-hnt", &[fiskal], &[]).await.unwrap();

    let app = router(G1LiveDeps { ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))), ..G1LiveDeps::default() });
    let (status, isi) = get(&app, "/v1/harga/hnt", Some("harga.lihat")).await;
    bersih().await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let data = &isi["data"];
    let produk = data["komoditas"].as_array().unwrap().iter().find(|k| k["nama"] == "Produk uji").expect("produk uji");
    assert_eq!(produk["satuan"], "kg");
    let seri = produk["seri"].as_array().unwrap();
    assert_eq!(seri.len(), 2, "Aceh and the nation, not another province: {produk}");
    assert_eq!((&seri[0]["jenis"], &seri[0]["perubahan_pct"]), (&"HNT".into(), &10.0.into()));
    assert_eq!(seri[0]["titik"].as_array().unwrap().len(), 2, "the window is one month");
    assert_eq!(seri[1]["jenis"], "RATA_PROVINSI");
    // A copied database may already hold today's official price.
    assert!(data["hnt_terakhir"].as_str() >= Some((hari - Duration::days(1)).to_string().as_str()), "{}", data["hnt_terakhir"]);
    assert!(data["fiskal"].as_array().unwrap().iter().any(|f| f["nilai"] == 61.23 && f["wilayah_kode"] == "11"), "{data}");
    assert!(data["inflasi"]["bps"].is_array());
}

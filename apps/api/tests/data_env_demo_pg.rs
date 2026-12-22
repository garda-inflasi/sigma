//! Data environment of the executive summary and the spatial balance reads over HTTP against PostgreSQL: seed rows
//! (`sumber = 'DEMO'`) never reach a production read, while staging still shows them, labelled. Needs
//! `TEST_DATABASE_URL` with migrations up to 000146. Writes its own rows and removes them; it lives in its own test
//! binary because it makes a seed balance the newest one for a moment, which other spatial tests would see.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::{Months, NaiveDate};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use postgres_primary::{PgConfig, PgG1Repo, PgOps1116, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

/// No regency has this code: inflation and food balance carry no foreign key on the region.
const WIL: &str = "1198";
const IZIN: &[&str] = &["spasial.lihat", "dashboard.eksekutif", "fiskal.lihat"];

struct Uji {
    app: Router,
    pool: PgPool,
    pengguna: String,
}

impl Uji {
    async fn siapkan() -> Option<Self> {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("SKIP: TEST_DATABASE_URL not set");
            return None;
        };
        let pool = connect_pool(&PgConfig::new(&url))
            .await
            .expect("koneksi basis data uji");
        let pengguna = sqlx::query_scalar("SELECT id::text FROM pengguna ORDER BY id LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        let deps = G1LiveDeps {
            pg: Some(Arc::new(PgG1Repo::new(pool.clone()))),
            ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
            ..G1LiveDeps::default()
        };
        let app = build_live_router(AdminAccessConfig::default(), None, deps, None, 1000).unwrap();
        Some(Self { app, pool, pengguna })
    }

    /// GET in the data environment `env`; `None` sends no header, which means production.
    async fn ambil(&self, alamat: &str, env: Option<&str>) -> Value {
        let mut req = Request::builder().uri(alamat);
        if let Some(env) = env {
            req = req.header("x-garda-data-env", env);
        }
        let mut req = req.body(Body::empty()).unwrap();
        req.extensions_mut().insert(Principal {
            user_id: self.pengguna.clone(),
            role: "ADMIN_SISTEM".into(),
            permissions: IZIN.iter().map(|s| (*s).to_string()).collect(),
            session_id: Some("s-data-env".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: chrono::Utc::now(),
        });
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let isi = to_bytes(resp.into_body(), 32 * 1024 * 1024).await.unwrap();
        let isi: Value = serde_json::from_slice(&isi).unwrap_or_default();
        assert_eq!(status, StatusCode::OK, "{alamat} ({env:?}): {isi}");
        isi
    }

    async fn bersihkan(&self, kom: &str, periode: &[NaiveDate]) {
        sqlx::query("DELETE FROM neraca_wilayah WHERE komoditas_kode = $1 AND periode = ANY($2)")
            .bind(kom)
            .bind(periode)
            .execute(&self.pool)
            .await
            .unwrap();
        for tabel in ["inflasi_bulanan", "neraca_pangan"] {
            sqlx::query(&format!("DELETE FROM {tabel} WHERE wilayah_kode = $1"))
                .bind(WIL)
                .execute(&self.pool)
                .await
                .unwrap();
        }
    }
}

fn tanggal(p: NaiveDate) -> Value {
    json!(p.format("%Y-%m-%d").to_string())
}

#[tokio::test]
async fn prod_tidak_membaca_baris_demo_sedangkan_staging_tetap() {
    let Some(u) = Uji::siapkan().await else { return };
    // A commodity of the master and the month after the newest balance, so the seed rows are the newest ones.
    let kom: String = sqlx::query_scalar("SELECT kode FROM komoditas ORDER BY pilot DESC, kode LIMIT 1")
        .fetch_one(&u.pool)
        .await
        .unwrap();
    let demo: NaiveDate = sqlx::query_scalar(
        "SELECT (date_trunc('month', COALESCE(MAX(periode), date '2026-01-01')) + interval '1 month')::date
           FROM neraca_wilayah",
    )
    .fetch_one(&u.pool)
    .await
    .unwrap();
    let resmi = demo - Months::new(1);
    u.bersihkan(&kom, &[resmi, demo]).await;

    // An official balance one month older than the seed one.
    for (kab, periode, ton, sumber) in [
        ("1171", resmi, -120.0, "BAPANAS"),
        ("1106", resmi, 300.0, "BAPANAS"),
        ("1171", demo, -999.0, "DEMO"),
        ("1106", demo, 999.0, "DEMO"),
    ] {
        sqlx::query(
            "INSERT INTO neraca_wilayah (komoditas_kode, kabupaten_kode, periode, surplus_defisit_ton, delta_harga_pct, sumber)
             VALUES ($1, $2, $3, $4, 2, $5)",
        )
        .bind(&kom)
        .bind(kab)
        .bind(periode)
        .bind(ton)
        .bind(sumber)
        .execute(&u.pool)
        .await
        .unwrap();
    }
    // Only seed figures for the executive region.
    sqlx::query(
        "INSERT INTO inflasi_bulanan (wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, sumber)
         VALUES ($1, $2, 109.5, 0.4, 2.9, 2.5, 'DEMO')",
    )
    .bind(WIL)
    .bind(demo)
    .execute(&u.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO neraca_pangan (komoditas_kode, wilayah_kode, periode, produksi_ton, konsumsi_ton, sumber)
         VALUES ($1, $2, $3, 50, 40, 'DEMO')",
    )
    .bind(&kom)
    .bind(WIL)
    .bind(demo)
    .execute(&u.pool)
    .await
    .unwrap();

    let neraca = format!("/v1/spasial/neraca?komoditas={kom}");
    let pemerataan = format!("/v1/spasial/pemerataan-inflasi?komoditas={kom}");
    let eksekutif = format!("/v1/dashboard/eksekutif?wilayah={WIL}");

    // Production, asked for or by default: the official period, and nothing computed from seed rows.
    for env in [Some("prod"), None] {
        let isi = u.ambil(&neraca, env).await;
        let baris = isi["data"].as_array().unwrap();
        assert_eq!(baris.len(), 2, "{env:?}: {isi}");
        assert!(
            baris
                .iter()
                .all(|b| b["periode"] == tanggal(resmi) && b["sumber"] == "BAPANAS"),
            "{isi}"
        );

        let isi = u.ambil(&pemerataan, env).await;
        assert_eq!(isi["data"]["periode"], tanggal(resmi), "{env:?}");
        assert!(!isi.to_string().contains("bersumber DEMO"), "{isi}");

        let isi = u.ambil(&eksekutif, env).await;
        let d = &isi["data"];
        assert_eq!(d["demo"], json!(false), "{env:?}: {d}");
        assert_eq!((&d["inflasi"], &d["neraca"]), (&Value::Null, &Value::Null), "{d}");
        assert!(d["fiskal"].is_null() || d["fiskal"]["sumber"] != "DEMO", "{d}");
        assert!(!isi.to_string().contains("bersumber DEMO"), "{isi}");
    }

    // Staging keeps today's behaviour: the newest balance is the seed one, and it says so.
    let isi = u.ambil(&neraca, Some("staging")).await;
    let baris = isi["data"].as_array().unwrap();
    assert!(
        !baris.is_empty()
            && baris
                .iter()
                .all(|b| b["periode"] == tanggal(demo) && b["sumber"] == "DEMO"),
        "{isi}"
    );
    let isi = u.ambil(&pemerataan, Some("staging")).await;
    assert_eq!(isi["data"]["periode"], tanggal(demo));
    assert!(isi.to_string().contains("bersumber DEMO"), "{isi}");
    let isi = u.ambil(&eksekutif, Some("staging")).await;
    let d = &isi["data"];
    assert_eq!(
        (&d["demo"], &d["inflasi"]["sumber"], &d["neraca"]["sumber"]),
        (&json!(true), &json!("DEMO"), &json!("DEMO")),
        "{d}"
    );
    assert!(isi.to_string().contains("bersumber DEMO"), "{isi}");

    u.bersihkan(&kom, &[resmi, demo]).await;
}

//! `GET /v1/prediksi/evaluasi`: permissions and routing always; stored and realised accuracy against PostgreSQL when
//! `TEST_DATABASE_URL` is set.
#![allow(deprecated, clippy::expect_used, clippy::unwrap_used)]

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use postgres_primary::PgOps1116;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const URI: &str = "/v1/prediksi/evaluasi";
const CODE: &str = "uji-evaluasi-api";

async fn kirim(app: &Router, method: &str, uri: &str, permissions: &[&str]) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(kernel::Principal {
        user_id: uuid::Uuid::nil().to_string(),
        role: "STRATEGIS_BI".into(),
        permissions: permissions.iter().map(|p| (*p).to_string()).collect(),
        session_id: Some("s-evaluasi".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    });
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1 << 22).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn reading_needs_prediksi_lihat_and_evaluating_still_needs_model_kelola() {
    let app = api::build_merged_router(AdminAccessConfig::default(), None).unwrap();
    assert_eq!(
        kirim(&app, "GET", URI, &["harga.lihat"]).await.0,
        StatusCode::FORBIDDEN
    );
    // Allowed, but this router has no database.
    assert_eq!(
        kirim(&app, "GET", URI, &["prediksi.lihat"]).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(
        kirim(&app, "POST", URI, &["prediksi.lihat"]).await.0,
        StatusCode::FORBIDDEN
    );

    let doc = http_api::build_api_openapi();
    assert_eq!(doc["paths"][URI]["get"]["x-permission"], "prediksi.lihat");
    assert_eq!(doc["paths"][URI]["post"]["x-permission"], "model.kelola");
}

struct Uji {
    pool: PgPool,
    app: Router,
}

impl Uji {
    async fn sql(&self, sql: &str) {
        sqlx::raw_sql(sql)
            .execute(&self.pool)
            .await
            .unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    async fn bersihkan(&self) {
        self.sql(&format!(
            "DELETE FROM ml_evaluasi_model WHERE versi_kode = '{CODE}';
             DELETE FROM ml_predictions WHERE cycle_id LIKE 'UJIEV-%';
             DELETE FROM ml_training_cycles WHERE cycle_id LIKE 'UJIEV-%';
             DELETE FROM harga_eksternal WHERE tanggal BETWEEN '2025-03-01' AND '2025-03-31'"
        ))
        .await;
    }

    async fn data(&self, uri: &str) -> Value {
        let (status, body) = kirim(&self.app, "GET", uri, &["prediksi.lihat"]).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body["data"].clone()
    }

    /// One forecast of chilli in Banda Aceh from 40,000 on 3 March 2025, published at `dibuat` (WIB).
    async fn prediksi(&self, id: &str, dibuat: &str, periode: &str, yhat: f64, sintetis: bool) {
        self.sql(&format!(
            "INSERT INTO ml_training_cycles (cycle_id, cycle_timestamp, data_cutoff, status, versi_kode)
             VALUES ('UJIEV-{id}', '{dibuat}+07', '2025-03-03', 'BERHASIL', 'uji');
             INSERT INTO ml_forecast_series (cycle_id, kode_bps, komoditas_kode, harga_terakhir, tanggal_terakhir,
                                             model_nama)
             VALUES ('UJIEV-{id}', '1171', 'CBM-KRT', 40000, '2025-03-03', 'gabungan_model');
             INSERT INTO ml_predictions (cycle_id, kode_bps, komoditas_kode, periode, horizon_hari, task_type, yhat,
                                         yhat_lower, yhat_upper, model_family, model_version, created_at, is_synthetic)
             VALUES ('UJIEV-{id}', '1171', 'CBM-KRT', '{periode}', 7, 'FORECAST', {yhat}, {yhat} * 0.9, {yhat} * 1.1,
                     'gabungan_model', 'uji', '{dibuat}+07', {sintetis})"
        ))
        .await;
    }

    async fn harga(&self, sumber: &str, tanggal: &str, harga: i32) {
        self.sql(&format!(
            "INSERT INTO harga_eksternal (sumber_id, komoditas_kode, kabupaten_kode, tanggal, harga, satuan)
             SELECT id, 'CBM-KRT', '1171', '{tanggal}', {harga}, 'kg' FROM sumber_data WHERE kode = '{sumber}'"
        ))
        .await;
    }
}

#[tokio::test]
async fn stored_and_realised_accuracy_stay_apart_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let deps = G1LiveDeps {
        ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
        ..G1LiveDeps::default()
    };
    let app = api::build_live_router(AdminAccessConfig::default(), None, deps, None, 100).unwrap();
    let uji = Uji { pool, app };
    uji.bersihkan().await;

    // Nothing yet: an answer with a reason, not the forecast of a commodity called "evaluasi". A copy of a used
    // database may already have both.
    let (stored, forecasts): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM ml_evaluasi_model), EXISTS (SELECT 1 FROM ml_predictions)",
    )
    .fetch_one(&uji.pool)
    .await
    .unwrap();
    let kosong = uji.data(URI).await;
    for (part, used) in [("uji_mundur", stored), ("realisasi", forecasts)] {
        if !used {
            assert_eq!(kosong[part]["tersedia"], false);
            assert!(kosong[part]["alasan"].is_string());
        }
    }

    uji.sql(&format!(
        "WITH e AS (
             INSERT INTO ml_evaluasi_model (dibuat_pada, versi_kode, konfigurasi, data_mulai, uji_mulai, uji_selesai,
                                            jumlah_seri, jumlah_titik, durasi_ms)
             VALUES ('2100-01-01', '{CODE}', '{{}}', '2024-01-01', '2024-12-01', '2025-12-01', 3, 30, 1),
                    ('2099-01-01', '{CODE}', '{{}}', '2024-01-01', '2024-12-01', '2025-12-01', 9, 90, 1)
             RETURNING id, jumlah_seri)
         INSERT INTO ml_evaluasi_model_ukuran
         SELECT id, k, 'SEMUA', h, 10, 5, jsonb_build_object('rasio', jumlah_seri)
           FROM e, unnest(ARRAY['', 'CBM-KRT', 'MYK-KMS']) k, unnest(ARRAY[7, 0]) h"
    ))
    .await;
    // Counts: the later of two cycles before the target day. Not: made on the target day, synthetic, or without the
    // horizon between its last price and its target (cycles of November 2026 stored the day of the cycle).
    uji.prediksi("a", "2025-03-04 08:00", "2025-03-10", 50000.0, false)
        .await;
    uji.prediksi("b", "2025-03-09 23:30", "2025-03-10", 44000.0, false)
        .await;
    uji.prediksi("c", "2025-03-10 00:10", "2025-03-10", 90000.0, false)
        .await;
    uji.prediksi("d", "2025-03-09 23:45", "2025-03-10", 90000.0, true)
        .await;
    uji.prediksi("e", "2025-03-04 09:00", "2025-03-05", 90000.0, false)
        .await;
    // The forecast starts from SP2KP's price; PIHPS has another level and must not be the truth.
    for (sumber, tanggal, harga) in [
        ("SRC-SP2KP", "2025-03-03", 40000),
        ("SRC-BI", "2025-03-03", 47000),
        ("SRC-SP2KP", "2025-03-05", 41000),
        ("SRC-BI", "2025-03-10", 60000),
    ] {
        uji.harga(sumber, tanggal, harga).await;
    }

    let tanpa_harga = uji.data(&format!("{URI}?komoditas=CBM-KRT")).await;
    uji.harga("SRC-SP2KP", "2025-03-10", 40000).await;
    let semua = uji.data(URI).await;
    let cabai = uji.data(&format!("{URI}?komoditas=CBM-KRT")).await;
    let lain = uji.data(&format!("{URI}?komoditas=GLA")).await;
    let (tak_sah, _) = kirim(
        &uji.app,
        "GET",
        &format!("{URI}?komoditas=%27%3B"),
        &["prediksi.lihat"],
    )
    .await;
    uji.bersihkan().await;

    // The newest evaluation, by scope.
    let m = &semua["uji_mundur"];
    assert_eq!(
        (&m["tersedia"], &m["jumlah_seri"], &m["versi_kode"]),
        (&json!(true), &json!(3), &json!(CODE))
    );
    let horizon: Vec<&Value> = m["ukuran"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| &u["horizon_hari"])
        .collect();
    assert_eq!(horizon, [&json!(0), &json!(7)]);
    assert!(
        semua["komoditas_tersedia"].as_array().unwrap().contains(&json!({
            "kode": "MYK-KMS", "nama": "Minyak goreng kemasan"
        })),
        "{semua}"
    );
    assert_eq!(lain["uji_mundur"]["tersedia"], false);
    assert_eq!(lain["realisasi"]["tersedia"], false);

    let r = &tanpa_harga["realisasi"];
    assert_eq!(
        (
            &r["tersedia"],
            &r["jumlah_jatuh_tempo"],
            &r["tanpa_harga_pembanding"]
        ),
        (&json!(false), &json!(1), &json!(1))
    );

    let r = &cabai["realisasi"];
    assert_eq!(
        (&r["tersedia"], &r["jumlah_titik"], &r["data_sedikit"]),
        (&json!(true), &json!(1), &json!(true))
    );
    let u = &r["ukuran"][0];
    assert_eq!(u["horizon_hari"], 7);
    assert_eq!(u["ukuran"]["model"]["mape"], 10.0, "siklus b terhadap SP2KP: {r}");
    assert_eq!(u["ukuran"]["model"]["mae_rp"], 4000.0);
    assert_eq!(u["ukuran"]["harga_terakhir"]["mape"], 0.0);
    assert!(u["ukuran"]["rasio"].is_null(), "penyebut 0");
    assert!(tak_sah.is_client_error(), "{tak_sah}");
}

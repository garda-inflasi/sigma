//! `/v1/prediksi*` freshness against PostgreSQL: the newest data wins over a stale seed model, every projection says
//! how old its data is, projected days start the day after the last observation, and the model, observed series and
//! evidence cards of an ML cycle reach both the registry path and the `ml` block. Skipped unless `TEST_DATABASE_URL`
//! is set.
#![allow(deprecated)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use chrono::{NaiveDate, TimeDelta, Utc};
use http::{Request, StatusCode};
use http_api::G1LiveDeps;
use postgres_primary::{PgConfig, PgOps1116, PgSecondaryOps, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use tower::ServiceExt;
use uuid::Uuid;

/// Newer than any real or other test cycle, so that it is the published one while the test runs.
const CYCLE: &str = "C21000101T00Z";
const KOM: &str = "UJI-SEGAR";
/// Has the cycle and a seed model.
const KAB: &str = "1171";
/// Has only the seed model.
const KAB_DEMO: &str = "1101";
const DEMO_CUTOFF: &str = "2026-11-09";

fn hari_ini() -> NaiveDate {
    (Utc::now() + TimeDelta::hours(7)).date_naive()
}

struct Uji {
    pool: PgPool,
    app: axum::Router,
    user: Uuid,
}

impl Uji {
    async fn kirim(&self, method: &str, uri: &str, env: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("x-garda-data-env", env)
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        req.extensions_mut().insert(kernel::Principal {
            user_id: self.user.to_string(),
            role: "ADMIN_SISTEM".into(),
            permissions: ["prediksi.lihat", "model.kelola", "sumber.lihat", "ews.lihat"]
                .map(String::from)
                .to_vec(),
            session_id: Some("s-kesegaran".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        });
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1 << 23).await.unwrap();
        let isi = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        (status, isi)
    }

    async fn ambil(&self, uri: &str, env: &str) -> Value {
        let (status, body) = self.kirim("GET", uri, env, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body
    }

    async fn sql(&self, sql: &str) {
        sqlx::query(sql).execute(&self.pool).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    async fn bersihkan(&self) {
        for tabel in ["model_promosi", "prediksi_harga", "model_registry"] {
            self.sql(&format!("DELETE FROM {tabel} WHERE komoditas_kode = '{KOM}'")).await;
        }
        for tabel in ["ml_predictions", "ml_forecast_series", "ml_xai_explanations", "ml_training_cycles"] {
            self.sql(&format!("DELETE FROM {tabel} WHERE cycle_id = '{CYCLE}'")).await;
        }
        self.sql(&format!("DELETE FROM komoditas WHERE kode = '{KOM}'")).await;
    }

    /// A seed production model whose projections were made from data of 9 November, in both regencies.
    async fn demo(&self) {
        self.sql(&format!(
            "INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari)
             SELECT '{KOM}', 'Komoditas uji kesegaran', satuan, kategori, 40000, 7 FROM komoditas LIMIT 1"
        ))
        .await;
        self.sql(&format!(
            "WITH m AS (
                 INSERT INTO model_registry (kode, komoditas_kode, nama, versi, mape, status, dilatih_pada, sumber)
                 VALUES ('MDL-{KOM}-demo', '{KOM}', 'Ensemble demo', 'demo-1', 5.0, 'PRODUKSI', '2026-11-02', 'DEMO')
                 RETURNING id)
             INSERT INTO prediksi_harga (komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari, nilai, bawah, atas,
                                         harga_dasar, model_id, model_versi, faktor, sumber)
             SELECT '{KOM}', k, DATE '{DEMO_CUTOFF}' + h, h, 40400, 39000, 41000, 40000, m.id, 'demo-1',
                    '[{{\"nama\": \"Tren harga\", \"kontribusi\": 1.0, \"detail\": \"contoh\"}}]', 'DEMO'
               FROM m, unnest(ARRAY['{KAB}', '{KAB_DEMO}']) k, unnest(ARRAY[7, 14, 30]) h"
        ))
        .await;
    }

    /// A finished cycle with a daily path from the day after `cutoff` and the columns of migration 000147.
    async fn siklus(&self, cutoff: NaiveDate) {
        self.sql(&format!(
            "INSERT INTO ml_training_cycles (cycle_id, cycle_timestamp, data_cutoff, duration_ms, status, versi_kode)
             VALUES ('{CYCLE}', '2100-01-01T00:00:00Z', '{cutoff}', 900, 'BERHASIL', '0.3.0')"
        ))
        .await;
        self.sql(&format!(
            "INSERT INTO ml_predictions (cycle_id, kode_bps, komoditas_kode, periode, horizon_hari, task_type, yhat,
                                         yhat_lower, yhat_upper, model_family, model_version)
             SELECT '{CYCLE}', '{KAB}', '{KOM}', DATE '{cutoff}' + h, h, 'FORECAST', 50000 + 100 * h,
                    49000 + 100 * h, 51000 + 100 * h, 'holt_winters', '0.3.0'
               FROM generate_series(1, 30) h"
        ))
        .await;
        let model = json!({
            "nama": "Holt-Winters", "family": "holt_winters", "versi": "0.3.0", "mape_pct": 2.75, "mae_idr": 900.0,
            "rmse_idr": 1100.0, "r2": 0.8, "horizon_hari": 14, "dilatih_pada": "2100-01-01T00:00:00Z",
            "cutoff_data": cutoff, "jumlah_sampel_crawler": 80, "jumlah_sampel_lapangan": 10,
            "bobot_ensemble": { "holt_winters": 1.0 }, "proporsi_sumber": { "crawler": 0.89, "lapangan": 0.11 },
            "kandidat": [
                { "family": "holt_winters", "nama": "Holt-Winters", "mape_pct": 2.75, "n_fold": 5, "menang": true },
                { "family": "naive", "nama": "Baseline naif", "mape_pct": 4.1, "n_fold": 5, "menang": false },
            ],
            "metode_seleksi": "walk-forward backtest",
        });
        let seri = json!({
            "crawler": [
                { "tanggal": cutoff - TimeDelta::days(1), "nilai": 49_800, "sumber": "PIHPS" },
                { "tanggal": cutoff, "nilai": 50_000, "sumber": "PIHPS" },
            ],
            "lapangan": [{ "tanggal": cutoff - TimeDelta::days(2), "nilai": 49_500, "n": 3 }],
        });
        let kartu = json!([
            { "kelompok": "LAPANGAN", "judul": "Harga lapangan turun", "arah": "TURUN", "kontribusi_pct": -0.4,
              "kontribusi_rp": -200, "skor": 0.2, "sumber_bukti": ["Lapangan"], "ringkasan": "3 entri tervalidasi",
              "bukti": { "n": 3 } },
            { "kelompok": "CUACA", "judul": "Hujan lebat di sentra", "arah": "NAIK", "kontribusi_pct": 1.8,
              "kontribusi_rp": 900, "skor": 0.7, "sumber_bukti": ["BMKG", "OPEN_METEO"],
              "ringkasan": "Curah hujan 120 mm", "bukti": { "curah_hujan_mm": 120 } },
        ]);
        sqlx::query(
            "INSERT INTO ml_forecast_series (cycle_id, kode_bps, komoditas_kode, harga_terakhir, tanggal_terakhir,
                    satuan, model_nama, mape, rmse, mape_baseline, riwayat, model_terpilih, seri_sumber,
                    kartu_kendala, peringatan, cutoff_data)
             VALUES ($1, $2, $3, 50000, $4, 'Rp/kg', 'holt_winters', 2.75, 1100, 4.1,
                     '[{\"tanggal\": \"2026-01-01\", \"harga\": 49000}]', $5, $6, $7, '[]', $4)",
        )
        .bind(CYCLE)
        .bind(KAB)
        .bind(KOM)
        .bind(cutoff)
        .bind(model)
        .bind(seri)
        .bind(kartu)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// Move the whole cycle to another last observation, as a cycle trained on older data would be.
    async fn geser_cutoff(&self, cutoff: NaiveDate) {
        self.sql(&format!(
            "UPDATE ml_forecast_series SET cutoff_data = '{cutoff}', tanggal_terakhir = '{cutoff}' WHERE cycle_id = '{CYCLE}'"
        ))
        .await;
        self.sql(&format!(
            "UPDATE ml_predictions SET periode = DATE '{cutoff}' + horizon_hari WHERE cycle_id = '{CYCLE}'"
        ))
        .await;
    }

    /// What the worker writes into the registry for every successful cycle: a candidate with its projections.
    async fn kandidat_siklus(&self, cutoff: NaiveDate) -> String {
        let id: i64 = sqlx::query_scalar(&format!(
            "INSERT INTO model_registry (kode, komoditas_kode, nama, versi, mape, status, dilatih_pada, algorithm,
                                         metrics, sumber)
             VALUES ('ML-{CYCLE}-{KOM}', '{KOM}', 'Siklus ML · Holt-Winters', 'ml-{CYCLE}', 2.75, 'KANDIDAT', NOW(),
                     'holt_winters',
                     jsonb_build_object('sumber', 'SIKLUS_ML', 'cycle_id', '{CYCLE}', 'cutoff_data', '{cutoff}',
                         'seri', jsonb_build_object('{KAB}', jsonb_build_object('sumber_harga', 'FUSI',
                             'family', 'holt_winters', 'mape', 2.75))),
                     'MODEL')
             RETURNING id"
        ))
        .fetch_one(&self.pool)
        .await
        .unwrap();
        self.sql(&format!(
            "INSERT INTO prediksi_harga (komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari, nilai, bawah, atas,
                                         harga_dasar, model_id, model_versi, faktor, sumber)
             SELECT '{KOM}', '{KAB}', DATE '{cutoff}' + h, h, 50000 + 100 * h, 49000 + 100 * h, 51000 + 100 * h,
                    50000, {id}, 'ml-{CYCLE}', s.kartu_kendala, 'MODEL'
               FROM generate_series(1, 30) h, ml_forecast_series s
              WHERE s.cycle_id = '{CYCLE}' AND s.kode_bps = '{KAB}' AND s.komoditas_kode = '{KOM}'"
        ))
        .await;
        id.to_string()
    }
}

fn kode_peringatan(v: &Value) -> Vec<String> {
    v["peringatan"].as_array().unwrap().iter().map(|p| p["kode"].as_str().unwrap().to_string()).collect()
}

#[tokio::test]
async fn the_newest_projection_wins_and_says_how_old_its_data_is_pg() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let user = sqlx::query_scalar(
        "SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' AND status = 'AKTIF' ORDER BY dibuat_pada LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("an active administrator");
    let app = api::build_live_router(
        http_admin::AdminAccessConfig::default(),
        None,
        G1LiveDeps {
            ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
            secondary: Some(Arc::new(PgSecondaryOps::new(pool.clone()))),
            ..G1LiveDeps::default()
        },
        None,
        100,
    )
    .unwrap();
    let u = Uji { pool, app, user };
    u.bersihkan().await;
    u.demo().await;
    let cutoff = hari_ini() - TimeDelta::days(1);
    u.siklus(cutoff).await;
    let detail = format!("/v1/prediksi/{KOM}?kabupaten={KAB}&horizon=14");

    // Staging: the fresh cycle beats the stale seed model of the same regency.
    let d = &u.ambil(&detail, "staging").await["data"];
    assert_eq!(d["sumber"], "SIKLUS_ML", "{d}");
    assert_eq!(
        (&d["cutoff_data"], &d["umur_data_hari"], &d["data_basi"]),
        (&json!(cutoff), &json!(1), &json!(false))
    );
    assert!(!kode_peringatan(d).contains(&"DATA_BASI".to_string()), "{}", d["peringatan"]);
    assert_eq!((&d["harga_kini"], &d["tanggal_harga"]), (&json!(50_000), &json!(cutoff)));
    let jalur = d["jalur_proyeksi"].as_array().unwrap();
    assert_eq!(jalur.len(), 14);
    assert_eq!(
        (&jalur[0]["horizon_hari"], &jalur[0]["tanggal"]),
        (&json!(1), &json!(cutoff + TimeDelta::days(1)))
    );
    for t in jalur {
        let (b, n, a) =
            (t["bawah"].as_i64().unwrap(), t["nilai"].as_i64().unwrap(), t["atas"].as_i64().unwrap());
        assert!(0 < b && b <= n && n <= a, "{t}");
    }
    let proyeksi_pertama = d["seri"].as_array().unwrap().iter().find(|t| t.get("aktual").is_none()).unwrap();
    assert_eq!(proyeksi_pertama["tanggal"], json!(cutoff + TimeDelta::days(1)));
    let m = &d["model_terpilih"];
    assert_eq!(
        (&m["nama"], &m["mape_pct"], &m["sumber"]),
        (&json!("Holt-Winters"), &json!(2.75), &json!("SIKLUS_ML"))
    );
    assert_eq!(
        (&m["proporsi_sumber"]["lapangan"], m["kandidat"].as_array().map(Vec::len)),
        (&json!(0.11), Some(2))
    );
    assert_eq!(d["seri_crawler"].as_array().map(Vec::len), Some(2));
    assert_eq!((&d["seri_lapangan"][0]["n"], &d["seri_lapangan"][0]["nilai"]), (&json!(3), &json!(49_500)));
    assert_eq!(d["tanggal_data_terakhir"], json!(cutoff));
    let kartu = d["kartu_kendala"].as_array().unwrap();
    assert_eq!((&kartu[0]["kelompok"], &kartu[0]["arah"]), (&json!("CUACA"), &json!("NAIK")));
    assert_eq!(kartu[0]["sumber_bukti"], json!(["BMKG", "OPEN_METEO"]));
    assert_eq!(kartu[1]["kelompok"], "LAPANGAN");
    assert_eq!(d["kabupaten_tersedia"], json!([KAB_DEMO, KAB]));
    // Older fields stay.
    for kunci in
        ["komoditas_nama", "kabupaten_nama", "perubahan_pct", "faktor", "narasi", "model", "rekomendasi"]
    {
        assert!(d.get(kunci).is_some(), "{kunci} hilang: {d}");
    }

    // Where only the seed model exists it is still shown, but marked as seed data and stale.
    let demo =
        &u.ambil(&format!("/v1/prediksi/{KOM}?kabupaten={KAB_DEMO}&horizon=14"), "staging").await["data"];
    assert_eq!(
        (&demo["sumber"], &demo["cutoff_data"], &demo["data_basi"]),
        (&json!("DEMO"), &json!(DEMO_CUTOFF), &json!(true))
    );
    assert_eq!(kode_peringatan(demo)[..2], ["DATA_BASI", "DATA_DEMO"]);
    assert_eq!(demo["model_terpilih"]["sumber"], "DEMO");
    assert_eq!(demo["kartu_kendala"][0]["kelompok"], "TREN");

    // The commodity table of the regency follows the same choice.
    let daftar = u.ambil(&format!("/v1/prediksi?kabupaten={KAB}&horizon=14"), "staging").await;
    let baris =
        daftar["data"].as_array().unwrap().iter().find(|r| r["komoditas_kode"] == KOM).unwrap().clone();
    assert_eq!(
        (&baris["sumber"], &baris["cutoff_data"], &baris["data_basi"]),
        (&json!("SIKLUS_ML"), &json!(cutoff), &json!(false))
    );
    assert_eq!(
        (&baris["proyeksi"], &baris["model_terpilih"]["nama"]),
        (&json!(51_400), &json!("Holt-Winters"))
    );
    assert!(baris.get("seri_crawler").is_none());

    // Production: seed data is hidden; the `ml` block carries the same context.
    let body = u.ambil(&detail, "prod").await;
    assert_eq!(body["data"]["sumber"], "SIKLUS_ML");
    assert_eq!(body["data"]["kabupaten_tersedia"], json!([KAB]));
    let item = &body["ml"]["forecast"]["item"];
    assert_eq!(
        (&item["cutoff_data"], &item["data_basi"], &item["umur_data_hari"]),
        (&json!(cutoff), &json!(false), &json!(1))
    );
    assert_eq!(
        (&item["model_terpilih"]["nama"], item["seri_crawler"].as_array().map(Vec::len)),
        (&json!("Holt-Winters"), Some(2))
    );
    assert_eq!(
        (&item["kartu_kendala"][0]["kelompok"], &item["kabupaten_tersedia"]),
        (&json!("CUACA"), &json!([KAB]))
    );
    assert_eq!(item["kurva"][0]["tanggal"], json!(cutoff + TimeDelta::days(1)));
    let ringkas =
        &u.ambil(&format!("/v1/prediksi?kabupaten={KAB}"), "prod").await["ml"]["forecast_ringkas"]["items"];
    let r = ringkas.as_array().unwrap().iter().find(|i| i["komoditas_kode"] == KOM).unwrap();
    assert_eq!((&r["cutoff_data"], &r["data_basi"]), (&json!(cutoff), &json!(false)));

    // Invalid input never reaches the database.
    for uri in [
        format!("/v1/prediksi/{KOM}?kabupaten=11;1"),
        format!("/v1/prediksi/{KOM}?kabupaten=../../"),
        format!("/v1/prediksi/{KOM}?horizon=0"),
        format!("/v1/prediksi/{KOM}?horizon=9999"),
        "/v1/prediksi/%3Cscript%3E".to_string(),
        "/v1/prediksi?kabupaten=1171%27".to_string(),
    ] {
        let (status, body) = u.kirim("GET", &uri, "staging", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    }

    // A cycle trained on data three weeks old is still the newest real projection, and says that it is stale.
    let lama = hari_ini() - TimeDelta::days(20);
    u.geser_cutoff(lama).await;
    let d = &u.ambil(&detail, "staging").await["data"];
    assert_eq!(
        (&d["sumber"], &d["cutoff_data"], &d["umur_data_hari"]),
        (&json!("SIKLUS_ML"), &json!(lama), &json!(20))
    );
    assert_eq!(d["data_basi"], true);
    let kode = kode_peringatan(d);
    assert_eq!(kode[0], "DATA_BASI");
    assert!(kode.contains(&"MODEL_TERTINGGAL".to_string()), "{kode:?}");
    assert!(d["peringatan"][0]["pesan"].as_str().unwrap().contains("20 hari lalu"));
    assert!(d["narasi"].as_str().unwrap().contains("Perhatian: data terakhir"));
    assert_eq!(d["jalur_proyeksi"][0]["tanggal"], json!(lama + TimeDelta::days(1)));
    let item = &u.ambil(&detail, "prod").await["ml"]["forecast"]["item"];
    assert_eq!((&item["data_basi"], &item["peringatan"][0]["kode"]), (&json!(true), &json!("DATA_BASI")));
    u.geser_cutoff(cutoff).await;

    // The registry lists the cycle's candidate clearly; promoting it keeps everything the cycle published.
    let id = u.kandidat_siklus(cutoff).await;
    let registri = u.ambil("/v1/prediksi/registri", "staging").await;
    let calon = registri["data"].as_array().unwrap().iter().find(|m| m["id"] == id.as_str()).unwrap().clone();
    assert_eq!(
        (&calon["asal_model"], &calon["sumber"], &calon["status"]),
        (&json!("SIKLUS_ML"), &json!("MODEL"), &json!("KANDIDAT"))
    );
    assert_eq!(
        (&calon["cycle_id"], &calon["mape"], &calon["cutoff_data"]),
        (&json!(CYCLE), &json!(2.75), &json!(cutoff))
    );
    assert!(calon["label_sumber"].as_str().unwrap().contains(CYCLE));
    let seed = registri["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["kode"] == format!("MDL-{KOM}-demo"))
        .unwrap()
        .clone();
    assert_eq!(seed["asal_model"], "DEMO");
    // In production the read-only copy of the same cycle is not listed beside its own registry row.
    let prod = u.ambil("/v1/prediksi/registri", "prod").await;
    assert!(
        !prod["data"].as_array().unwrap().iter().any(|m| m["id"] == format!("{CYCLE}:{KOM}:{KAB}")),
        "{}",
        prod["data"]
    );

    let (status, body) = u
        .kirim(
            "POST",
            "/v1/prediksi/registri/bulk",
            "staging",
            Some(json!({ "action": "promosi", "ids": [id] })),
        )
        .await;
    assert_eq!((status, &body["data"]["berhasil"]), (StatusCode::OK, &json!(1)), "{body}");
    let d = &u.ambil(&detail, "staging").await["data"];
    // Same data day as the cycle: the promoted registry model wins the tie.
    assert_eq!(
        (&d["sumber"], &d["cutoff_data"], &d["data_basi"]),
        (&json!("MODEL"), &json!(cutoff), &json!(false))
    );
    assert_eq!(
        (&d["model_terpilih"]["nama"], &d["model_terpilih"]["sumber"]),
        (&json!("Holt-Winters"), &json!("MODEL"))
    );
    assert_eq!(
        (&d["kartu_kendala"][0]["kelompok"], &d["seri_lapangan"][0]["n"]),
        (&json!("CUACA"), &json!(3))
    );
    assert_eq!(d["jalur_proyeksi"][0]["tanggal"], json!(cutoff + TimeDelta::days(1)));
    assert_eq!(d["faktor"][0]["nama"], "Hujan lebat di sentra");
    // The seed model was archived by the promotion, so the other regency has nothing left.
    let (status, _) =
        u.kirim("GET", &format!("/v1/prediksi/{KOM}?kabupaten={KAB_DEMO}"), "staging", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    u.bersihkan().await;
}

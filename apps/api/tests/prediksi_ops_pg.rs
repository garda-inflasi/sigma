//! `/v1/prediksi*` and `/v1/ml/*` against real PostgreSQL and a stand-in ML service: the requests are the ones the web
//! sends, and the answers are checked against the web types. Skipped unless `TEST_DATABASE_URL` is set.
#![allow(deprecated)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{NaiveDate, TimeDelta, Utc};
use http::{Request, StatusCode};
use http_api::G1LiveDeps;
use http_api::ml_client::MlServiceClient;
use postgres_primary::{PgConfig, PgOps1116, PgSecondaryOps, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use tokio::net::TcpListener;
use tower::ServiceExt;
use uuid::Uuid;

/// Newer than any real cycle, so that it is the published one while the test runs.
const CYCLE: &str = "C20991231T23Z";
const KAB: &str = "1171";

/// One test at a time: every test reads "the newest cycle".
static SATU_SATU: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn pool() -> Option<PgPool> {
    let url = InfraConfig::from_env().postgres_url?;
    connect_pool(&PgConfig::new(url)).await.ok()
}

async fn server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{addr}")
}

/// Answers like `ml-http`: each requested series gets a projection 2% above its last real price.
fn ramal(body: &Value) -> Value {
    let seri: Vec<Value> = body["seri"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let titik = s["titik"].as_array().unwrap();
            if titik.len() < 46 {
                return json!({ "id": s["id"], "status": "DILEWATI", "alasan": "riwayat 10 hari, minimal 46" });
            }
            let akhir = titik.last().unwrap();
            let dasar = akhir["nilai"].as_f64().unwrap().round() as i64;
            let tanggal: NaiveDate = akhir["tanggal"].as_str().unwrap().parse().unwrap();
            let ramalan: Vec<Value> = [7, 14, 30]
                .iter()
                .map(|h| {
                    let nilai = dasar * 102 / 100;
                    json!({
                        "horizon_hari": h, "tanggal_target": tanggal + TimeDelta::days(*h), "nilai": nilai,
                        "bawah": nilai - 500, "atas": nilai + 500,
                        "faktor": [{ "nama": "Tren harga", "kontribusi": 2.0, "detail": "naik" }],
                    })
                })
                .collect();
            json!({
                "id": s["id"], "status": "OK", "algoritma": "holt", "params": { "alpha": 0.4 },
                "galat_rmse": { "7": 400.0, "14": 500.0, "30": 700.0 }, "harga_dasar": dasar, "ramalan": ramalan,
                "metrik": { "mape": 4.0, "rmse": 900.0, "baseline_mape": 5.0, "baseline_rmse": 1000.0 },
            })
        })
        .collect();
    json!({ "versi_layanan": "0.2.0", "seri": seri, "proyeksi": seri.len() })
}

struct Uji {
    pool: PgPool,
    app: Router,
    user: Uuid,
    /// Bodies received by the ML service, in order.
    diterima: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Uji {
    async fn new(pool: PgPool) -> Self {
        let diterima: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
        let jalur = |nama: &'static str| {
            let diterima = diterima.clone();
            post(move |Json(body): Json<Value>| {
                diterima.lock().unwrap().push((nama.into(), body.clone()));
                async move { Json(if nama == "run" { json!({ "accepted": true }) } else { ramal(&body) }) }
            })
        };
        let ml = server(
            Router::new()
                .route("/health", get(async || Json(json!({ "status": "ok", "versi": "0.2.0" }))))
                .route("/train", jalur("train"))
                .route("/refresh", jalur("refresh"))
                .route("/run", jalur("run")),
        )
        .await;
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
                ml_client: Some(Arc::new(MlServiceClient::new(ml.clone(), ml))),
                ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
                secondary: Some(Arc::new(PgSecondaryOps::new(pool.clone()))),
                ..G1LiveDeps::default()
            },
            None,
            100,
        )
        .unwrap();
        Self { pool, app, user, diterima }
    }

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
            permissions: ["prediksi.lihat", "model.kelola", "sumber.lihat", "ews.lihat"].map(String::from).to_vec(),
            session_id: Some("s-prediksi".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        });
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1 << 22).await.unwrap();
        let isi = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
        (status, isi)
    }

    async fn ambil(&self, uri: &str) -> Value {
        let (status, body) = self.kirim("GET", uri, "staging", None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body["data"].clone()
    }

    async fn pos(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        self.kirim("POST", uri, "staging", Some(body)).await
    }

    async fn sql(&self, sql: &str, kode: &str) {
        sqlx::query(sql).bind(kode).execute(&self.pool).await.unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    async fn komoditas(&self, kode: &str) {
        self.bersihkan(kode).await;
        self.sql(
            "INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari)
             SELECT $1, 'Komoditas uji ' || $1, satuan, kategori, 40000, 7 FROM komoditas LIMIT 1",
            kode,
        )
        .await;
    }

    async fn bersihkan(&self, kode: &str) {
        for sql in [
            "DELETE FROM model_promosi WHERE komoditas_kode = $1",
            "DELETE FROM prediksi_harga WHERE komoditas_kode = $1",
            "DELETE FROM model_registry WHERE komoditas_kode = $1",
            "DELETE FROM skenario_simulasi WHERE komoditas_kode = $1",
            "DELETE FROM harga_eksternal WHERE komoditas_kode = $1",
            "DELETE FROM komoditas WHERE kode = $1",
        ] {
            self.sql(sql, kode).await;
        }
        self.sql("DELETE FROM ml_predictions WHERE cycle_id = $1", CYCLE).await;
        self.sql("DELETE FROM ml_training_cycles WHERE cycle_id = $1", CYCLE).await;
    }

    /// Official consumer prices of the last `n` days, rising by 10 rupiah a day.
    async fn harga(&self, kode: &str, n: i32) {
        sqlx::query(
            "INSERT INTO harga_eksternal (sumber_id, komoditas_kode, kabupaten_kode, tanggal, tipe, harga, satuan)
             SELECT s.id, $1, $2, (now() AT TIME ZONE 'Asia/Jakarta')::date - i, 'KONSUMEN', 40000 - 10 * i, 'kg'
               FROM sumber_data s, generate_series(0, $3 - 1) i WHERE s.kode = 'SRC-BI'
             ON CONFLICT DO NOTHING",
        )
        .bind(kode)
        .bind(KAB)
        .bind(n)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A finished cycle with one naive series of Aceh's packaged oil and one Holt series of eggs.
    async fn siklus(&self, dengan_harga: bool) {
        sqlx::query(
            "INSERT INTO ml_training_cycles (cycle_id, cycle_timestamp, data_cutoff, duration_ms, status, versi_kode,
                                             target_inflasi, jumlah, model_metrics)
             VALUES ($1, '2099-12-31T23:00:00Z', '2099-12-31', 1200, 'BERHASIL', '0.2.0', 'INDEKS_PANGAN',
                     '{\"forecasts\": 2}',
                     '{\"regresi\": {\"n_seri\": 2, \"pemenang\": {\"naive\": 1, \"holt\": 1}, \"mape_median\": 3.5},
                       \"klasifikasi\": {\"layak\": false, \"alasan\": \"holdout tidak cukup\"}}')",
        )
        .bind(CYCLE)
        .execute(&self.pool)
        .await
        .unwrap();
        for (kode, model, faktor) in [("MYK", "naive", 1.0), ("TLR-AYM", "holt", 1.05)] {
            sqlx::query(
                "INSERT INTO ml_predictions (cycle_id, kode_bps, komoditas_kode, periode, horizon_hari, task_type,
                                             yhat, yhat_lower, yhat_upper, model_family, model_version)
                 SELECT $1, $2, $3, DATE '2099-12-31' + h, h, 'FORECAST', 20000 * $5::float8, 19000, 22000, $4, '0.2.0'
                   FROM unnest(ARRAY[7, 14, 30]) h",
            )
            .bind(CYCLE)
            .bind(KAB)
            .bind(kode)
            .bind(model)
            .bind(faktor)
            .execute(&self.pool)
            .await
            .unwrap();
            if dengan_harga {
                sqlx::query(
                    "INSERT INTO ml_forecast_series (cycle_id, kode_bps, komoditas_kode, harga_terakhir,
                            tanggal_terakhir, satuan, model_nama, mape, mape_baseline, psi, riwayat)
                     VALUES ($1, $2, $3, 20000, '2099-12-30', 'Rp/kg', $4, 3.456, 4.0, 0.12,
                             '[{\"tanggal\": \"2099-12-29\", \"harga\": 19800}, {\"tanggal\": \"2099-12-30\", \"harga\": 20000}]')",
                )
                .bind(CYCLE)
                .bind(KAB)
                .bind(kode)
                .bind(model)
                .execute(&self.pool)
                .await
                .unwrap();
            }
        }
        sqlx::query(
            "INSERT INTO ml_xai_explanations (cycle_id, cycle_timestamp, target, komoditas_kode, wilayah_kode, metode,
                                              satuan_kontribusi, faktor, narasi)
             VALUES ($1, '2099-12-31T23:00:00Z', 'forecast', 'TLR-AYM', $2, 'dekomposisi', 'poin_persen_harga',
                     '[{\"kelompok\": \"tren\", \"label\": \"Tren harga\", \"kontribusi\": 5.04, \"arah\": \"naik\", \"fitur\": []}]',
                     'uji')",
        )
        .bind(CYCLE)
        .bind(KAB)
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

fn cari<'a>(daftar: &'a Value, kode: &str) -> &'a Value {
    daftar
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["komoditas_kode"] == kode)
        .unwrap_or_else(|| panic!("{kode} tidak ada di {daftar}"))
}

#[tokio::test]
async fn model_lifecycle_uses_only_real_prices_pg() {
    let Some(pool) = pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let _giliran = SATU_SATU.lock().await;
    let u = Uji::new(pool).await;
    let kode = "UJI-LATIH";
    u.komoditas(kode).await;

    // No price, no model: the ML service is not even asked.
    let (status, body) = u.pos("/v1/prediksi/latih", json!({ "komoditas_kode": kode })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body["detail"].as_str().unwrap().contains("Belum ada harga konsumen tervalidasi"), "{body}");
    assert!(u.diterima.lock().unwrap().is_empty());
    let (status, _) = u.pos("/v1/prediksi/latih", json!({ "komoditas_kode": "TIDAK-ADA" })).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Too little history: refused with the reason of the ML service, nothing stored.
    u.harga(kode, 10).await;
    let (status, body) = u.pos("/v1/prediksi/latih", json!({ "komoditas_kode": kode })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body["detail"].as_str().unwrap().contains("minimal 46"), "{body}");

    u.harga(kode, 60).await;
    let (status, body) = u.pos("/v1/prediksi/latih", json!({ "komoditas_kode": kode })).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let model = &body["data"];
    assert_eq!((&model["status"], &model["sumber"]), (&json!("KANDIDAT"), &json!("MODEL")));
    assert_eq!((model["mape"].as_f64(), model["baseline_mape"].as_f64()), (Some(4.0), Some(5.0)));
    let id = model["id"].as_str().expect("ids are strings").to_string();
    // What was sent are the stored prices, oldest first.
    {
        let diterima = u.diterima.lock().unwrap();
        let titik = diterima.last().unwrap().1["seri"][0]["titik"].as_array().unwrap().clone();
        assert_eq!((titik.len(), &titik[0]["nilai"], &titik[59]["nilai"]), (60, &json!(39_410.0), &json!(40_000.0)));
    }

    // A candidate is not shown as a projection until it is promoted.
    assert!(!u.ambil("/v1/prediksi").await.to_string().contains(kode));
    let (status, body) = u.pos("/v1/prediksi/segarkan", json!({ "komoditas_kode": kode })).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // The web sends `{ action, ids: [string] }`.
    let (status, body) = u
        .pos("/v1/prediksi/registri/bulk", json!({ "action": "promosi", "ids": [id, "999999999", "C20991231T23Z:TLR:1171"] }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!((&body["data"]["berhasil"], &body["data"]["gagal"]), (&json!(1), &json!(2)));
    assert_eq!(body["data"]["detail"][0], json!({ "id": "999999999", "alasan": "model tidak ditemukan" }));
    assert!(body["data"]["detail"][1]["alasan"].as_str().unwrap().contains("siklus ML"));
    let (status, _) = u.pos("/v1/prediksi/registri/bulk", json!({ "action": "hapus", "ids": [id] })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, body) = u.pos("/v1/prediksi/registri/bulk", json!({ "action": "arsip", "ids": [id] })).await;
    assert_eq!(body["data"]["berhasil"], 0, "a production model cannot be archived: {body}");

    let promosi = u.ambil(&format!("/v1/prediksi/registri/{id}/promosi")).await;
    assert_eq!(
        (&promosi[0]["aksi"], &promosi[0]["status_lama"], &promosi[0]["status_baru"], &promosi[0]["model_id"]),
        (&json!("PROMOSI"), &json!("KANDIDAT"), &json!("PRODUKSI"), &json!(id))
    );

    // Komoditas tab: list, detail, export.
    let daftar = u.ambil("/v1/prediksi?horizon=14").await;
    let baris = cari(&daftar, kode);
    assert_eq!((&baris["harga_kini"], &baris["perubahan_pct"], &baris["mape"]), (&json!(40_000), &json!(2.0), &json!(4.0)));
    let detail = u.ambil(&format!("/v1/prediksi/{kode}?horizon=14")).await;
    let seri = detail["seri"].as_array().unwrap();
    assert!(seri.iter().any(|t| t["aktual"].is_number()) && seri.last().unwrap()["proyeksi"] == 40_800, "{detail}");
    assert_eq!(detail["faktor"][0]["nama"], "Tren harga");
    let (status, csv) = u.kirim("GET", &format!("/v1/prediksi/{kode}/export?horizon=14"), "staging", None).await;
    assert_eq!(status, StatusCode::OK);
    let csv = csv.as_str().unwrap();
    assert!(csv.starts_with("\u{feff}komoditas_kode;") && csv.lines().count() == seri.len() + 1, "{csv}");

    // A refresh with the same prices rewrites the same rows.
    let hitung = async || -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM prediksi_harga WHERE komoditas_kode = $1")
            .bind(kode)
            .fetch_one(&u.pool)
            .await
            .unwrap()
    };
    let sebelum = hitung().await;
    let (status, body) = u.pos("/v1/prediksi/segarkan", json!({ "komoditas_kode": kode })).await;
    assert_eq!((status, &body["data"]["proyeksi"]), (StatusCode::OK, &json!(3)), "{body}");
    assert_eq!(hitung().await, sebelum);

    // Simulation starts from the stored projection, not from a number sent by the browser.
    let (status, body) = u
        .pos(
            "/v1/prediksi/simulasi",
            json!({ "komoditas_kode": kode, "hujan_pct": 200, "pasokan_pct": -10, "subsidi_pct": 0 }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(body["data"]["id"].is_string() && body["data"]["catatan"].is_string(), "{body}");
    let tersimpan: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skenario_simulasi WHERE komoditas_kode = $1")
        .bind(kode)
        .fetch_one(&u.pool)
        .await
        .unwrap();
    assert_eq!(tersimpan, 1);
    let (status, _) = u.pos("/v1/prediksi/simulasi", json!({ "komoditas_kode": kode, "hujan_pct": 301 })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Evaluation: only days that have passed and have a price count, and each only once.
    u.sql(
        "UPDATE prediksi_harga SET tanggal_target = (now() AT TIME ZONE 'Asia/Jakarta')::date - 5
          WHERE komoditas_kode = $1 AND horizon_hari = 7",
        kode,
    )
    .await;
    let (status, body) = u.kirim("POST", "/v1/prediksi/evaluasi", "staging", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["data"]["dievaluasi"].as_u64().unwrap() >= 1, "{body}");
    let (_, body) = u.kirim("POST", "/v1/prediksi/evaluasi", "staging", None).await;
    assert_eq!(body["data"]["dievaluasi"], 0);
    assert!(body["data"]["pesan"].is_string());
    let registri = u.ambil("/v1/prediksi/registri").await;
    let baris = cari(&registri, kode);
    // (40800 - 39950) / 39950 = 2.13%
    assert_eq!((&baris["n_evaluasi"], &baris["mape_realisasi"], &baris["status"]), (&json!(1), &json!(2.13), &json!("PRODUKSI")));

    u.bersihkan(kode).await;
}

#[tokio::test]
async fn published_cycle_fills_the_pages_without_a_registry_model_pg() {
    let Some(pool) = pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let _giliran = SATU_SATU.lock().await;
    let u = Uji::new(pool).await;
    u.bersihkan("UJI-TERBIT").await;
    u.siklus(true).await;

    // In the production view demo models are hidden, so eggs come from the cycle, under the master code.
    let (_, body) = u.kirim("GET", "/v1/prediksi?kabupaten=1171&horizon=14", "prod", None).await;
    let telur = cari(&body["data"], "TLR");
    assert_eq!(
        (&telur["harga_kini"], &telur["perubahan_pct"], &telur["mape"], &telur["sumber"]),
        (&json!(20_000), &json!(5.0), &json!(3.46), &json!("SIKLUS_ML"))
    );
    assert!(telur["model_versi"].as_str().unwrap().contains(CYCLE));
    // Packaged oil is not the bulk oil of the master table.
    assert_eq!(cari(&body["data"], "MYK-KMS")["komoditas_nama"], "Minyak goreng kemasan");
    let ml = &body["ml"];
    assert_eq!((&ml["data_utama"], &ml["siklus"]["cycle_id"]), (&json!("DATASAFE"), &json!(CYCLE)));
    assert_eq!(ml["forecast_ringkas"]["items"].as_array().map(Vec::len), Some(2));
    assert_eq!(ml["model"]["klasifikasi"]["kelayakan"], "TIDAK_LAYAK");

    let (_, body) = u.kirim("GET", "/v1/prediksi/TLR?horizon=30", "prod", None).await;
    assert_eq!((&body["data"]["faktor"][0]["nama"], &body["data"]["harga_kini"]), (&json!("Tren harga"), &json!(20_000)));
    let item = &body["ml"]["forecast"]["item"];
    assert_eq!((item["riwayat"].as_array().map(Vec::len), &item["komoditas_kode"]), (Some(2), &json!("TLR")));
    assert_eq!(item["penjelasan"]["narasi"], "uji");
    assert_eq!(item["metrik"]["mengalahkan_baseline"], true);

    // The staging view says why there is no ML block; an unknown cycle is named as such.
    let (_, body) = u.kirim("GET", "/v1/prediksi/ml", "staging", None).await;
    assert_eq!((&body["ml"]["alasan"], &body["data"]["tersedia"]), (&json!("MODE_STAGING"), &json!(true)));
    let (_, body) = u.kirim("GET", "/v1/prediksi/ml?cycle_id=C20010101T00Z", "prod", None).await;
    assert_eq!(body["ml"]["alasan"], "SIKLUS_TIDAK_DITEMUKAN");

    let (_, body) = u.kirim("GET", "/v1/prediksi/registri", "prod", None).await;
    let telur = cari(&body["data"], "TLR");
    assert_eq!(telur["id"], format!("{CYCLE}:TLR:1171"));
    assert_eq!((&telur["status"], &telur["baseline_mape"]), (&json!("PRODUKSI"), &json!(4.0)));

    // Refreshing a published commodity asks the worker for a new cycle.
    let (status, body) =
        u.kirim("POST", "/v1/prediksi/segarkan", "prod", Some(json!({ "komoditas_kode": "TLR" }))).await;
    assert_eq!((status, &body["data"]["siklus_dimulai"]), (StatusCode::OK, &json!(true)), "{body}");
    assert_eq!(u.diterima.lock().unwrap().last().unwrap().0, "run");

    let siklus = u.ambil("/v1/ml/cycles?limit=2").await;
    assert_eq!((&siklus["items"][0]["cycle_id"], &siklus["items"][0]["final"]), (&json!(CYCLE), &json!(true)));
    assert!(siklus["total"].as_i64().unwrap() >= 1 && siklus["limit"] == 2);
    assert_eq!(u.ambil(&format!("/v1/ml/cycles/{CYCLE}")).await["duration_ms"], 1200);
    let (status, _) = u.kirim("GET", "/v1/ml/cycles/1", "staging", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let segar = u.ambil("/v1/ml/freshness").await;
    let ringkasan: i64 = segar["ringkasan"].as_object().unwrap().values().filter_map(Value::as_i64).sum();
    assert_eq!(Some(ringkasan as usize), segar["sumber"].as_array().map(Vec::len));

    // Cycles from before the price table: the naive model still names its price, the others stay unknown.
    u.bersihkan("UJI-TERBIT").await;
    u.siklus(false).await;
    let (_, body) = u.kirim("GET", "/v1/prediksi", "prod", None).await;
    assert_eq!(cari(&body["data"], "MYK-KMS")["harga_kini"], 20_000);
    let telur = cari(&body["data"], "TLR");
    assert_eq!((&telur["harga_kini"], &telur["perubahan_pct"], &telur["mape"]), (&Value::Null, &Value::Null, &Value::Null));
    let (status, body) =
        u.kirim("POST", "/v1/prediksi/simulasi", "prod", Some(json!({ "komoditas_kode": "TLR" }))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body["detail"].as_str().unwrap().contains("belum tercatat"), "{body}");
    u.bersihkan("UJI-TERBIT").await;
}

//! `/v1/sumber-data*` over HTTP against PostgreSQL, with crawl results of a source of its own and a mock crawler.
#![allow(deprecated)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use http::{Request, StatusCode};
use http_api::ml_client::MlServiceClient;
use pg_shared::{CrawlDetails, CrawlRunUpsert, paused_sources, upsert_crawl_run};
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use tower::ServiceExt;
use uuid::Uuid;

const KODE: &str = "SRC-UJI-CRAWL";
const SUMBER: &str = "UJI_SUMBER_PG";

struct Uji {
    pool: PgPool,
    app: Router,
    aktor: String,
}

impl Uji {
    async fn kirim(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) })
            .unwrap();
        req.extensions_mut().insert(kernel::Principal {
            user_id: self.aktor.clone(),
            role: "ADMIN_SISTEM".into(),
            permissions: vec!["sumber.lihat".into(), "sumber.kelola".into()],
            session_id: Some("s-sumber".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        });
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1 << 22).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn baca(&self, uri: &str) -> Value {
        let (status, body) = self.kirim("GET", uri, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        body["data"].clone()
    }

    async fn crawl(&self, dataset: &str, mulai: DateTime<Utc>, status: &str, baru: i32, pesan: &str) {
        let run_id = format!("{}:{SUMBER}:{dataset}:MANUAL", mulai.format("%Y-%m-%dT%H%M%S"));
        let details = CrawlDetails {
            silver: if baru > 0 { 8 } else { 0 },
            unmapped: if baru > 0 { [("CBM-BSR".to_string(), 2)].into() } else { Default::default() },
            rejected: if baru > 0 { [("harga_kosong".to_string(), 3)].into() } else { Default::default() },
            ..Default::default()
        };
        let row = CrawlRunUpsert {
            s3_prefix: if baru > 0 { format!("s3://rahasia-bucket/raw/sumber={SUMBER}/{run_id}/") } else { String::new() },
            run_id,
            crawler: "uji".into(),
            source_code: SUMBER.into(),
            dataset_name: dataset.into(),
            crawl_date: mulai.date_naive(),
            started_at: mulai,
            finished_at: Some(mulai + Duration::seconds(30)),
            status: status.into(),
            new_count: baru,
            carried_forward_count: 0,
            duplicate_count: 0,
            last_available_date: (status != "ERROR").then(|| mulai.date_naive()),
            schema_version: "v1".into(),
            payload_sha256: String::new(),
            source_sha256: String::new(),
            message: pesan.into(),
            trigger: "MANUAL".into(),
            details,
        };
        upsert_crawl_run(&self.pool, &row).await.unwrap();
    }

    async fn bersihkan(&self) {
        sqlx::query("DELETE FROM crawl_runs WHERE sumber = $1").bind(SUMBER).execute(&self.pool).await.unwrap();
        sqlx::query("DELETE FROM sumber_data WHERE kode = $1").bind(KODE).execute(&self.pool).await.unwrap();
    }
}

/// Crawler that takes one run and then reports itself busy with it.
async fn crawler_tiruan(diterima: Arc<Mutex<Vec<Value>>>) -> String {
    let keadaan = |jalan: bool| {
        json!({
            "berjalan": jalan, "job_id": "manual-77", "mulai": Utc::now().to_rfc3339(),
            "sumber": [SUMBER], "hasil": []
        })
    };
    let (tulis, baca) = (diterima.clone(), diterima);
    let router = Router::new()
        .route(
            "/run",
            post(move |Json(body): Json<Value>| {
                let mut v = tulis.lock().unwrap();
                v.push(body);
                let kode = if v.len() == 1 { StatusCode::ACCEPTED } else { StatusCode::CONFLICT };
                let jawab = (kode, Json(json!({ "accepted": v.len() == 1, "state": keadaan(true) })));
                async move { jawab }
            }),
        )
        .route(
            "/status",
            get(move || {
                let jalan = !baca.lock().unwrap().is_empty();
                async move { Json(keadaan(jalan)) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{alamat}")
}

#[tokio::test]
async fn the_catalogue_shows_what_the_crawler_really_did() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let diterima: Arc<Mutex<Vec<Value>>> = Arc::default();
    let crawler = crawler_tiruan(diterima.clone()).await;
    let mati = "http://127.0.0.1:1".to_string();
    let live = http_api::G1LiveDeps {
        ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
        ml_client: Some(Arc::new(MlServiceClient::new(mati.clone(), mati).with_crawler_url(&crawler))),
        ..http_api::G1LiveDeps::default()
    };
    let app = api::build_live_router(http_admin::AdminAccessConfig::default(), None, live, None, 100).unwrap();
    let aktor: Uuid =
        sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' LIMIT 1").fetch_one(&pool).await.unwrap();
    let u = Uji { pool, app, aktor: aktor.to_string() };
    u.bersihkan().await;
    let id: String = sqlx::query_scalar(
        "INSERT INTO sumber_data (id, kode, nama, penyedia, jenis, cakupan, jadwal_cron, robots_txt_patuh, atribusi, status,
                                  sumber_crawl, konfigurasi)
         VALUES (gen_random_uuid(), $1, 'Uji', 'Uji', 'API', 'Uji', '0 6 * * *', true, 'Uji', 'GAGAL', ARRAY[$2],
                 '{\"api_key\": \"jangan-bocor\"}') RETURNING id::text",
    )
    .bind(KODE)
    .bind(SUMBER)
    .fetch_one(&u.pool)
    .await
    .unwrap();

    // Never crawled: the status stored by the old connector does not count.
    let s = u.baca(&format!("/v1/sumber-data/{KODE}")).await;
    assert_eq!((&s["status"], &s["terakhir_jalan"], &s["keberhasilan_7h"]), (&json!("BELUM_AKTIF"), &Value::Null, &Value::Null));
    assert_eq!(s["bisa_dijalankan"], true);
    assert!(!s.to_string().contains("jangan-bocor"));

    let kemarin = Utc::now() - Duration::hours(25);
    u.crawl("harga", kemarin, "FRESH", 10, "baru 10").await;
    u.crawl("cuaca", kemarin, "ERROR", 0, "HTTP 503").await;
    let semua = u.baca("/v1/sumber-data").await;
    let s = semua.as_array().unwrap().iter().find(|s| s["kode"] == KODE).unwrap().clone();
    for f in [
        "id", "kode", "nama", "penyedia", "jenis", "cakupan", "jadwal_cron", "status", "terakhir_jalan", "keberhasilan_7h",
        "latensi_ms", "robots_txt_patuh", "atribusi", "url_dasar", "bisa_dijalankan", "keterangan", "last_available_date",
    ] {
        assert!(s.get(f).is_some(), "field {f} is missing");
    }
    assert_eq!((&s["status"], &s["keterangan"]), (&json!("TERTUNDA"), &json!("1 dari 2 dataset gagal: HTTP 503")));
    assert_eq!((&s["keberhasilan_7h"], &s["baris_baru"]), (&json!(50), &json!(10)));

    // Identical data is a healthy result, and the archive stays the one of the last stored run.
    let tadi = Utc::now() - Duration::hours(1);
    u.crawl("harga", tadi, "SKIPPED_DUPLICATE", 0, "data sumber identik").await;
    u.crawl("cuaca", tadi, "SKIPPED", 0, "DILEWATI: kunci belum diisi").await;
    let s = u.baca(&format!("/v1/sumber-data/{id}")).await;
    assert_eq!((&s["status"], &s["dataset_duplikat"]), (&json!("SEHAT"), &json!(1)));
    let harga = s["dataset"].as_array().unwrap().iter().find(|d| d["dataset"] == "harga").unwrap();
    assert_eq!(harga["arsip_baris"], 10);
    let lokasi = harga["arsip_lokasi"].as_str().unwrap();
    assert!(lokasi.starts_with("raw/sumber="), "{lokasi}");
    assert!(!s.to_string().contains("rahasia-bucket"));

    // One history row per crawl, whatever the number of datasets.
    let e = u.baca(&format!("/v1/sumber-data/{id}/eksekusi")).await;
    let e = e.as_array().unwrap();
    assert_eq!(e.len(), 2, "{e:?}");
    assert_eq!((&e[0]["status"], &e[0]["dokumen"], &e[0]["duplikat"]), (&json!("SUKSES"), &json!(2), &json!(1)));
    assert_eq!((&e[1]["status"], &e[1]["baris_diambil"], &e[1]["baris_ditolak"]), (&json!("SEBAGIAN"), &json!(10), &json!(5)));
    assert_eq!(e[1]["galat"], "cuaca: HTTP 503");
    assert_eq!(e[1]["ringkasan"], json!({ "tak_terpetakan": { "CBM-BSR": 2 }, "tidak_valid": { "harga_kosong": 3 } }));
    assert_eq!((&e[1]["durasi_ms"], e[1]["id"].is_string()), (&json!(30_000), true));

    let p = u.baca("/v1/sumber-data/pipeline").await;
    assert!(p["bronze"].as_i64().unwrap() >= 10 && p["silver"].is_i64() && p["gold"].is_i64(), "{p}");
    for m in ["kelengkapan", "akurasi", "ketepatan_waktu", "konsistensi"] {
        assert!(p["mutu"].get(m).is_some_and(|v| v.is_null() || (0.0..=100.0).contains(&v.as_f64().unwrap())), "{m}: {p}");
    }
    assert!(p["crawl_7h"]["duplikat"].as_i64().unwrap() >= 1);

    // Paused: the crawler skips it, and it cannot be started by hand.
    let (st, b) = u.kirim("POST", "/v1/sumber-data/bulk", json!({ "action": "jeda", "ids": [id, "SRC-OWM", "SRC-TIDAK-ADA"] })).await;
    assert_eq!((st, &b["data"]), (StatusCode::OK, &json!({ "berhasil": 1, "gagal": 2 })));
    assert!(paused_sources(&u.pool).await.unwrap().contains(&SUMBER.to_string()));
    let jalankan = format!("/v1/sumber-data/{id}/jalankan");
    assert_eq!(u.kirim("POST", &jalankan, Value::Null).await.0, StatusCode::CONFLICT);
    let (_, b) = u.kirim("POST", "/v1/sumber-data/bulk", json!({ "action": "lanjutkan", "ids": [KODE] })).await;
    assert_eq!(b["data"]["berhasil"], 1);
    assert!(diterima.lock().unwrap().is_empty());

    // A run goes to the crawler and shows as running; a second one is refused.
    let (st, b) = u.kirim("POST", &jalankan, Value::Null).await;
    assert_eq!((st, &b["data"]["status"], &b["data"]["id"]), (StatusCode::ACCEPTED, &json!("BERJALAN"), &json!("manual-77")));
    assert_eq!(diterima.lock().unwrap()[0], json!({ "sumber": [SUMBER], "gagal_saja": false }));
    let e = u.baca(&format!("/v1/sumber-data/{KODE}/eksekusi")).await;
    assert_eq!((&e[0]["status"], &e[1]["status"]), (&json!("BERJALAN"), &json!("SUKSES")));
    assert_eq!(u.kirim("POST", &jalankan, Value::Null).await.0, StatusCode::CONFLICT);
    let audit: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE aksi = 'JALANKAN_SUMBER' AND entitas_id = $1",
    )
    .bind(&id)
    .fetch_one(&u.pool)
    .await
    .unwrap();
    assert_eq!(audit, 2, "the accepted and the refused run");

    // OpenWeather is optional, not broken.
    let owm = u.baca("/v1/sumber-data/SRC-OWM").await;
    assert_eq!((&owm["status"], &owm["bisa_dijalankan"]), (&json!("NONAKTIF"), &json!(false)));
    assert!(owm["keterangan"].as_str().unwrap().contains("opsional"));
    assert_eq!(u.baca("/v1/sumber-data/SRC-OWM/eksekusi").await, json!([]));
    assert_eq!(u.kirim("GET", "/v1/sumber-data/SRC-ENTAH", Value::Null).await.0, StatusCode::NOT_FOUND);
    u.bersihkan().await;
}

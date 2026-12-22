//! "Impor data resmi" (`/v1/impor-data/*`) over HTTP: the permission gate, refusals before any row is read, row
//! errors with their file row, and against PostgreSQL an import that overwrites a seed (`DEMO`) row, is written once
//! per `Idempotency-Key`, leaves one audit entry, and shows in the summary. The database part needs
//! `TEST_DATABASE_URL` with migrations up to 000148 and the seed rows of the demo stack (`inflasi_bulanan` 11 at
//! 2026-10, `ruang_fiskal` 2026 at 2026-10-31); it writes into that database, so give it a throwaway one.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

const KELOLA: &[&str] = &["sumber.kelola"];

fn principal(user_id: &str, perms: &[&str]) -> Principal {
    Principal {
        user_id: user_id.to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: perms.iter().map(|p| (*p).to_string()).collect(),
        session_id: Some("s-impor".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    }
}

/// One request; `siapa = None` sends no caller.
async fn kirim(
    app: &Router,
    metode: &str,
    alamat: &str,
    badan: Option<&Value>,
    siapa: Option<Principal>,
    kunci: Option<&str>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(metode)
        .uri(alamat)
        .header("content-type", "application/json");
    if let Some(k) = kunci {
        req = req.header("idempotency-key", k);
    }
    let mut req = req
        .body(
            badan
                .map(|b| Body::from(b.to_string()))
                .unwrap_or_else(Body::empty),
        )
        .unwrap();
    if let Some(p) = siapa {
        req.extensions_mut().insert(p);
    }
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let isi = to_bytes(resp.into_body(), 8 * 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&isi).unwrap_or(Value::Null))
}

fn router(live: G1LiveDeps) -> Router {
    build_live_router(AdminAccessConfig::default(), None, live, None, 1000).unwrap()
}

fn berkas(sumber: &str, baris: Value) -> Value {
    json!({ "sumber": sumber, "nama_berkas": "uji-impor.csv", "baris": baris })
}

#[tokio::test]
async fn gate_and_malformed_requests_are_refused_before_any_row_is_read() {
    let app = router(G1LiveDeps::default());
    let id = uuid::Uuid::new_v4().to_string();
    let inflasi = berkas("BPS", json!([{ "wilayah_kode": "11", "periode": "2026-11" }]));
    let rute = [
        ("GET", "/v1/impor-data/ringkasan", None),
        ("POST", "/v1/impor-data/inflasi/validasi", Some(&inflasi)),
        ("POST", "/v1/impor-data/inflasi", Some(&inflasi)),
    ];
    for (metode, alamat, badan) in rute {
        let (status, isi) = kirim(&app, metode, alamat, badan, None, Some("k-1")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{alamat}: {isi}");
        let (status, isi) = kirim(
            &app,
            metode,
            alamat,
            badan,
            Some(principal(&id, &["sumber.lihat"])),
            Some("k-1"),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{alamat}: {isi}");
        // With the permission the request is fine; only the database is missing.
        let (status, isi) = kirim(
            &app,
            metode,
            alamat,
            badan,
            Some(principal(&id, KELOLA)),
            Some("k-1"),
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{alamat}: {isi}");
    }

    let kelola = || Some(principal(&id, KELOLA));
    let (status, _) = kirim(
        &app,
        "POST",
        "/v1/impor-data/harga/validasi",
        Some(&inflasi),
        kelola(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = kirim(
        &app,
        "POST",
        "/v1/impor-data/ringkasan",
        Some(&inflasi),
        kelola(),
        Some("k-1"),
    )
    .await;
    // The summary path only reads; it is never taken as a kind to import.
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    let (status, isi) = kirim(
        &app,
        "POST",
        "/v1/impor-data/inflasi",
        Some(&inflasi),
        kelola(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{isi}");
    assert!(isi.to_string().contains("Idempotency-Key"), "{isi}");
    let terlalu_banyak = berkas("BPS", Value::Array(vec![json!({}); 5001]));
    for (alamat, badan) in [
        ("/v1/impor-data/inflasi/validasi", berkas("DEMO", json!([{}]))),
        ("/v1/impor-data/inflasi/validasi", berkas("BAPANAS", json!([{}]))),
        ("/v1/impor-data/ruang-fiskal/validasi", berkas("BPS", json!([{}]))),
        ("/v1/impor-data/neraca-pangan", berkas("DEMO", json!([{}]))),
        ("/v1/impor-data/inflasi/validasi", berkas("BPS", json!([]))),
        ("/v1/impor-data/inflasi/validasi", terlalu_banyak),
        (
            "/v1/impor-data/inflasi/validasi",
            json!({ "sumber": "BPS", "baris": [{}] }),
        ),
    ] {
        let (status, isi) = kirim(&app, "POST", alamat, Some(&badan), kelola(), Some("k-2")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{alamat}: {isi}");
    }
    let (status, _) = kirim(
        &app,
        "POST",
        "/v1/impor-data/inflasi/validasi",
        None,
        kelola(),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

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
            .expect("basis data uji tanpa pengguna");
        let deps = G1LiveDeps {
            ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
            ..G1LiveDeps::default()
        };
        Some(Self {
            app: router(deps),
            pool,
            pengguna,
        })
    }

    async fn post(&self, alamat: &str, badan: &Value, kunci: Option<&str>) -> (StatusCode, Value) {
        kirim(
            &self.app,
            "POST",
            alamat,
            Some(badan),
            Some(principal(&self.pengguna, KELOLA)),
            kunci,
        )
        .await
    }

    async fn ringkasan(&self, jenis: &str) -> Value {
        let (status, isi) = kirim(
            &self.app,
            "GET",
            "/v1/impor-data/ringkasan",
            None,
            Some(principal(&self.pengguna, KELOLA)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{isi}");
        let daftar = isi["data"].as_array().unwrap();
        let urutan: Vec<&str> = daftar.iter().map(|r| r["jenis"].as_str().unwrap()).collect();
        assert_eq!(
            urutan,
            [
                "inflasi",
                "andil",
                "neraca-pangan",
                "neraca-wilayah",
                "ruang-fiskal"
            ]
        );
        daftar.iter().find(|r| r["jenis"] == jenis).cloned().unwrap()
    }

    async fn jumlah_audit(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE aksi = 'IMPOR_DATA'")
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn official_rows_overwrite_seed_rows_once_per_key_with_one_audit_entry() {
    let Some(uji) = Uji::siapkan().await else { return };
    let demo_inflasi: i64 =
        sqlx::query_scalar("SELECT count(*) FROM inflasi_bulanan WHERE wilayah_kode = '11' AND periode = '2026-10-01' AND sumber = 'DEMO'")
            .fetch_one(&uji.pool)
            .await
            .unwrap();
    assert_eq!(
        demo_inflasi, 1,
        "basis data uji harus memuat baris DEMO inflasi 11 bulan 2026-10"
    );
    let sebelum = uji.ringkasan("inflasi").await;
    let audit_awal = uji.jumlah_audit().await;

    // Errors name the file row (header = 1) and the column; nothing is written.
    let salah = berkas(
        "BPS",
        json!([
            { "wilayah_kode": "11", "periode": "2026-10", "ihk": "108,52", "inflasi_mtm": "0.31", "inflasi_yoy": "2,14", "inflasi_ytd": "1.97" },
            { "wilayah_kode": "1171", "periode": "2026-10", "ihk": "1.108,5", "inflasi_mtm": "0.2", "inflasi_yoy": "1.8", "inflasi_ytd": "1.5" },
            { "wilayah_kode": "11", "periode": "2026-10-01", "ihk": "108", "inflasi_mtm": "0", "inflasi_yoy": "0", "inflasi_ytd": "0" }
        ]),
    );
    let (status, isi) = uji.post("/v1/impor-data/inflasi/validasi", &salah, None).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let d = &isi["data"];
    assert_eq!(
        (d["valid"].as_bool(), d["jumlah_baris"].as_i64()),
        (Some(false), Some(3)),
        "{d}"
    );
    assert_eq!(
        d["galat"],
        json!([
            { "baris": 3, "kolom": "ihk", "pesan": "ihk bukan angka (pakai titik atau koma desimal, tanpa pemisah ribuan)" },
            { "baris": 4, "kolom": null, "pesan": "kunci ganda dengan baris 2" }
        ])
    );
    assert_eq!(d["pratinjau"][0]["periode"], "2026-10-01");
    assert_eq!(d["pratinjau"][0]["ihk"], 108.52);
    assert_eq!(
        (d["akan_ditambah"].as_i64(), d["akan_diperbarui"].as_i64()),
        (Some(0), Some(1)),
        "{d}"
    );
    let (status, isi) = uji
        .post("/v1/impor-data/inflasi", &salah, Some("uji-impor-salah"))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{isi}");
    assert!(
        isi.to_string()
            .contains("2 baris tidak valid; perbaiki lalu validasi ulang"),
        "{isi}"
    );
    assert_eq!(uji.jumlah_audit().await, audit_awal);

    let benar = berkas(
        "bps",
        json!([
            { "wilayah_kode": "11", "periode": "2026-10", "ihk": "108,52", "inflasi_mtm": "0.31", "inflasi_yoy": 2.14, "inflasi_ytd": "1,97" },
            { "wilayah_kode": 1171, "periode": "2026-10-15", "ihk": "107.1", "inflasi_mtm": "-0,2", "inflasi_yoy": "1.8", "inflasi_ytd": "1.5" }
        ]),
    );
    let (status, isi) = uji.post("/v1/impor-data/inflasi/validasi", &benar, None).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert_eq!(
        (
            isi["data"]["valid"].as_bool(),
            isi["data"]["akan_ditambah"].as_i64()
        ),
        (Some(true), Some(1)),
        "{isi}"
    );

    let (status, isi) = uji
        .post("/v1/impor-data/inflasi", &benar, Some("uji-impor-1"))
        .await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let hasil = json!({ "jenis": "inflasi", "jumlah_baris": 2, "ditambah": 1, "diperbarui": 1 });
    assert_eq!(isi["data"], hasil);
    let ditimpa: (String, f64, f64) = sqlx::query_as(
        "SELECT sumber, ihk::float8, inflasi_yoy::float8 FROM inflasi_bulanan WHERE wilayah_kode = '11' AND periode = '2026-10-01'",
    )
    .fetch_one(&uji.pool)
    .await
    .unwrap();
    assert_eq!(ditimpa, ("BPS".to_string(), 108.52, 2.14));

    // The same key and body write nothing more; the same key with another body is refused.
    let (status, isi) = uji
        .post("/v1/impor-data/inflasi", &benar, Some("uji-impor-1"))
        .await;
    assert_eq!((status, &isi["data"]), (StatusCode::OK, &hasil));
    let lain = berkas("BI", benar["baris"].clone());
    let (status, isi) = uji
        .post("/v1/impor-data/inflasi", &lain, Some("uji-impor-1"))
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{isi}");
    assert_eq!(uji.jumlah_audit().await, audit_awal + 1);
    let audit: (String, String, Value) = sqlx::query_as(
        "SELECT entitas, aktor_id::text, metadata FROM audit_log WHERE aksi = 'IMPOR_DATA' ORDER BY waktu DESC LIMIT 1",
    )
    .fetch_one(&uji.pool)
    .await
    .unwrap();
    assert_eq!(
        (audit.0.as_str(), audit.1.as_str()),
        ("inflasi_bulanan", uji.pengguna.as_str())
    );
    for (k, v) in [
        ("jenis", json!("inflasi")),
        ("sumber", json!("BPS")),
        ("nama_berkas", json!("uji-impor.csv")),
        ("jumlah_baris", json!(2)),
    ] {
        assert_eq!(audit.2[k], v, "{k}: {}", audit.2);
    }
    assert_eq!(audit.2["sha256"].as_str().map(str::len), Some(64), "{}", audit.2);

    let sesudah = uji.ringkasan("inflasi").await;
    assert_eq!(
        sesudah["jumlah_baris"].as_i64(),
        sebelum["jumlah_baris"].as_i64().map(|n| n + 2),
        "{sesudah}"
    );
    assert_eq!(
        sesudah["jumlah_demo"].as_i64(),
        sebelum["jumlah_demo"].as_i64().map(|n| n - 1),
        "{sesudah}"
    );
    assert!(
        sesudah["sumber"].as_array().unwrap().contains(&json!("BPS")),
        "{sesudah}"
    );
    assert!(
        sesudah["periode_terbaru"]
            .as_str()
            .is_some_and(|p| p >= "2026-10-01"),
        "{sesudah}"
    );
    assert!(sesudah["diimpor_terakhir"].is_string(), "{sesudah}");
    assert!(uji.ringkasan("neraca-wilayah").await["diimpor_terakhir"].is_null());

    // Fiscal space: a code that already names another instrument is a row error; the seed row with the same key
    // takes the official figures and loses its seeder code.
    let kode_demo: String = sqlx::query_scalar(
        "SELECT kode FROM ruang_fiskal WHERE sumber = 'DEMO' AND kode IS NOT NULL ORDER BY instrumen DESC LIMIT 1",
    )
    .fetch_one(&uji.pool)
    .await
    .unwrap();
    let (tahun, instrumen, per_tanggal): (i32, String, chrono::NaiveDate) = sqlx::query_as(
        "SELECT tahun, instrumen, per_tanggal FROM ruang_fiskal WHERE sumber = 'DEMO' AND kode <> $1 ORDER BY instrumen LIMIT 1",
    )
    .bind(&kode_demo)
    .fetch_one(&uji.pool)
    .await
    .unwrap();
    let fiskal = |kode: Option<&str>| {
        let mut baris = json!({ "tahun": tahun.to_string(), "instrumen": instrumen, "pagu": "1250000000",
                                "realisasi": 830000000, "per_tanggal": per_tanggal.to_string() });
        if let Some(k) = kode {
            baris["kode"] = json!(k);
        }
        berkas("BPKA", json!([baris]))
    };
    let (status, isi) = uji
        .post(
            "/v1/impor-data/ruang-fiskal/validasi",
            &fiskal(Some(&kode_demo)),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert_eq!(isi["data"]["valid"], false, "{isi}");
    assert_eq!(isi["data"]["galat"][0]["kolom"], "kode", "{isi}");
    let (status, isi) = uji
        .post(
            "/v1/impor-data/ruang-fiskal",
            &fiskal(None),
            Some("uji-impor-fiskal"),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert_eq!(
        (
            isi["data"]["ditambah"].as_i64(),
            isi["data"]["diperbarui"].as_i64()
        ),
        (Some(0), Some(1)),
        "{isi}"
    );
    let baris: (String, i64, Option<String>) = sqlx::query_as(
        "SELECT sumber, realisasi, kode FROM ruang_fiskal WHERE tahun = $1 AND instrumen = $2 AND per_tanggal = $3",
    )
    .bind(tahun)
    .bind(&instrumen)
    .bind(per_tanggal)
    .fetch_one(&uji.pool)
    .await
    .unwrap();
    assert_eq!(baris, ("BPKA".to_string(), 830_000_000, None));

    // A regency outside the master is a row error of the regional balance.
    let (status, isi) = uji
        .post(
            "/v1/impor-data/neraca-wilayah/validasi",
            &berkas(
                "DINAS",
                json!([{ "kabupaten_kode": "1199", "komoditas_kode": "TIDAK-ADA", "periode": "2026-11",
                                      "surplus_defisit_ton": "-120,5" }]),
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let kolom: Vec<&str> = isi["data"]["galat"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|g| g["kolom"].as_str())
        .collect();
    assert_eq!(kolom, ["kabupaten_kode", "komoditas_kode"], "{isi}");
}

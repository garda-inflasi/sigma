//! Real mobile and web routers over one test database, with a market and a commodity of its own per test.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use http_mobile::versi::KebijakanVersi;
use http_wiring::{Opsi, audience};
use postgres_primary::sesi_ops::Klien;
use postgres_primary::{PgOps0510, PgSecondaryOps};
use security::jwt::JwtManager;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

pub const LAT: f64 = 5.55;
pub const LNG: f64 = 95.32;
pub const IZIN_PETUGAS: &[&str] = &["harga.input", "tugas.lihat_sendiri"];

pub async fn pool() -> Option<PgPool> {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return None;
    };
    Some(PgPool::connect(&dsn).await.unwrap())
}

fn jwt(klien: Klien) -> Arc<JwtManager> {
    Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b").with_audience(audience(klien)))
}

/// Photos of this test binary.
pub fn dir_foto() -> PathBuf {
    std::env::temp_dir().join(format!("uji-foto-{}", std::process::id()))
}

pub fn deps(pool: &PgPool, klien: Klien) -> G1LiveDeps {
    G1LiveDeps {
        klien,
        ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
        secondary: Some(Arc::new(PgSecondaryOps::new(pool.clone()))),
        jwt: Some(jwt(klien)),
        upload_dir: Some(dir_foto()),
        ..G1LiveDeps::default()
    }
}

pub fn mobile(pool: &PgPool) -> Router {
    mobile_dengan(deps(pool, Klien::Mobile))
}

/// The mobile API whose photos go to `dir`.
pub fn mobile_foto(pool: &PgPool, dir: PathBuf) -> Router {
    mobile_dengan(G1LiveDeps {
        upload_dir: Some(dir),
        ..deps(pool, Klien::Mobile)
    })
}

fn mobile_dengan(deps: G1LiveDeps) -> Router {
    let opsi = Opsi {
        jwt: Some(jwt(Klien::Mobile)),
        auth_rate_limit_per_min: 1000,
        ..Opsi::default()
    };
    api_mobile::susun(deps, opsi, KebijakanVersi::default()).unwrap()
}

pub fn web(pool: &PgPool) -> Router {
    api::build_live_router(
        AdminAccessConfig::default(),
        None,
        deps(pool, Klien::Web),
        Some(jwt(Klien::Web)),
        1000,
    )
    .unwrap()
}

pub fn token(klien: Klien, id: Uuid, peran: &str, izin: &[&str]) -> String {
    jwt(klien)
        .issue_access_token(
            id.to_string(),
            peran,
            izin.iter().map(|i| (*i).into()).collect(),
            None,
        )
        .unwrap()
}

#[derive(Debug)]
pub struct Balasan {
    pub status: u16,
    pub headers: HeaderMap,
    pub isi: Value,
}

impl Balasan {
    pub fn kode(&self) -> &str {
        self.isi["error"]["code"].as_str().unwrap_or_default()
    }
}

pub async fn minta(
    app: &Router,
    metode: Method,
    path: &str,
    token: Option<&str>,
    header: &[(&str, &str)],
    isi: Option<Value>,
) -> Balasan {
    let mut req = Request::builder()
        .method(metode)
        .uri(path)
        .header("content-type", "application/json")
        .header("x-app-version", "1.4.0")
        .header("x-platform", "android")
        .header("x-device-id", "0190a5b2-7c1e-7000-8000-00000000000a");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    for (nama, nilai) in header {
        req = req.header(*nama, *nilai);
    }
    let badan = isi.map_or_else(Body::empty, |v| Body::from(v.to_string()));
    let resp = app.clone().oneshot(req.body(badan).unwrap()).await.unwrap();
    let (status, headers) = (resp.status().as_u16(), resp.headers().clone());
    let bytes = to_bytes(resp.into_body(), 1 << 22).await.unwrap();
    Balasan {
        status,
        headers,
        isi: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

/// A field officer who agreed to the code of ethics.
pub async fn petugas(pool: &PgPool) -> (Uuid, String) {
    let (id, token) = petugas_baru(pool).await;
    sqlx::query(
        "INSERT INTO persetujuan_kode_etik (user_id, versi) SELECT $1, versi FROM kode_etik WHERE aktif",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
    (id, token)
}

pub async fn petugas_baru(pool: &PgPool) -> (Uuid, String) {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
         VALUES ($1, 'Petugas Rahasia', $2, 'x', 'OPS_MAHASISWA', 'OPERASIONAL', 'AKTIF', 'Uji')",
    )
    .bind(id)
    .bind(format!("uji-{id}@gardainflasi.local"))
    .execute(pool)
    .await
    .unwrap();
    (id, token(Klien::Mobile, id, "OPS_MAHASISWA", IZIN_PETUGAS))
}

/// Codes of a market (radius 400 m) in regency 1171 and of a commodity that only this test uses.
pub async fn tempat(pool: &PgPool) -> (String, String) {
    static NOMOR: AtomicU32 = AtomicU32::new(0);
    let n = NOMOR.fetch_add(1, Ordering::Relaxed);
    let (pasar, komoditas) = (format!("UJI-PSR-{n}"), format!("UJI-KOM-{n}"));
    pasar_baru(pool, &pasar).await;
    sqlx::query(
        "INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari)
         VALUES ($1, 'Komoditas ' || $1, 'kg', 'UJI', 60000, 7)",
    )
    .bind(&komoditas)
    .execute(pool)
    .await
    .unwrap();
    (pasar, komoditas)
}

pub async fn pasar_baru(pool: &PgPool, kode: &str) {
    sqlx::query("INSERT INTO pasar (kode, nama, kabupaten_kode, lat, lng) VALUES ($1, 'Pasar ' || $1, '1171', $2, $3)")
        .bind(kode)
        .bind(LAT)
        .bind(LNG)
        .execute(pool)
        .await
        .unwrap();
}

pub async fn tugas_baru(pool: &PgPool, petugas: Uuid, pasar: &str, komoditas: &[&str], tenggat: &str) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target, dibuat_pada)
         VALUES ('Uji', $1, $2, $3, 'KONSUMEN', NOW() + $4::interval, cardinality($3), NOW() - interval '30 days')
         RETURNING id",
    )
    .bind(pasar)
    .bind(petugas)
    .bind(komoditas)
    .bind(tenggat)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Body of a valid price, recorded `menit` minutes ago in the market itself.
pub fn harga((pasar, komoditas): &(String, String), harga: i64, menit: i64) -> Value {
    json!({
        "local_id": Uuid::new_v4(), "pasar_id": pasar, "komoditas_id": komoditas, "tipe": "ECERAN", "harga": harga,
        "dicatat_pada": chrono::Utc::now() - chrono::Duration::minutes(menit),
        "lat": LAT, "lng": LNG, "akurasi_m": 12.5, "sumber_lokasi": "gps", "ada_foto": false
    })
}

pub async fn kirim(app: &Router, token: &str, isi: &Value) -> Balasan {
    let kunci = isi["local_id"].as_str().unwrap().to_owned();
    minta(
        app,
        Method::POST,
        "/v1/lapangan/harga",
        Some(token),
        &[("idempotency-key", &kunci)],
        Some(isi.clone()),
    )
    .await
}

pub async fn ambil(app: &Router, token: &str, path: &str) -> Balasan {
    minta(app, Method::GET, path, Some(token), &[], None).await
}

pub async fn jumlah_entri(pool: &PgPool, petugas: Uuid) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM entri_harga WHERE petugas_id = $1")
        .bind(petugas)
        .fetch_one(pool)
        .await
        .unwrap()
}

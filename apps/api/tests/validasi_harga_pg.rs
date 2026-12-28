//! Validating prices on the web: the photo evidence in both sizes, and the superadmin who may validate and publish the
//! same entry while the database still refuses everybody else. Needs `TEST_DATABASE_URL`.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use chrono::Utc;
use http::{HeaderMap, Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use object_store_adapter::foto::FotoLokal;
use postgres_primary::{PgConfig, PgOps0510, PgSecondaryOps, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use tower::ServiceExt;
use uuid::Uuid;

/// One red pixel.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

const SEMUA: &[&str] = &["harga.lihat", "harga.input", "harga.validasi", "harga.publikasi"];

async fn pool() -> Option<PgPool> {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return None;
    };
    Some(connect_pool(&PgConfig::new(url)).await.unwrap())
}

fn router(pool: &PgPool) -> Router {
    let foto = Arc::new(FotoLokal::new(std::env::temp_dir().join("garda-uji-validasi")));
    let live = G1LiveDeps {
        ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
        secondary: Some(Arc::new(PgSecondaryOps::new(pool.clone()))),
        lapangan: Some(http_wiring::use_cases::lapangan(pool.clone(), None, foto)),
        ..G1LiveDeps::default()
    };
    build_live_router(AdminAccessConfig::default(), None, live, None, 1000).unwrap()
}

async fn orang(pool: &PgPool, peran: &str, kabupaten: Option<&str>, izin: &[&str]) -> (Uuid, Principal) {
    let id = Uuid::new_v4();
    let lapis = if peran == "ADMIN_SISTEM" { "SISTEM" } else { "OPERASIONAL" };
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, kabupaten_kode)
         VALUES ($1, 'Uji Validasi', $2, 'x', $3::peran, $4::lapis, 'AKTIF', 'Uji', $5)",
    )
    .bind(id)
    .bind(format!("validasi-{id}@gardainflasi.local"))
    .bind(peran)
    .bind(lapis)
    .bind(kabupaten)
    .execute(pool)
    .await
    .unwrap();
    let principal = Principal {
        user_id: id.to_string(),
        role: peran.into(),
        permissions: izin.iter().map(|p| (*p).to_string()).collect(),
        session_id: Some("s-validasi".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    };
    (id, principal)
}

async fn entri(pool: &PgPool, petugas: Uuid) -> i64 {
    sqlx::query_scalar(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, kualitas, petugas_id, dicatat_pada, status)
         VALUES ((SELECT kode FROM komoditas ORDER BY kode LIMIT 1),
                 (SELECT kode FROM pasar WHERE kabupaten_kode = '1171' ORDER BY kode LIMIT 1),
                 'KONSUMEN', 14500, 'kg', 'MEDIUM', $1, NOW(), 'DIAJUKAN') RETURNING id",
    )
    .bind(petugas)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn kirim(app: &Router, mut req: Request<Body>, siapa: &Principal) -> (StatusCode, HeaderMap, Vec<u8>) {
    req.extensions_mut().insert(siapa.clone());
    let resp = app.clone().oneshot(req).await.unwrap();
    let (kepala, isi) = resp.into_parts();
    let isi = to_bytes(isi, 8 * 1024 * 1024).await.unwrap();
    (kepala.status, kepala.headers, isi.to_vec())
}

async fn foto(app: &Router, id: i64, kueri: &str, tag: Option<&str>, siapa: &Principal) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut req = Request::get(format!("/v1/lapangan/harga/{id}/foto{kueri}"));
    if let Some(tag) = tag {
        req = req.header("if-none-match", tag);
    }
    kirim(app, req.body(Body::empty()).unwrap(), siapa).await
}

/// Reason codes of the skipped entries; empty when the action went through.
async fn aksi(app: &Router, action: &str, id: i64, siapa: &Principal) -> Vec<String> {
    let badan = json!({ "action": action, "ids": [id.to_string()], "alasan": "uji validasi" });
    let req = Request::post("/v1/harga/bulk").header("content-type", "application/json");
    let (status, _, isi) = kirim(app, req.body(Body::from(badan.to_string())).unwrap(), siapa).await;
    let isi: Value = serde_json::from_slice(&isi).unwrap();
    assert_eq!(status, StatusCode::OK, "{isi}");
    let rincian = isi["data"]["rincian"].as_array().unwrap().iter();
    rincian.map(|r| r["sebab"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn a_validator_opens_the_photo_small_and_as_it_was_sent() {
    let Some(pool) = pool().await else { return };
    let app = router(&pool);
    let (petugas, p) = orang(&pool, "OPS_MAHASISWA", None, &["harga.input"]).await;
    let (_, validator) = orang(&pool, "OPS_KOORDINATOR", Some("1171"), &["harga.lihat", "harga.validasi"]).await;
    let (_, superadmin) = orang(&pool, "ADMIN_SISTEM", None, SEMUA).await;
    let (_, tetangga) = orang(&pool, "OPS_AGREGATOR", Some("1172"), &["harga.lihat"]).await;
    let id = entri(&pool, petugas).await;
    assert_eq!(foto(&app, id, "?ukuran=thumb", None, &validator).await.0, StatusCode::NOT_FOUND);

    let asli = STANDARD.decode(PNG).unwrap();
    let req = Request::post(format!("/v1/lapangan/harga/{id}/foto")).body(Body::from(asli.clone())).unwrap();
    assert_eq!(kirim(&app, req, &p).await.0, StatusCode::CREATED);

    for siapa in [&validator, &superadmin] {
        for kueri in ["", "?ukuran=asli"] {
            let (status, kepala, isi) = foto(&app, id, kueri, None, siapa).await;
            assert_eq!((status, &kepala["content-type"]), (StatusCode::OK, &"image/png".parse().unwrap()));
            assert_eq!(isi, asli, "byte for byte");
        }
        let (status, kepala, isi) = foto(&app, id, "?ukuran=thumb", None, siapa).await;
        assert_eq!((status, &kepala["content-type"]), (StatusCode::OK, &"image/jpeg".parse().unwrap()));
        assert_eq!(isi[..2], [0xFF, 0xD8]);
        assert_eq!(kepala["cache-control"], "private, no-cache");
        assert_eq!(kepala["x-content-type-options"], "nosniff");

        let tag = kepala["etag"].to_str().unwrap();
        for tag in [tag.to_owned(), format!("W/{tag}")] {
            let (status, _, isi) = foto(&app, id, "?ukuran=thumb", Some(&tag), siapa).await;
            assert_eq!((status, isi.len()), (StatusCode::NOT_MODIFIED, 0));
        }
        assert_eq!(foto(&app, id, "", Some(tag), siapa).await.0, StatusCode::OK, "the sizes have their own tag");
        assert_eq!(foto(&app, id, "", None, &tetangga).await.0, StatusCode::NOT_FOUND);
    }
    let salah = foto(&app, id, "?ukuran=besar", None, &validator).await.0;
    assert!(salah.is_client_error() && salah != StatusCode::NOT_FOUND, "{salah}");
}

#[tokio::test]
async fn only_the_superadmin_validates_and_publishes_the_same_price() {
    let Some(pool) = pool().await else { return };
    let app = router(&pool);
    let (petugas, _) = orang(&pool, "OPS_MAHASISWA", None, &["harga.input"]).await;
    let (admin_id, admin) = orang(&pool, "ADMIN_SISTEM", None, SEMUA).await;
    let (manajer_id, manajer) = orang(&pool, "MANAJER_DATA", None, SEMUA).await;

    let id = entri(&pool, petugas).await;
    assert_eq!(aksi(&app, "publikasi", id, &admin).await, ["status_tidak_sesuai"]);
    assert!(aksi(&app, "validasi", id, &admin).await.is_empty());
    assert!(aksi(&app, "publikasi", id, &admin).await.is_empty());
    let (status, sama): (String, bool) = sqlx::query_as(
        "SELECT status::text, divalidasi_oleh = $2 AND dipublikasi_oleh = $2 FROM entri_harga WHERE id = $1",
    )
    .bind(id)
    .bind(admin_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((status.as_str(), sama), ("DIPUBLIKASI", true));
    let tercatat: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'HARGA_PUBLIKASI' AND aktor_id = $1 AND hasil = 'BERHASIL'
            AND metadata->'rangkap_superadmin' = jsonb_build_array($2::text)",
    )
    .bind(admin_id)
    .bind(id.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(tercatat, 1);

    let id = entri(&pool, petugas).await;
    assert!(aksi(&app, "tolak", id, &admin).await.is_empty());

    // The same permissions do not make another role a superadmin, not even past the application.
    let id = entri(&pool, petugas).await;
    assert!(aksi(&app, "validasi", id, &manajer).await.is_empty());
    assert_eq!(aksi(&app, "publikasi", id, &manajer).await, ["pemisahan_tugas"]);
    let langsung = async |penerbit: Uuid| {
        sqlx::query("UPDATE entri_harga SET status = 'DIPUBLIKASI', dipublikasi_oleh = $2 WHERE id = $1")
            .bind(id)
            .bind(penerbit)
            .execute(&pool)
            .await
            .map_err(|e| e.as_database_error().and_then(|d| d.code().map(|c| c.into_owned())))
            .map(|_| ())
    };
    assert_eq!(langsung(manajer_id).await, Err(Some("23514".into())));
    assert_eq!(langsung(petugas).await, Err(Some("23514".into())), "nor the one who recorded it");
    assert!(aksi(&app, "publikasi", id, &admin).await.is_empty(), "somebody else publishes it");

    // A price the superadmin recorded still needs another pair of eyes.
    let id = entri(&pool, admin_id).await;
    for a in ["validasi", "tolak"] {
        assert_eq!(aksi(&app, a, id, &admin).await, ["pemisahan_tugas"]);
    }
}

#[tokio::test]
async fn the_detail_places_the_market_and_its_geofence() {
    let Some(pool) = pool().await else { return };
    let app = router(&pool);
    let (petugas, _) = orang(&pool, "OPS_MAHASISWA", None, &["harga.input"]).await;
    let (_, admin) = orang(&pool, "ADMIN_SISTEM", None, SEMUA).await;
    let id = entri(&pool, petugas).await;
    let req = Request::get(format!("/v1/harga/{id}")).body(Body::empty()).unwrap();
    let (status, _, isi) = kirim(&app, req, &admin).await;
    let isi: Value = serde_json::from_slice(&isi).unwrap();
    assert_eq!(status, StatusCode::OK, "{isi}");
    let pasar: (f64, f64, i32) = sqlx::query_as(
        "SELECT p.lat, p.lng, p.radius_meter FROM pasar p JOIN entri_harga e ON e.pasar_id = p.kode WHERE e.id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let d = &isi["data"];
    assert_eq!(
        (&d["pasar_lat"], &d["pasar_lng"], &d["pasar_radius_meter"]),
        (&json!(pasar.0), &json!(pasar.1), &json!(pasar.2))
    );
}

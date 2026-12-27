#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Push tokens: acceptance criteria Q1 to Q4 and Q6 of task 14. Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/akun.rs"]
mod bantu;

use axum::Router;
use axum::http::{Method, StatusCode};
use bantu::*;
use harga::transisi::AksiHarga;
use postgres_primary::PgOps0510;
use postgres_primary::ops_secondary::CakupanPeran;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PATH: &str = "/v1/devices/push-token";

fn token_push() -> String {
    format!("uji:{}", Uuid::new_v4())
}

async fn daftar(app: &Router, akses: &str, token: &str) -> (StatusCode, Value) {
    let isi =
        json!({ "token": token, "platform": "android", "device_id": PERANGKAT, "topik": ["HARGA_DITOLAK"] });
    kirim(app, Method::POST, PATH, Some(akses), isi.to_string().into_bytes()).await
}

async fn milik(pool: &PgPool, uid: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT token FROM perangkat_push WHERE pengguna_id = $1")
        .bind(uid)
        .fetch_all(pool)
        .await
        .unwrap()
}

/// All phones of these tests send one device id, so the tests must not run at the same time.
static GILIRAN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn a_phone_has_one_token_and_belongs_to_one_account_pg() {
    let Some(pool) = pool().await else { return };
    let _giliran = GILIRAN.lock().await;
    let app = mobile(&pool, None);
    let ((a, email_a), (b, email_b)) = (akun(&pool).await, akun(&pool).await);
    let (akses_a, _) = masuk(&app, &email_a).await;
    let (lama, baru) = (token_push(), token_push());

    let (status, isi) = daftar(&app, &akses_a, &lama).await;
    assert_eq!(status, StatusCode::CREATED, "{isi}");
    let id = isi["data"]["id"].as_str().unwrap().to_owned();
    let (status, isi) = daftar(&app, &akses_a, &baru).await;
    assert_eq!(
        (status, isi["data"]["id"].as_str()),
        (StatusCode::OK, Some(id.as_str()))
    );
    assert_eq!(milik(&pool, a).await, std::slice::from_ref(&baru));

    // Somebody else signs in on the same phone.
    let (akses_b, _) = masuk(&app, &email_b).await;
    let hapus = |akses: String, id: String| {
        let app = app.clone();
        async move {
            kirim(
                &app,
                Method::DELETE,
                &format!("{PATH}/{id}"),
                Some(&akses),
                vec![],
            )
            .await
            .0
        }
    };
    assert_eq!(
        hapus(akses_b.clone(), id.clone()).await,
        StatusCode::NOT_FOUND,
        "of another account"
    );
    let (status, isi) = daftar(&app, &akses_b, &baru).await;
    assert_eq!(status, StatusCode::CREATED, "{isi}");
    assert!(
        milik(&pool, a).await.is_empty(),
        "nothing for the old account reaches this phone"
    );
    assert_eq!(milik(&pool, b).await, [baru]);

    let id = isi["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(hapus(akses_b.clone(), id.clone()).await, StatusCode::NO_CONTENT);
    assert_eq!(hapus(akses_b, id).await, StatusCode::NOT_FOUND);
    let jejak: Vec<String> = sqlx::query_scalar(
        "SELECT aksi FROM audit_log WHERE aktor_id = $1 AND entitas = 'perangkat_push' ORDER BY id",
    )
    .bind(b)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(jejak, ["PUSH_DAFTAR", "PUSH_HAPUS"]);
}

#[tokio::test]
async fn a_session_that_ends_takes_its_token_along_pg() {
    let Some(pool) = pool().await else { return };
    let _giliran = GILIRAN.lock().await;
    let (app, web) = (mobile(&pool, None), web(&pool));
    let (uid, email) = akun(&pool).await;

    let (akses, segar) = masuk(&app, &email).await;
    daftar(&app, &akses, &token_push()).await;
    let (_, isi) = refresh(&app, &segar).await;
    assert_eq!(milik(&pool, uid).await.len(), 1, "a refreshed session keeps it");
    let akses = isi["data"]["access_token"].as_str().unwrap().to_owned();
    let keluar = kirim(
        &app,
        Method::POST,
        "/v1/auth/logout",
        Some(&akses),
        b"{}".to_vec(),
    )
    .await;
    assert!(keluar.0.is_success(), "{keluar:?}");
    assert!(milik(&pool, uid).await.is_empty());
    let (status, _) = daftar(&app, &akses, &token_push()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Signed out from the browser.
    let (akses, _) = masuk(&app, &email).await;
    daftar(&app, &akses, &token_push()).await;
    let (akses_web, _) = {
        let isi = json!({ "email": email, "password": SANDI });
        let (_, isi) = post(&web, "/v1/auth/login", isi).await;
        (
            isi["data"]["access_token"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            (),
        )
    };
    let lain = kirim(
        &web,
        Method::POST,
        "/v1/auth/sessions/revoke-others",
        Some(&akses_web),
        b"{}".to_vec(),
    )
    .await;
    assert!(lain.0.is_success(), "{lain:?}");
    assert!(milik(&pool, uid).await.is_empty());
}

#[tokio::test]
async fn invalid_registrations_are_refused_pg() {
    let Some(pool) = pool().await else { return };
    let _giliran = GILIRAN.lock().await;
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let (akses, _) = masuk(&app, &email).await;
    let benar = json!({ "token": "t", "platform": "ios", "device_id": PERANGKAT, "topik": [] });
    for (medan, nilai) in [
        ("token", json!(" ")),
        ("token", json!("a b")),
        ("platform", json!("web")),
        ("device_id", json!(Uuid::new_v4())),
        ("topik", json!(["PROMO"])),
    ] {
        let mut isi = benar.clone();
        isi[medan] = nilai;
        let (status, isi) = kirim(
            &app,
            Method::POST,
            PATH,
            Some(&akses),
            isi.to_string().into_bytes(),
        )
        .await;
        assert_eq!(
            (status, kode(&isi)),
            (StatusCode::BAD_REQUEST, "VALIDASI_GAGAL"),
            "{medan}"
        );
        assert!(isi.to_string().contains(medan), "{isi}");
    }
    assert!(milik(&pool, uid).await.is_empty());
    let tanpa = kirim(&app, Method::POST, PATH, None, benar.to_string().into_bytes()).await;
    assert_eq!(tanpa.0, StatusCode::UNAUTHORIZED);
}

async fn peristiwa(pool: &PgPool, uid: Uuid) -> Vec<(String, Value)> {
    sqlx::query_as(
        "SELECT event_type, payload->'rujukan' FROM outbox WHERE payload->>'pengguna_id' = $1 ORDER BY id",
    )
    .bind(uid.to_string())
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn many_rejections_are_one_event_and_a_refused_one_is_none_pg() {
    let Some(pool) = pool().await else { return };
    let ((petugas, _), (validator, _)) = (akun(&pool).await, akun(&pool).await);
    let tanda = Uuid::new_v4().simple().to_string();
    let kode = format!("UJI-{}", &tanda[..12]);
    sqlx::query(
        "INSERT INTO pasar (kode, nama, kabupaten_kode, lat, lng) VALUES ($1, $1, '1171', 5.55, 95.32)",
    )
    .bind(&kode)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO komoditas (kode, nama, satuan, kategori, harga_acuan, shelf_life_hari) VALUES ($1, $1, 'kg', 'UJI', 1, 7)",
    )
    .bind(&kode)
    .execute(&pool)
    .await
    .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, dicatat_pada)
         SELECT $1, $1, 'KONSUMEN', 1000, 'kg', $2, NOW() FROM generate_series(1, 3) RETURNING id",
    )
    .bind(&kode)
    .bind(petugas)
    .fetch_all(&pool)
    .await
    .unwrap();
    let ops = PgOps0510::new(pool.clone());
    let semua = CakupanPeran {
        semua: true,
        kabupaten_kode: None,
        pemilik_id: None,
    };
    let tolak = async |ids: &[i64], oleh, alasan| {
        ops.bulk_harga_tx(ids, AksiHarga::Tolak, oleh, &semua, alasan, None)
            .await
    };
    // The database refuses a rejection without a reason, so the event is undone with it.
    assert!(tolak(&ids, validator, None).await.is_err());
    assert_eq!(peristiwa(&pool, petugas).await, []);
    tolak(&ids[..2], validator, Some("uji")).await.unwrap();
    tolak(&ids[..2], validator, Some("uji")).await.unwrap();
    let harap = json!([ids[0].to_string(), ids[1].to_string()]);
    assert_eq!(
        peristiwa(&pool, petugas).await,
        [("HARGA_DITOLAK".to_owned(), harap)]
    );
}

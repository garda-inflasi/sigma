#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Profile, password and second step of the signed-in account. Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/akun.rs"]
mod bantu;

use axum::Router;
use axum::http::{HeaderMap, Method, StatusCode};
use security::totp::hotp_code;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use bantu::{SANDI, akun, kirim_lengkap, kode, masuk, mobile, pool, post, refresh, ubah, web};

const SANDI_BARU: &str = "SandiBaru#2027";
const PASSWORD: &str = "/v1/auth/change-password";
const SETUP: &str = "/v1/auth/mfa/setup";
const VERIFY: &str = "/v1/auth/mfa/verify";
const CADANGAN: &str = "/v1/auth/mfa/backup-codes";
const DISABLE: &str = "/v1/auth/mfa/disable";

/// Send a JSON body as the owner of `token`.
async fn minta(
    app: &Router,
    metode: Method,
    path: &str,
    token: &str,
    isi: Value,
) -> (StatusCode, HeaderMap, Value) {
    kirim_lengkap(app, metode, path, Some(token), isi.to_string().into_bytes()).await
}

async fn kirim(app: &Router, path: &str, token: &str, isi: Value) -> (u16, String, Value) {
    let (status, _, isi) = minta(app, Method::POST, path, token, isi).await;
    (status.as_u16(), kode(&isi).to_owned(), isi)
}

async fn saya(app: &Router, token: &str) -> (StatusCode, Value) {
    let (status, _, isi) = minta(app, Method::GET, "/v1/auth/me", token, Value::Null).await;
    (status, isi)
}

async fn hitung(pool: &PgPool, sql: &str, uid: Uuid) -> i64 {
    sqlx::query_scalar(sql).bind(uid).fetch_one(pool).await.unwrap()
}

async fn jejak(pool: &PgPool, uid: Uuid, aksi: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_log WHERE aktor_id = $1 AND aksi = $2")
        .bind(uid)
        .bind(aksi)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn is_tanpa_cache(header: &HeaderMap) -> bool {
    header["cache-control"].to_str().unwrap().contains("no-store")
}

fn otp(rahasia_base32: &str, geser: i64) -> String {
    let polos = security::totp::decode_stored_secret(rahasia_base32).unwrap();
    hotp_code(&polos, (chrono::Utc::now().timestamp() / 30 + geser) as u64)
}

#[tokio::test]
async fn the_profile_lists_the_rights_that_are_enforced_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    ubah(
        &pool,
        "INSERT INTO persetujuan_kode_etik (user_id, versi) SELECT $1, versi FROM kode_etik WHERE aktif",
        uid,
    )
    .await;
    let (akses, _) = masuk(&app, &email).await;
    let (status, isi) = saya(&app, &akses).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let d = &isi["data"];
    assert_eq!((&d["id"], &d["email"]), (&json!(uid), &json!(email)));
    assert_eq!(d["peran"]["kode"], "OPS_MAHASISWA");
    assert!(d["peran"]["label"].as_str().is_some_and(|l| l != "OPS_MAHASISWA"));
    assert!(d["kode_etik_versi_disetujui"].is_string());
    let ada = |d: &Value, izin: &str| d["izin"].as_array().unwrap().iter().any(|i| i == izin);
    assert!(ada(d, "harga.input") && !ada(d, "harga.validasi"), "{d}");

    // Another role: the old token is refused, and the new one goes with the new rights.
    ubah(
        &pool,
        "UPDATE pengguna SET peran = 'STRATEGIS_BPS', lapis = 'STRATEGIS' WHERE id = $1",
        uid,
    )
    .await;
    let (akses, _) = masuk(&app, &email).await;
    let d = saya(&app, &akses).await.1;
    assert_eq!(d["data"]["peran"]["kode"], "STRATEGIS_BPS");
    assert!(!ada(&d["data"], "harga.input"), "{d}");
    let (status, ..) = minta(&app, Method::GET, "/v1/harga/saya", &akses, Value::Null).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn only_name_and_phone_can_be_changed_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let (akses, _) = masuk(&app, &email).await;
    let patch = async |isi: Value| {
        let (status, _, isi) = minta(&app, Method::PATCH, "/v1/auth/me", &akses, isi).await;
        (status.as_u16(), isi)
    };
    let (status, isi) = patch(json!({ "nama": " Nama Baru ", "telepon": "0812-3456-7890" })).await;
    assert_eq!(status, 200, "{isi}");
    assert_eq!(
        (&isi["data"]["nama"], &isi["data"]["telepon"]),
        (&json!("Nama Baru"), &json!("+6281234567890"))
    );
    assert_eq!(jejak(&pool, uid, "UPDATE_PROFIL").await, 1);
    let nomor: String = sqlx::query_scalar(
        "SELECT sesudah->>'telepon' FROM audit_log WHERE aktor_id = $1 AND aksi = 'UPDATE_PROFIL'",
    )
    .bind(uid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(nomor.contains('*'), "{nomor}");

    for (isi, status, galat) in [
        (json!({ "telepon": "+62012345678" }), 422, "TELEPON_TIDAK_VALID"),
        (json!({ "telepon": "12345" }), 422, "TELEPON_TIDAK_VALID"),
        (json!({ "nama": "ab" }), 422, "NAMA_TIDAK_VALID"),
        (
            json!({ "nama": "Sah Saja", "peran": "SUPERADMIN" }),
            400,
            "VALIDASI_GAGAL",
        ),
        (json!({ "email": "lain@example.com" }), 400, "VALIDASI_GAGAL"),
        (json!({}), 400, "VALIDASI_GAGAL"),
    ] {
        let (s, jawab) = patch(isi).await;
        assert_eq!((s, kode(&jawab)), (status, galat), "{jawab}");
    }
    let (_, isi) = patch(json!({ "telepon": "" })).await;
    assert_eq!(
        (&isi["data"]["nama"], &isi["data"]["telepon"]),
        (&json!("Nama Baru"), &Value::Null)
    );
}

#[tokio::test]
async fn a_new_password_keeps_this_phone_and_signs_out_the_others_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let (_, lain) = masuk(&app, &email).await;
    let (akses_web, _) = masuk(&web(&pool), &email).await;
    let (akses, lama) = masuk(&app, &email).await;
    let ganti = async |akses: &str, lama: &str, baru: &str| {
        kirim(
            &app,
            PASSWORD,
            akses,
            json!({ "password_lama": lama, "password_baru": baru }),
        )
        .await
    };
    for (dari, ke, galat) in [
        ("Salah#2026xx", SANDI_BARU, "PASSWORD_LAMA_SALAH"),
        (SANDI, "lemah", "PASSWORD_LEMAH"),
        (SANDI, SANDI, "PASSWORD_SAMA"),
    ] {
        let (status, k, isi) = ganti(&akses, dari, ke).await;
        assert_eq!((status, k.as_str()), (422, galat), "{isi}");
    }
    assert_eq!(
        hitung(
            &pool,
            "SELECT COUNT(DISTINCT family_id) FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL",
            uid
        )
        .await,
        3
    );

    let badan = json!({ "password_lama": SANDI, "password_baru": SANDI_BARU });
    let (status, header, isi) = minta(&app, Method::POST, PASSWORD, &akses, badan).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert!(is_tanpa_cache(&header));
    let baru = isi["data"]["access_token"].as_str().unwrap();
    assert_eq!(saya(&app, baru).await.0, StatusCode::OK);
    let web = kirim_lengkap(
        &web(&pool),
        Method::GET,
        "/v1/auth/me",
        Some(&akses_web),
        Vec::new(),
    )
    .await;
    assert_eq!(web.0, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh(&app, &lain).await.0, StatusCode::UNAUTHORIZED);
    let token = isi["data"]["refresh_token"].as_str().unwrap();
    assert_eq!(refresh(&app, token).await.0, StatusCode::OK);
    assert_eq!(jejak(&pool, uid, "CHANGE_PASSWORD").await, 1);
    // An answer that got lost: no new refresh token for the old one, and after the grace for parallel calls nothing.
    let (_, isi) = refresh(&app, &lama).await;
    assert_eq!(isi["data"].get("refresh_token"), None, "{isi}");
    let tua = "UPDATE refresh_tokens SET rotated_at = rotated_at - INTERVAL '1 minute' WHERE user_id = $1 AND rotated_at IS NOT NULL";
    ubah(&pool, tua, uid).await;
    assert_eq!(refresh(&app, &lama).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn guessing_the_password_of_an_open_session_is_limited_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    ubah(&pool, "UPDATE pengguna SET mfa_aktif = TRUE WHERE id = $1", uid).await;
    ubah(
        &pool,
        "INSERT INTO mfa_kode_cadangan (user_id, kode_hash) VALUES ($1, 'x')",
        uid,
    )
    .await;
    ubah(&pool, "UPDATE pengguna SET mfa_aktif = FALSE WHERE id = $1", uid).await;
    let (akses, _) = masuk(&app, &email).await;
    ubah(&pool, "UPDATE pengguna SET mfa_aktif = TRUE WHERE id = $1", uid).await;
    // The three routes share one count.
    for path in [CADANGAN, DISABLE, CADANGAN, DISABLE] {
        let (status, k, isi) = kirim(&app, path, &akses, json!({ "password": "Salah#2026xx" })).await;
        assert_eq!((status, k.as_str()), (422, "PASSWORD_SALAH"), "{isi}");
    }
    let badan = json!({ "password_lama": "Salah#2026xx", "password_baru": SANDI_BARU });
    assert_eq!(
        kirim(&app, PASSWORD, &akses, badan).await.1,
        "PASSWORD_LAMA_SALAH"
    );
    let badan = json!({ "password_lama": SANDI, "password_baru": SANDI_BARU });
    let (status, header, _) = minta(&app, Method::POST, PASSWORD, &akses, badan).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(header.contains_key("retry-after"));
    assert_eq!(
        kirim(&app, DISABLE, &akses, json!({ "password": SANDI })).await.0,
        429
    );
    let tetap = "SELECT COUNT(*) FROM mfa_kode_cadangan k JOIN pengguna p ON p.id = k.user_id
                  WHERE p.id = $1 AND p.mfa_aktif AND k.kode_hash = 'x'";
    assert_eq!(hitung(&pool, tetap, uid).await, 1);
    // Signing in is counted apart: an open session cannot lock the owner out.
    let isi = json!({ "email": email, "password": SANDI });
    assert_eq!(post(&app, "/v1/auth/login", isi).await.0, StatusCode::OK);
}

#[tokio::test]
async fn the_second_step_is_on_only_after_a_first_code_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let (_, lain) = masuk(&app, &email).await;
    let (akses, _) = masuk(&app, &email).await;
    let (status, k, _) = kirim(&app, VERIFY, &akses, json!({ "code": "123456" })).await;
    assert_eq!((status, k.as_str()), (422, "MFA_BELUM_DISIAPKAN"));
    assert_eq!(
        kirim(&app, CADANGAN, &akses, json!({ "password": SANDI }))
            .await
            .1,
        "MFA_BELUM_AKTIF"
    );

    let siapkan = async || {
        let (status, header, isi) = minta(&app, Method::POST, SETUP, &akses, json!({})).await;
        assert_eq!(status, StatusCode::OK, "{isi}");
        assert!(is_tanpa_cache(&header));
        let d = &isi["data"];
        let secret = d["secret"].as_str().unwrap().to_owned();
        assert!(d["qr_svg"].as_str().unwrap().contains("<svg"));
        assert!(
            d["otpauth_url"]
                .as_str()
                .unwrap()
                .contains(&format!("secret={secret}"))
        );
        secret
    };
    let (pertama, rahasia) = (siapkan().await, siapkan().await);
    assert_ne!(pertama, rahasia);
    let tersimpan: String = sqlx::query_scalar("SELECT mfa_secret FROM pengguna WHERE id = $1")
        .bind(uid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!tersimpan.contains(&rahasia), "stored sealed");
    assert_eq!(saya(&app, &akses).await.1["data"]["mfa_aktif"], false);
    let (status, k, _) = kirim(&app, VERIFY, &akses, json!({ "code": otp(&pertama, 0) })).await;
    assert_eq!(
        (status, k.as_str()),
        (422, "MFA_KODE_SALAH"),
        "the replaced secret"
    );

    let kode_pertama = otp(&rahasia, 0);
    let (status, header, isi) = minta(
        &app,
        Method::POST,
        VERIFY,
        &akses,
        json!({ "code": kode_pertama }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert!(is_tanpa_cache(&header));
    let lama = isi["data"]["backup_codes"].as_array().unwrap().clone();
    assert_eq!(lama.len(), 10);
    let akses = isi["data"]["sesi"]["access_token"].as_str().unwrap().to_owned();
    let d = saya(&app, &akses).await.1;
    assert_eq!(
        (&d["data"]["mfa_aktif"], &d["data"]["kode_cadangan_tersisa"]),
        (&json!(true), &json!(10))
    );
    assert_eq!(refresh(&app, &lain).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(kirim(&app, SETUP, &akses, json!({})).await.1, "MFA_SUDAH_AKTIF");
    assert_eq!(
        kirim(&app, VERIFY, &akses, json!({ "code": otp(&rahasia, 1) }))
            .await
            .0,
        409
    );

    // The code that switched it on does not also sign in, and new backup codes replace the old ones.
    let (status, _, isi) = kirim(&app, CADANGAN, &akses, json!({ "password": SANDI })).await;
    assert_eq!(status, 200, "{isi}");
    let baru = isi["data"]["backup_codes"].as_array().unwrap().clone();
    let isi = post(
        &app,
        "/v1/auth/login",
        json!({ "email": email, "password": SANDI }),
    )
    .await
    .1;
    let tantangan = &isi["data"]["mfa_token"];
    for (badan, diterima) in [
        (json!({ "mfa_token": tantangan, "code": kode_pertama }), false),
        (json!({ "mfa_token": tantangan, "backup_code": lama[0] }), false),
        (json!({ "mfa_token": tantangan, "backup_code": baru[0] }), true),
    ] {
        let (status, isi) = post(&app, "/v1/auth/mfa/validate", badan).await;
        assert_eq!(status == StatusCode::OK, diterima, "{isi}");
    }

    let wajib = |v: bool| format!("UPDATE pengguna SET mfa_wajib = {v} WHERE id = $1");
    ubah(&pool, &wajib(true), uid).await;
    let sandi = json!({ "password": SANDI });
    let (status, k, _) = kirim(&app, DISABLE, &akses, sandi.clone()).await;
    assert_eq!((status, k.as_str()), (422, "MFA_DIWAJIBKAN"));
    ubah(&pool, &wajib(false), uid).await;
    assert_eq!(kirim(&app, DISABLE, &akses, sandi).await.0, 204);
    let sisa = "SELECT COUNT(*) FROM pengguna p WHERE p.id = $1 AND (p.mfa_aktif OR p.mfa_secret IS NOT NULL
                  OR EXISTS (SELECT 1 FROM mfa_kode_cadangan k WHERE k.user_id = p.id))";
    assert_eq!(hitung(&pool, sisa, uid).await, 0);
    let jumlah = [("MFA_SETUP", 2), ("MFA_VERIFY", 2), ("MFA_DISABLE", 1)];
    for (aksi, n) in jumlah {
        assert_eq!(jejak(&pool, uid, aksi).await, n, "{aksi}");
    }
}

#[tokio::test]
async fn five_wrong_first_codes_are_the_limit_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (_, email) = akun(&pool).await;
    let (akses, _) = masuk(&app, &email).await;
    let (_, _, isi) = kirim(&app, SETUP, &akses, json!({})).await;
    let rahasia = isi["data"]["secret"].as_str().unwrap();
    for _ in 0..5 {
        assert_eq!(
            kirim(&app, VERIFY, &akses, json!({ "code": "abcdef" })).await.1,
            "MFA_KODE_SALAH"
        );
    }
    assert_eq!(
        kirim(&app, VERIFY, &akses, json!({ "code": otp(rahasia, 0) }))
            .await
            .0,
        429
    );
}

#[tokio::test]
async fn forced_steps_can_be_finished_from_their_gate_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    ubah(
        &pool,
        "UPDATE pengguna SET wajib_ganti_password = TRUE, mfa_wajib = TRUE WHERE id = $1",
        uid,
    )
    .await;
    let (akses, _) = masuk(&app, &email).await;
    let d = saya(&app, &akses).await.1;
    assert_eq!(
        (&d["data"]["wajib_ganti_password"], &d["data"]["wajib_setup_mfa"]),
        (&json!(true), &json!(true))
    );
    let badan = json!({ "password_lama": SANDI, "password_baru": SANDI_BARU });
    let (status, _, isi) = kirim(&app, PASSWORD, &akses, badan).await;
    assert_eq!(
        (status, &isi["data"]["wajib_setup_mfa"]),
        (200, &json!(true)),
        "{isi}"
    );
    let akses = isi["data"]["access_token"].as_str().unwrap();
    let (status, _, isi) = kirim(&app, SETUP, akses, json!({})).await;
    assert_eq!(status, 200, "{isi}");
    let badan = json!({ "code": otp(isi["data"]["secret"].as_str().unwrap(), 0) });
    let (status, _, isi) = kirim(&app, VERIFY, akses, badan).await;
    assert_eq!(status, 200, "{isi}");
    let akses = isi["data"]["sesi"]["access_token"].as_str().unwrap();
    let (status, ..) = minta(&app, Method::GET, "/v1/harga/saya", akses, Value::Null).await;
    assert_eq!(status, StatusCode::OK);
}

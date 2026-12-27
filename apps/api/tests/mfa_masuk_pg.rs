#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Second login step for accounts enrolled on the former Go API and on this one.
//! Needs `TEST_DATABASE_URL`; skipped without it.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::{Extension, Router};
use http_api::G1LiveDeps;
use http_wiring::use_cases::lengkapi;
use postgres_primary::{PgAuthOps, PgDomainRepo};
use security::jwt::JwtManager;
use security::keyring::Keyring;
use security::qr::encode_base32_nopad;
use security::sha256_hex;
use security::totp::{encode_secret_b64, hotp_code};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const SECRET: &[u8] = b"12345678901234567890";

async fn submit(app: &Router, token: &str, code: &str) -> (StatusCode, Value) {
    let req = Request::post("/v1/auth/mfa/validate")
        .header("content-type", "application/json")
        .body(Body::from(json!({ "mfa_token": token, "code": code }).to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn create_user(pool: &PgPool, sealed: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, mfa_aktif,
                               mfa_wajib, mfa_secret)
         VALUES ($1, 'Uji MFA', $2, 'x', 'OPS_MAHASISWA', 'OPERASIONAL', 'AKTIF', 'Uji', true, false, $3)",
    )
    .bind(id)
    .bind(format!("uji-mfa-{id}@gardainflasi.local"))
    .bind(sealed)
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn add_backup_code(pool: &PgPool, id: Uuid, hashed_text: &str) {
    sqlx::query("INSERT INTO mfa_kode_cadangan (user_id, kode_hash) VALUES ($1, $2)")
        .bind(id)
        .bind(sha256_hex(hashed_text.as_bytes()))
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn accounts_of_both_apis_pass_the_second_login_step_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let jwt = Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b"));
    let keyring = Arc::new(Keyring::from_env("", false).unwrap());
    let app = http_api::auth::routes().layer(Extension(lengkapi(G1LiveDeps {
        domain: Some(Arc::new(PgDomainRepo::new(pool.clone()))),
        auth_ops: Some(Arc::new(PgAuthOps::new(pool.clone()))),
        jwt: Some(jwt.clone()),
        keyring: Some(keyring.clone()),
        ..G1LiveDeps::default()
    })));

    let from_go = create_user(&pool, &keyring.seal(&encode_base32_nopad(SECRET)).unwrap()).await;
    let from_rust = create_user(&pool, &keyring.seal(&encode_secret_b64(SECRET)).unwrap()).await;
    let legacy_id = format!("uji-{from_go}");
    sqlx::query("INSERT INTO pengguna_id_lama (id, id_lama) VALUES ($1, $2)")
        .bind(from_go)
        .bind(&legacy_id)
        .execute(&pool)
        .await
        .unwrap();
    add_backup_code(&pool, from_go, &format!("{from_go}:ABCDEFGH23")).await;
    add_backup_code(&pool, from_go, &format!("{legacy_id}:JKMNPQRS45")).await;
    add_backup_code(&pool, from_rust, "0a1b2c3d4e").await;

    let mut results = Vec::new();
    for id in [from_go, from_rust] {
        let token = jwt.issue_mfa_challenge_token(id.to_string(), "OPS_MAHASISWA", "password").unwrap();
        let code = hotp_code(SECRET, (chrono::Utc::now().timestamp() / 30) as u64);
        results.push(("otp", submit(&app, &token, &code).await, StatusCode::OK));
        results.push(("otp dipakai ulang", submit(&app, &token, &code).await, StatusCode::UNAUTHORIZED));
        // The web sends backup codes in upper case; dashes are part of the displayed Go code.
        let codes: &[&str] =
            if id == from_go { &["ABCDE-FGH23", "JKMNP-QRS45"] } else { &["0A1B2C3D4E"] };
        for code in codes {
            results.push(("cadangan", submit(&app, &token, code).await, StatusCode::OK));
            results.push(("cadangan dipakai ulang", submit(&app, &token, code).await, StatusCode::UNAUTHORIZED));
        }
    }
    let expired = submit(&app, "token-basi", "123456").await;

    for id in [from_go, from_rust] {
        for sql in [
            "DELETE FROM mfa_kode_cadangan WHERE user_id = $1",
            "DELETE FROM refresh_tokens WHERE user_id = $1",
            "DELETE FROM login_attempts WHERE user_id = $1",
            "DELETE FROM pengguna_id_lama WHERE id = $1",
            "DELETE FROM pengguna WHERE id = $1",
        ] {
            sqlx::query(sql).bind(id).execute(&pool).await.unwrap();
        }
    }
    for (step, (status, body), expected) in results {
        assert_eq!(status, expected, "{step}: {body}");
    }
    assert_eq!(expired.0, StatusCode::UNAUTHORIZED);
    assert!(expired.1.to_string().contains("masuk ulang"), "{}", expired.1);
}

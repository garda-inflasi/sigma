#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Enrolling a device and signing in with it, against an authenticator made of a P-256 key.
//! Needs `TEST_DATABASE_URL`; skipped without it.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::{Extension, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use http_api::G1LiveDeps;
use http_wiring::use_cases::lengkapi;
use kernel::Principal;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use passkey_adapter::PasskeyAdapter;
use postgres_primary::{PgAuthOps, PgDomainRepo};
use security::jwt::JwtManager;
use security::password::hash_password;
use security::sha256_hex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const ORIGIN: &str = "https://app.uji.id";
const PASSWORD: &str = "SandiUji#2026";
const PRESENT: u8 = 0x01;
const VERIFIED: u8 = 0x04;
const HAS_KEY: u8 = 0x40;

/// A laptop with one key.
struct Device {
    key: SigningKey,
    id: Vec<u8>,
    user: Vec<u8>,
}

fn client_data(kind: &str, options: &Value, origin: &str) -> Vec<u8> {
    json!({ "type": kind, "challenge": options["challenge"], "origin": origin, "crossOrigin": false })
        .to_string()
        .into_bytes()
}

fn auth_data(flags: u8, counter: u32) -> Vec<u8> {
    let mut d = Sha256::digest(b"app.uji.id").to_vec();
    d.push(flags);
    d.extend(counter.to_be_bytes());
    d
}

impl Device {
    fn new(seed: u8) -> Self {
        Self { key: SigningKey::from_slice(&[seed; 32]).unwrap(), id: vec![seed; 32], user: Vec::new() }
    }

    fn create(&mut self, options: &Value, flags: u8) -> Value {
        self.user = B64.decode(options["user"]["id"].as_str().unwrap()).unwrap();
        let mut data = auth_data(flags | HAS_KEY, 0);
        data.extend([0; 16]);
        data.extend(u16::try_from(self.id.len()).unwrap().to_be_bytes());
        data.extend(&self.id);
        let point = self.key.verifying_key().to_sec1_point(false);
        data.extend([0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20]);
        data.extend(&point.as_bytes()[1..33]);
        data.extend([0x22, 0x58, 0x20]);
        data.extend(&point.as_bytes()[33..65]);
        let mut object = vec![0xa3, 0x63];
        object.extend(b"fmt");
        object.push(0x64);
        object.extend(b"none");
        object.push(0x67);
        object.extend(b"attStmt");
        object.extend([0xa0, 0x68]);
        object.extend(b"authData");
        object.extend([0x58, u8::try_from(data.len()).unwrap()]);
        object.extend(data);
        let id = B64.encode(&self.id);
        json!({ "id": id, "rawId": id, "type": "public-key", "response": {
            "attestationObject": B64.encode(object),
            "clientDataJSON": B64.encode(client_data("webauthn.create", options, ORIGIN)),
        } })
    }

    fn sign(&self, options: &Value, flags: u8, counter: u32, origin: &str) -> Value {
        let (data, client) = (auth_data(flags, counter), client_data("webauthn.get", options, origin));
        let signature: Signature = self.key.sign(&[data.as_slice(), &Sha256::digest(&client)].concat());
        let id = B64.encode(&self.id);
        json!({ "id": id, "rawId": id, "type": "public-key", "response": {
            "authenticatorData": B64.encode(data), "clientDataJSON": B64.encode(client),
            "signature": B64.encode(signature.to_der().as_bytes()), "userHandle": B64.encode(&self.user),
        } })
    }
}

struct Client {
    app: Router,
    principal: Principal,
}

impl Client {
    async fn send(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(method)
            .uri(format!("/v1/auth/{path}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        req.extensions_mut().insert(self.principal.clone());
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn enrol(&self, device: &mut Device, flags: u8) -> (StatusCode, Value) {
        let (status, start) = self.send(Method::POST, "passkey/daftar/mulai", json!({ "password": PASSWORD })).await;
        assert_eq!(status, StatusCode::OK, "{start}");
        let answer = device.create(&start["data"]["opsi"], flags);
        let body = json!({ "tantangan": start["data"]["tantangan"], "kredensial": answer, "nama": "Chrome di macOS" });
        self.send(Method::POST, "passkey/daftar/selesai", body).await
    }

    async fn start_login(&self) -> Value {
        let (status, start) = self.send(Method::POST, "passkey/masuk/mulai", json!({})).await;
        assert_eq!(status, StatusCode::OK, "{start}");
        start["data"].clone()
    }

    async fn login(&self, device: &Device, flags: u8, counter: u32, origin: &str) -> (StatusCode, Value) {
        let start = self.start_login().await;
        let answer = device.sign(&start["opsi"], flags, counter, origin);
        let body = json!({ "tantangan": start["tantangan"], "kredensial": answer });
        self.send(Method::POST, "passkey/masuk/selesai", body).await
    }
}

async fn create_user(pool: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga, mfa_aktif, mfa_wajib)
         VALUES ($1, 'Uji Passkey', $2, $3, 'OPS_MAHASISWA', 'OPERASIONAL', 'AKTIF', 'Uji', true, true)",
    )
    .bind(id)
    .bind(format!("uji-passkey-{id}@gardainflasi.local"))
    .bind(hash_password(PASSWORD).unwrap())
    .execute(pool)
    .await
    .unwrap();
    id
}

async fn setup() -> Option<(PgPool, Client, Client)> {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return None;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let app = http_api::auth::routes().layer(Extension(lengkapi(G1LiveDeps {
        domain: Some(Arc::new(PgDomainRepo::new(pool.clone()))),
        auth_ops: Some(Arc::new(PgAuthOps::new(pool.clone()))),
        jwt: Some(Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b"))),
        passkey: Some(Arc::new(PasskeyAdapter::new(ORIGIN).unwrap())),
        ..G1LiveDeps::default()
    })));
    let client = |id: Uuid| Client {
        app: app.clone(),
        principal: Principal {
            user_id: id.to_string(),
            role: "OPS_MAHASISWA".into(),
            permissions: Vec::new(),
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: chrono::Utc::now(),
        },
    };
    let (owner, other) = (client(create_user(&pool).await), client(create_user(&pool).await));
    Some((pool, owner, other))
}

const OK: u8 = PRESENT | VERIFIED;

#[tokio::test]
async fn only_an_enrolled_and_verified_device_signs_in_pg() {
    let Some((pool, owner, other)) = setup().await else { return };
    let mut laptop = Device::new(7);

    // Not enrolled yet.
    laptop.user = Uuid::parse_str(&owner.principal.user_id).unwrap().as_bytes().to_vec();
    assert_eq!(owner.login(&laptop, OK, 1, ORIGIN).await.0, StatusCode::UNAUTHORIZED);

    // Enrolling needs the password, a finger, and the account that started it.
    let (status, _) = owner.send(Method::POST, "passkey/daftar/mulai", json!({ "password": "salah" })).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(owner.enrol(&mut laptop, PRESENT).await.0, StatusCode::BAD_REQUEST);
    let (_, start) = owner.send(Method::POST, "passkey/daftar/mulai", json!({ "password": PASSWORD })).await;
    let body = json!({ "tantangan": start["data"]["tantangan"], "kredensial": laptop.create(&start["data"]["opsi"], OK) });
    assert_eq!(other.send(Method::POST, "passkey/daftar/selesai", body).await.0, StatusCode::BAD_REQUEST);
    let (status, passkey) = owner.enrol(&mut laptop, OK).await;
    assert_eq!(status, StatusCode::OK, "{passkey}");

    // The account has a second step, which a verified device already covers.
    let start = owner.start_login().await;
    let answer = laptop.sign(&start["opsi"], OK, 1, ORIGIN);
    let body = json!({ "tantangan": start["tantangan"], "kredensial": answer });
    let (status, session) = owner.send(Method::POST, "passkey/masuk/selesai", body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{session}");
    assert!(session["data"]["access_token"].is_string() && session["data"]["mfa_required"].is_null());
    assert_eq!(session["data"]["user"]["id"], owner.principal.user_id);
    assert_eq!(owner.send(Method::POST, "passkey/masuk/selesai", body).await.0, StatusCode::UNAUTHORIZED, "replay");

    // No finger, another site, a copied key, and the key of someone else.
    assert_eq!(owner.login(&laptop, PRESENT, 2, ORIGIN).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(owner.login(&laptop, OK, 2, "https://palsu.id").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(owner.login(&laptop, OK, 1, ORIGIN).await.0, StatusCode::UNAUTHORIZED);
    let forged = Device { key: Device::new(9).key, id: laptop.id.clone(), user: laptop.user.clone() };
    assert_eq!(owner.login(&forged, OK, 2, ORIGIN).await.0, StatusCode::UNAUTHORIZED);
    let as_other = Uuid::parse_str(&other.principal.user_id).unwrap().as_bytes().to_vec();
    let swapped = Device { key: Device::new(7).key, id: laptop.id.clone(), user: as_other };
    assert_eq!(owner.login(&swapped, OK, 2, ORIGIN).await.0, StatusCode::UNAUTHORIZED);

    let audited: Option<String> = sqlx::query_scalar(
        "SELECT metadata->>'metode' FROM audit_log WHERE aktor_id = $1 AND aksi = 'LOGIN'",
    )
    .bind(Uuid::parse_str(&owner.principal.user_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited.as_deref(), Some("passkey"));

    // A closed account stays closed, and only the owner removes a device.
    let uid = Uuid::parse_str(&owner.principal.user_id).unwrap();
    let set_status = |s: &'static str| {
        sqlx::query("UPDATE pengguna SET status = $2::status_akun WHERE id = $1").bind(uid).bind(s).execute(&pool)
    };
    set_status("NONAKTIF").await.unwrap();
    assert_eq!(owner.login(&laptop, OK, 3, ORIGIN).await.0, StatusCode::UNAUTHORIZED);
    set_status("AKTIF").await.unwrap();
    assert_eq!(owner.login(&laptop, OK, 4, ORIGIN).await.0, StatusCode::OK);
    let path = format!("passkey/{}", passkey["data"]["id"].as_str().unwrap());
    assert_eq!(other.send(Method::DELETE, &path, json!({})).await.0, StatusCode::NOT_FOUND);
    assert_eq!(owner.send(Method::DELETE, &path, json!({})).await.0, StatusCode::OK);
    assert_eq!(owner.login(&laptop, OK, 5, ORIGIN).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_password_set_by_link_removes_every_device_pg() {
    let Some((pool, owner, _)) = setup().await else { return };
    let mut laptop = Device::new(11);
    assert_eq!(owner.enrol(&mut laptop, OK).await.0, StatusCode::OK);
    let token = Uuid::new_v4().to_string();
    sqlx::query("INSERT INTO password_reset_tokens (user_id, token_hash, expires_at) VALUES ($1, $2, NOW() + INTERVAL '1 hour')")
        .bind(Uuid::parse_str(&owner.principal.user_id).unwrap())
        .bind(sha256_hex(token.as_bytes()))
        .execute(&pool)
        .await
        .unwrap();
    let body = json!({ "token": token, "password": "SandiBaru#2026" });
    assert_eq!(owner.send(Method::POST, "reset-password", body).await.0, StatusCode::OK);
    let (_, list) = owner.send(Method::GET, "passkey", json!({})).await;
    assert_eq!(list["data"], json!([]));
    assert_eq!(owner.login(&laptop, OK, 1, ORIGIN).await.0, StatusCode::UNAUTHORIZED);
}

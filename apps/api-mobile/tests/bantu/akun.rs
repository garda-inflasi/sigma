//! Accounts and signed-in phones over the real mobile and web routers.
#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use http_mobile::versi::KebijakanVersi;
use http_wiring::{Opsi, audience};
use postgres_primary::sesi_ops::Klien;
use postgres_primary::{PgAuthOps, PgDomainRepo, PgOps0510};
use security::jwt::JwtManager;
use security::keyring::Keyring;
use security::password::hash_password;
use serde_json::{Value, json};
use sqlx::PgPool;
use sso_oidc::{SsoConfig, SsoOidcAdapter};
use tower::ServiceExt;
use uuid::Uuid;

pub const SANDI: &str = "SandiUji#2026";
pub const PERANGKAT: &str = "0190a5b2-7c1e-7000-8000-00000000000a";
pub const CLIENT_ID: &str = "klien-uji";

pub async fn pool() -> Option<PgPool> {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return None;
    };
    Some(PgPool::connect(&dsn).await.unwrap())
}

pub fn deps(pool: &PgPool, klien: Klien, sso: Option<SsoConfig>) -> (G1LiveDeps, Arc<JwtManager>) {
    let jwt = Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b").with_audience(audience(klien)));
    let live = G1LiveDeps {
        klien,
        domain: Some(Arc::new(PgDomainRepo::new(pool.clone()))),
        auth_ops: Some(Arc::new(PgAuthOps::new(pool.clone()))),
        ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
        jwt: Some(jwt.clone()),
        keyring: Some(Arc::new(Keyring::from_env("", false).unwrap())),
        sso: sso.map(|cfg| Arc::new(SsoOidcAdapter::new(cfg))),
        ..G1LiveDeps::default()
    };
    (live, jwt)
}

pub fn mobile(pool: &PgPool, sso: Option<SsoConfig>) -> Router {
    let (live, jwt) = deps(pool, Klien::Mobile, sso);
    api_mobile::susun(
        live,
        Opsi {
            jwt: Some(jwt),
            auth_rate_limit_per_min: 1000,
            ..Opsi::default()
        },
        KebijakanVersi::default(),
    )
    .unwrap()
}

pub fn web(pool: &PgPool) -> Router {
    let (live, jwt) = deps(pool, Klien::Web, None);
    api::build_live_router(AdminAccessConfig::default(), None, live, Some(jwt), 1000).unwrap()
}

pub async fn kirim(
    app: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, Value) {
    let (status, _, isi) = kirim_lengkap(app, method, path, token, body).await;
    (status, isi)
}

pub async fn kirim_lengkap(
    app: &Router,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header("x-app-version", "1.0.0")
        .header("x-platform", "android")
        .header("x-device-id", PERANGKAT);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let res = app
        .clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let (status, headers) = (res.status(), res.headers().clone());
    let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (
        status,
        headers,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

pub async fn post(app: &Router, path: &str, body: Value) -> (StatusCode, Value) {
    kirim(app, Method::POST, path, None, body.to_string().into_bytes()).await
}

pub async fn akun(pool: &PgPool) -> (Uuid, String) {
    let id = Uuid::new_v4();
    let email = format!("uji-mobile-{id}@gardainflasi.local");
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
         VALUES ($1, 'Uji Mobile', $2, $3, 'OPS_MAHASISWA', 'OPERASIONAL', 'AKTIF', 'Uji')",
    )
    .bind(id)
    .bind(&email)
    .bind(hash_password(SANDI).unwrap())
    .execute(pool)
    .await
    .unwrap();
    (id, email)
}

pub async fn masuk(app: &Router, email: &str) -> (String, String) {
    let (status, body) = post(
        app,
        "/v1/auth/login",
        json!({ "email": email, "password": SANDI }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let token = |key: &str| body["data"][key].as_str().unwrap().to_owned();
    (token("access_token"), token("refresh_token"))
}

pub fn kode(isi: &Value) -> &str {
    isi["error"]["code"].as_str().unwrap_or_default()
}

pub async fn ubah(pool: &PgPool, sql: &str, uid: Uuid) {
    sqlx::query(sql).bind(uid).execute(pool).await.unwrap();
}

pub async fn refresh(app: &Router, token: &str) -> (StatusCode, Value) {
    post(app, "/v1/auth/refresh", json!({ "refresh_token": token })).await
}

/// Run `n` calls at the same time.
pub async fn futures<T, F: Future<Output = T>>(n: usize, f: impl Fn(usize) -> F) -> Vec<T> {
    let mut semua: Vec<_> = (0..n).map(|i| Box::pin(f(i))).collect();
    let mut hasil: Vec<Option<T>> = (0..n).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        for (tugas, slot) in semua.iter_mut().zip(&mut hasil).filter(|(_, s)| s.is_none()) {
            if let std::task::Poll::Ready(v) = tugas.as_mut().poll(cx) {
                *slot = Some(v);
            }
        }
        if hasil.iter().all(Option::is_some) {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    hasil.into_iter().flatten().collect()
}

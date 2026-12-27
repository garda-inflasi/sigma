#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Own profile, devices, history and password change over HTTP.
//! Needs `TEST_DATABASE_URL`; skipped without it.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use axum::{Extension, Router};
use http_api::G1LiveDeps;
use http_wiring::use_cases::lengkapi;
use identity::application::ports::inbound::{HasilMasuk, MasukCommand};
use identity::application::ports::outbound::IdentitasQueries;
use kernel::{Principal, SecretString};
use pg_app::repos::identitas::PgIdentitas;
use postgres_primary::sesi_ops::Asal;
use postgres_primary::{PgAuthOps, PgDomainRepo, PgOps1721};
use security::jwt::JwtManager;
use security::keyring::Keyring;
use security::password::hash_password;
use security::sha256_hex;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const MAC: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/131.0 Safari/537.36";
const OLD: &str = "SandiLama#2026";
const NEW: &str = "SandiBaru#2027";

struct Client {
    app: Router,
    principal: Principal,
}

impl Client {
    async fn send(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .header("user-agent", MAC)
            .extension(self.principal.clone())
            .body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) })
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.send(Method::GET, path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body["data"].clone()
    }
}

#[tokio::test]
async fn an_account_manages_its_profile_sessions_and_password_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let auth = Arc::new(PgAuthOps::new(pool.clone()));
    let uid = Uuid::new_v4();
    let email = format!("uji-sesi-{uid}@gardainflasi.local");
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
         VALUES ($1, 'Uji Sesi', $2, $3, 'OPS_MAHASISWA', 'OPERASIONAL', 'AKTIF', 'Uji')",
    )
    .bind(uid)
    .bind(&email)
    .bind(hash_password(OLD).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let live = lengkapi(G1LiveDeps {
        domain: Some(Arc::new(PgDomainRepo::new(pool.clone()))),
        auth_ops: Some(auth.clone()),
        ops_17_21: Some(Arc::new(PgOps1721::new(pool.clone()))),
        jwt: Some(Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b"))),
        keyring: Some(Arc::new(Keyring::from_env("", false).unwrap())),
        ..G1LiveDeps::default()
    });
    let (mut families, mut tokens) = (Vec::new(), Vec::new());
    for _ in ["ini", "kedua", "ketiga"] {
        let cmd = MasukCommand {
            email: email.clone(),
            sandi: SecretString::new(OLD),
            asal: Asal::new(None, Some(MAC)),
        };
        let hasil = live.identitas.as_ref().unwrap().masuk.jalankan(cmd).await.unwrap();
        let HasilMasuk::Sesi(sesi) = hasil else { panic!("{hasil:?}") };
        let id: Uuid = sqlx::query_scalar("SELECT family_id FROM refresh_tokens WHERE token_hash = $1")
            .bind(sha256_hex(sesi.refresh.expose().as_bytes()))
            .fetch_one(&pool)
            .await
            .unwrap();
        families.push(id);
        tokens.push(sesi.refresh.expose().to_owned());
    }
    let principal = Principal {
        user_id: uid.to_string(),
        role: "OPS_MAHASISWA".into(),
        permissions: Vec::new(),
        session_id: Some(families[0].to_string()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: chrono::Utc::now(),
    };
    let app = http_api::auth::routes().merge(http_api::profile::routes()).layer(Extension(live));
    let me = Client { app, principal };

    // Profile: full answer, normalised phone, one audit row per real change.
    let patch = |body| me.send(Method::PATCH, "/v1/auth/me", body);
    let (status, body) = patch(json!({ "nama": "  Uji Sesi Baru ", "telepon": "0812-3456-7890" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["data"]["nama"], "Uji Sesi Baru");
    assert_eq!(body["data"]["telepon"], "+6281234567890");
    assert_eq!(body["data"]["peran"], "OPS_MAHASISWA");
    assert_eq!(patch(json!({ "nama": "Uji Sesi Baru" })).await.0, StatusCode::OK);
    for (input, reason) in [
        (json!({}), "Tidak ada perubahan"),
        (json!({ "nama": "ab" }), "Nama minimal 3 karakter"),
        (json!({ "telepon": "12345" }), "Nomor telepon tidak valid"),
    ] {
        let (status, body) = patch(input).await;
        assert_eq!((status, body["detail"].as_str()), (StatusCode::BAD_REQUEST, Some(reason)), "{body}");
    }
    assert!(patch(json!({ "telepon": "" })).await.1["data"].get("telepon").is_none());

    // Devices.
    let sessions = me.get("/v1/auth/sessions").await;
    let sessions = sessions.as_array().unwrap();
    assert_eq!(sessions.len(), 3);
    assert!(sessions.iter().all(|s| s["perangkat"] == "Chrome di macOS"));
    let current: Vec<_> = sessions.iter().filter(|s| s["saat_ini"] == true).map(|s| s["id"].clone()).collect();
    assert_eq!(current, [json!(families[0])]);
    let delete = async |id: Uuid| me.send(Method::DELETE, &format!("/v1/auth/sessions/{id}"), Value::Null).await;
    assert_eq!(delete(families[0]).await.0, StatusCode::BAD_REQUEST, "the current session is not revoked here");
    assert_eq!(delete(families[1]).await.0, StatusCode::OK);
    assert_eq!(delete(families[1]).await.0, StatusCode::NOT_FOUND);
    assert_eq!(delete(Uuid::new_v4()).await.0, StatusCode::NOT_FOUND);

    // Password change keeps this session, ends the others and hands out a working refresh token.
    let change = |old: &str, new: &str| {
        me.send(Method::POST, "/v1/auth/change-password", json!({ "old_password": old, "new_password": new }))
    };
    let (status, body) = change("SandiSalah#1", NEW).await;
    assert_eq!((status, body["detail"].as_str()), (StatusCode::UNAUTHORIZED, Some("Password lama salah")));
    let (status, body) = change(OLD, NEW).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let live = me.get("/v1/auth/sessions").await;
    assert_eq!(live.as_array().unwrap().len(), 1, "{live}");
    assert_eq!(live[0]["id"], json!(families[0]));
    let fresh = json!({ "refresh_token": body["data"]["refresh_token"] });
    let (status, body) = me.send(Method::POST, "/v1/auth/refresh", fresh).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(PgIdentitas::new(pool.clone()).sesi_aktif(uid).await.unwrap().len(), 1);
    let stale = json!({ "refresh_token": tokens[2] });
    assert_eq!(me.send(Method::POST, "/v1/auth/refresh", stale).await.0, StatusCode::UNAUTHORIZED);

    // History pages do not overlap; statuses match.
    let first = me.get("/v1/auth/me/riwayat-sesi?limit=2").await;
    let cursor = first["next_cursor"].as_str().expect("a second page").to_string();
    let second = me.get(&format!("/v1/auth/me/riwayat-sesi?limit=2&cursor={cursor}")).await;
    let ids: std::collections::HashSet<String> = [&first, &second]
        .iter()
        .flat_map(|p| p["items"].as_array().unwrap().iter().map(|i| i["id"].to_string()))
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(second.get("next_cursor").is_none());
    let ended = me.get("/v1/auth/me/riwayat-sesi?status=berakhir").await;
    assert!(ended["items"].as_array().unwrap().iter().all(|i| i["status"] == "DICABUT"), "{ended}");
    assert_eq!(ended["items"].as_array().unwrap().len(), 2);

    // Activity: own actions and those of others on this account, with the actor's device kept private.
    let admin: Uuid = sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let from = Asal::new(Some("10.0.0.9"), Some(MAC));
    auth.revoke_sessions_audited(uid, None, (admin, "FORCE_LOGOUT"), &from).await.unwrap();
    let on_me = me.get("/v1/auth/me/aktivitas?sebagai=sasaran").await;
    assert_eq!(on_me["items"].as_array().unwrap().len(), 1, "{on_me}");
    assert_eq!(on_me["items"][0]["aksi"], "FORCE_LOGOUT");
    assert_eq!(on_me["items"][0]["oleh_peran"], "ADMIN_SISTEM");
    assert!(on_me["items"][0].get("ip").is_none(), "{on_me}");
    let edits = me.get("/v1/auth/me/aktivitas?aksi=UPDATE_PROFIL&sebagai=pelaku").await;
    assert_eq!(edits["items"].as_array().unwrap().len(), 2, "an unchanged profile is not audited: {edits}");
    let all = me.get("/v1/auth/me/aktivitas?limit=100").await;
    let actions: Vec<_> = all["items"].as_array().unwrap().iter().filter_map(|i| i["aksi"].as_str()).collect();
    for action in ["LOGIN", "REVOKE_SESSION", "CHANGE_PASSWORD"] {
        assert!(actions.contains(&action), "{action} missing in {actions:?}");
    }

    for sql in [
        "DELETE FROM refresh_tokens WHERE user_id = $1",
        "DELETE FROM login_attempts WHERE user_id = $1",
        "UPDATE pengguna SET status = 'NONAKTIF' WHERE id = $1",
    ] {
        sqlx::query(sql).bind(uid).execute(&pool).await.unwrap();
    }
}

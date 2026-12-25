#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Acting as another account through the complete router with real tokens: policy, start, switch, refresh, stop,
//! forced end. Needs `TEST_DATABASE_URL`; skipped without it.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use postgres_primary::{PgAuthOps, PgDomainRepo, PgOps1721};
use security::jwt::JwtManager;
use security::sha256_hex;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

struct Api {
    app: Router,
    pool: PgPool,
    auth: Arc<PgAuthOps>,
}

impl Api {
    async fn call(&self, token: &str, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .header("user-agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/131.0 Safari/537.36")
            .body(if body.is_null() { Body::empty() } else { Body::from(body.to_string()) })
            .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    async fn ok(&self, token: &str, method: Method, path: &str, body: Value) -> Value {
        let (status, body) = self.call(token, method, path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body["data"].clone()
    }

    async fn refused(&self, token: &str, path: &str, body: Value) -> (u16, String) {
        let (status, body) = self.call(token, Method::POST, path, body).await;
        (status.as_u16(), body["code"].as_str().unwrap_or_default().to_owned())
    }

    /// New account with one session, and its access token (through the refresh route).
    async fn account(&self, role: &str, layer: &str) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let email = format!("uji-imp-{id}@gardainflasi.local");
        sqlx::query(
            "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
             VALUES ($1, $2, $3, 'x', $4::peran, $5::lapis, 'AKTIF', 'Uji')",
        )
        .bind(id)
        .bind(format!("Uji {role}"))
        .bind(&email)
        .bind(role)
        .bind(layer)
        .execute(&self.pool)
        .await
        .unwrap();
        let raw = format!("awal-{id}");
        self.auth
            .create_session_with_audit(id, "Uji", &email, role, &sha256_hex(raw.as_bytes()), None, None, 24)
            .await
            .unwrap();
        (id, self.refresh(&raw).await.unwrap().0)
    }

    async fn refresh(&self, raw: &str) -> Result<(String, String), StatusCode> {
        let (status, body) =
            self.call("", Method::POST, "/v1/auth/refresh", json!({ "refresh_token": raw })).await;
        if status != StatusCode::OK {
            return Err(status);
        }
        let text = |k: &str| body["data"][k].as_str().unwrap().to_owned();
        Ok((text("access_token"), text("refresh_token")))
    }

    async fn end_reason(&self, session: &Value) -> Option<String> {
        sqlx::query_scalar("SELECT alasan_berakhir FROM impersonasi_sesi WHERE id = $1")
            .bind(Uuid::parse_str(session["impersonasi"]["sesi_id"].as_str().unwrap()).unwrap())
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

const START: &str = "/v1/auth/impersonation/start";
const STOP: &str = "/v1/auth/impersonation/stop";
const TARGETS: &str = "/v1/auth/impersonation/targets";
const POLICY: &str = "/v1/admin/impersonation/policy";
const HISTORY: &str = "/v1/admin/impersonation/riwayat";

#[tokio::test]
async fn acting_as_another_account_follows_the_policy_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let auth = Arc::new(PgAuthOps::new(pool.clone()));
    let jwt = Arc::new(JwtManager::new("rahasia-uji-yang-cukup-panjang-32b"));
    let deps = G1LiveDeps {
        domain: Some(Arc::new(PgDomainRepo::new(pool.clone()))),
        auth_ops: Some(auth.clone()),
        ops_17_21: Some(Arc::new(PgOps1721::new(pool.clone()))),
        jwt: Some(jwt.clone()),
        ..G1LiveDeps::default()
    };
    let app = api::build_live_router(AdminAccessConfig::default(), None, deps, Some(jwt), 1000).unwrap();
    let api = Api { app, pool, auth };
    let (_, admin) = api.account("ADMIN_SISTEM", "MANAJERIAL").await;
    let (other_admin, _) = api.account("ADMIN_SISTEM", "MANAJERIAL").await;
    let (manager_id, manager) = api.account("MANAJER_MUTU", "MANAJERIAL").await;
    let (student_id, student) = api.account("OPS_MAHASISWA", "OPERASIONAL").await;
    let (coordinator_id, _) = api.account("OPS_KOORDINATOR", "OPERASIONAL").await;

    // Policy: optimistic lock, no limit allowed, only the administrator.
    let now = api.ok(&admin, Method::GET, POLICY, Value::Null).await;
    let policy = |version: &Value, duration: Value, actors: Value| {
        json!({ "versi": version, "aktif": true, "wajib_alasan": true, "durasi_maks_menit": duration, "pelaku": actors })
    };
    let actors = json!([{
        "tipe": "PENGGUNA", "pengguna_id": manager_id, "aktif": true,
        "target": [{ "tipe": "PENGGUNA", "pengguna_id": student_id }],
    }]);
    let saved = api.ok(&admin, Method::PUT, POLICY, policy(&now["versi"], Value::Null, actors.clone())).await;
    assert_eq!(saved["durasi_maks_menit"], Value::Null);
    assert_eq!(saved["pelaku"][0]["pengguna_nama"], "Uji MANAJER_MUTU");
    assert_eq!(saved["pelaku"][0]["target"][0]["pengguna_id"], json!(student_id));
    let (status, stale) = api.call(&admin, Method::PUT, POLICY, policy(&now["versi"], json!(60), json!([]))).await;
    assert_eq!((status, &stale["code"]), (StatusCode::CONFLICT, &json!("VERSI_KEBIJAKAN_BERUBAH")));
    assert_eq!(stale["data"]["versi"], saved["versi"]);
    let bad = json!([{ "tipe": "PENGGUNA", "pengguna_id": other_admin }]);
    let (status, body) = api.call(&admin, Method::PUT, POLICY, policy(&saved["versi"], json!(60), bad)).await;
    assert_eq!((status, &body["code"]), (StatusCode::BAD_REQUEST, &json!("KEBIJAKAN_TIDAK_VALID")));
    assert_eq!(api.call(&manager, Method::GET, POLICY, Value::Null).await.0, StatusCode::FORBIDDEN);

    // Who may act as whom.
    let list = api.ok(&manager, Method::GET, TARGETS, Value::Null).await;
    assert_eq!(list["boleh"], true);
    assert_eq!(list["peran"].as_array().unwrap().len(), 1);
    assert_eq!(list["peran"][0]["akun"][0]["id"], json!(student_id));
    assert_eq!(api.ok(&student, Method::GET, TARGETS, Value::Null).await["boleh"], false);
    let all = api.ok(&admin, Method::GET, TARGETS, Value::Null).await.to_string();
    assert!(all.contains(&coordinator_id.to_string()) && !all.contains(&other_admin.to_string()));

    let as_account = |id: Uuid| json!({ "target_pengguna_id": id, "alasan": "uji" });
    let refused = |code: u16, name: &str| (code, name.to_owned());
    assert_eq!(api.refused(&student, START, as_account(manager_id)).await, refused(403, "IMPERSONASI_DITOLAK"));
    assert_eq!(api.refused(&manager, START, as_account(coordinator_id)).await, refused(403, "IMPERSONASI_DITOLAK"));
    assert_eq!(api.refused(&admin, START, as_account(other_admin)).await, refused(403, "IMPERSONASI_DITOLAK"));
    assert_eq!(api.refused(&admin, START, as_account(Uuid::new_v4())).await, refused(404, "TARGET_TIDAK_ADA"));
    assert_eq!(
        api.refused(&admin, START, json!({ "target_pengguna_id": student_id })).await,
        refused(400, "ALASAN_WAJIB")
    );
    assert_eq!(api.refused(&admin, STOP, Value::Null).await, refused(400, "TIDAK_ADA_IMPERSONASI"));

    // Start: the own session ends, the new one has the rights of the target and nothing more.
    let first = api.ok(&manager, Method::POST, START, as_account(student_id)).await;
    let token = first["access_token"].as_str().unwrap();
    assert_eq!(first["user"]["id"], json!(student_id));
    assert_eq!(first["impersonasi"]["pelaku"]["id"], json!(manager_id));
    assert_eq!(first["impersonasi"]["kedaluwarsa_pada"], Value::Null);
    assert_eq!(api.call(&manager, Method::GET, TARGETS, Value::Null).await.0, StatusCode::UNAUTHORIZED);
    let me = api.ok(token, Method::GET, "/v1/auth/me", Value::Null).await;
    assert_eq!((&me["id"], &me["impersonasi"]["alasan"]), (&json!(student_id), &json!("uji")));
    let (status, body) = api.call(token, Method::PATCH, "/v1/auth/me", json!({ "nama": "Diubah" })).await;
    assert_eq!((status, &body["code"]), (StatusCode::FORBIDDEN, &json!("IMPERSONATION_RESTRICTED")));
    assert_eq!(api.refused(token, START, as_account(coordinator_id)).await.1, "IMPERSONASI_DITOLAK");

    // Refresh keeps the impersonation.
    let (renewed, _) = api.refresh(first["refresh_token"].as_str().unwrap()).await.unwrap();
    let me = api.ok(&renewed, Method::GET, "/v1/auth/me", Value::Null).await;
    assert_eq!(me["impersonasi"]["sesi_id"], first["impersonasi"]["sesi_id"]);

    // A change is recorded under the acting account.
    api.call(&renewed, Method::POST, "/v1/harga", json!({})).await;
    let trail: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'IMPERSONASI_AKSI' AND aktor_id = $1
            AND metadata->'impersonasi'->>'sasaran_id' = $2",
    )
    .bind(manager_id)
    .bind(student_id.to_string())
    .fetch_one(&api.pool)
    .await
    .unwrap();
    assert_eq!(trail, 1);

    // Stop: back to the own account, the other token is dead.
    let back = api.ok(&renewed, Method::POST, STOP, Value::Null).await;
    let manager = back["access_token"].as_str().unwrap();
    assert_eq!(back["user"]["id"], json!(manager_id));
    assert!(back.get("impersonasi").is_none());
    assert_eq!(api.end_reason(&first).await.as_deref(), Some("STOP"));
    assert_eq!(api.call(&renewed, Method::GET, "/v1/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED);
    api.ok(manager, Method::GET, "/v1/auth/me", Value::Null).await;

    // Switching, then a policy without this actor ends the session of the actor at once.
    let second = api.ok(manager, Method::POST, START, as_account(student_id)).await;
    let third = api.ok(second["access_token"].as_str().unwrap(), Method::POST, START, as_account(student_id)).await;
    assert_eq!(api.end_reason(&second).await.as_deref(), Some("BERGANTI"));
    api.ok(&admin, Method::PUT, POLICY, policy(&saved["versi"], json!(30), json!([]))).await;
    assert_eq!(api.end_reason(&third).await.as_deref(), Some("KEBIJAKAN"));
    assert_eq!(
        api.refresh(third["refresh_token"].as_str().unwrap()).await.unwrap_err(),
        StatusCode::UNAUTHORIZED
    );

    // Another administrator ends a session by force; the history says why.
    let fourth = api.ok(&admin, Method::POST, START, as_account(coordinator_id)).await;
    let acting = fourth["access_token"].as_str().unwrap();
    assert!(fourth["impersonasi"]["kedaluwarsa_pada"].is_string());
    let (_, admin) = api.account("ADMIN_SISTEM", "MANAJERIAL").await;
    let running = api.ok(&admin, Method::GET, &format!("{HISTORY}?status=aktif&limit=1"), Value::Null).await;
    assert_eq!(running["items"][0]["id"], fourth["impersonasi"]["sesi_id"]);
    assert_eq!(running["items"][0]["perangkat"], "Chrome di macOS");
    let end = format!("{HISTORY}/{}/akhiri", fourth["impersonasi"]["sesi_id"].as_str().unwrap());
    api.ok(&admin, Method::POST, &end, Value::Null).await;
    assert_eq!(api.call(&admin, Method::POST, &end, Value::Null).await.0, StatusCode::NOT_FOUND);
    assert_eq!(api.call(acting, Method::GET, "/v1/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED);
    let page = api.ok(&admin, Method::GET, &format!("{HISTORY}?limit=2"), Value::Null).await;
    assert_eq!(page["items"][0]["alasan_berakhir"], "DIAKHIRI");
    let next = format!("{HISTORY}?limit=2&cursor={}", page["next_cursor"].as_str().unwrap());
    let older = api.ok(&admin, Method::GET, &next, Value::Null).await;
    assert_eq!(older["items"][0]["id"], second["impersonasi"]["sesi_id"]);

    // Signing out while impersonating and an expired one both close the record.
    let start = async |who: &str| api.ok(who, Method::POST, START, as_account(coordinator_id)).await;
    let fifth = start(&admin).await;
    api.call(fifth["access_token"].as_str().unwrap(), Method::POST, "/v1/auth/logout", Value::Null).await;
    assert_eq!(api.end_reason(&fifth).await.as_deref(), Some("LOGOUT"));
    let (_, admin) = api.account("ADMIN_SISTEM", "MANAJERIAL").await;
    let sixth = start(&admin).await;
    sqlx::query("UPDATE impersonasi_sesi SET mulai_pada = mulai_pada - INTERVAL '2 hours',
                        kedaluwarsa_pada = kedaluwarsa_pada - INTERVAL '2 hours' WHERE id = $1::uuid")
        .bind(sixth["impersonasi"]["sesi_id"].as_str().unwrap())
        .execute(&api.pool)
        .await
        .unwrap();
    let expired = sixth["access_token"].as_str().unwrap();
    assert_eq!(api.call(expired, Method::GET, "/v1/auth/me", Value::Null).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(api.end_reason(&sixth).await.as_deref(), Some("KEDALUWARSA"));
}

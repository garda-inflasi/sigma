//! IAM & Audit integration tests:
//! - fail-closed guard (`403` without `pengguna.kelola` / `401` missing `X-Client-Key`)
//! - 1 MB CSV import cap -> `413 Payload Too Large`
//! - CSV formula injection sanitization
//! - dual-actor impersonation audit metadata attachment
//! - Redis permission cache TTL bound (<= 15s)
//! - `DELETE /users/{id}` really deletes (needs `TEST_DATABASE_URL`)

use api::build_merged_router;
use axum::body::Body;
use backoffice::sanitize_csv_cell;
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use kernel::{ImpersonatedBy, ImpersonationClaim, KernelError, Principal, SecretString};
use postgres_primary::{PgAdminMasterOps, PgConfig, PgSecondaryOps, attach_impersonation_metadata, connect_pool};
use redis_adapter::RedisAdapter;
use serde_json::json;
use sqlx::PgPool;
use testkit::InfraConfig;
use tower::ServiceExt;
use uuid::Uuid;

fn admin_principal(perms: &[&str]) -> Principal {
    Principal {
        user_id: "11111111-1111-1111-1111-111111111111".into(),
        role: "ADMIN_SISTEM".into(),
        permissions: perms.iter().map(|s| (*s).to_string()).collect(),
        session_id: Some("s-1".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    }
}

#[tokio::test]
async fn iam_csv_import_enforces_1mb_limit_and_fail_closed_guards() {
    let app = build_merged_router(
        AdminAccessConfig {
            required_client_key: Some(SecretString::new("bff-secret")),
        },
        None,
    )
    .unwrap();

    // 1. Missing `pengguna.kelola` -> 403 fail-closed on new mutation routes.
    for (method, path) in [
        ("POST", "/admin/v1/users"),
        ("PATCH", "/admin/v1/users/22222222-2222-2222-2222-222222222222"),
        ("DELETE", "/admin/v1/users/22222222-2222-2222-2222-222222222222"),
        ("POST", "/admin/v1/users/bulk"),
        ("POST", "/admin/v1/users/undang"),
        ("POST", "/admin/v1/users/impor"),
        ("PUT", "/admin/v1/users/22222222-2222-2222-2222-222222222222/roles"),
        ("PUT", "/admin/v1/roles/OPS_MAHASISWA/permissions"),
    ] {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("x-client-key", "bff-secret")
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        req.extensions_mut().insert(admin_principal(&["audit.lihat"]));
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN, "expected 403 on {method} {path}");
    }

    // 2. Missing X-Client-Key -> 401 on mutation route even WITH permission.
    let mut req = Request::builder()
        .method("POST")
        .uri("/admin/v1/users")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut().insert(admin_principal(&["pengguna.kelola"]));
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::UNAUTHORIZED);

    // 3. CSV import > 1 MB (1 MB + 1 byte) -> 413 Payload Too Large!
    let oversize = vec![b'a'; 1024 * 1024 + 1];
    let mut req = Request::builder()
        .method("POST")
        .uri("/admin/v1/users/impor")
        .header("x-client-key", "bff-secret")
        .header("content-type", "text/csv")
        .body(Body::from(oversize))
        .unwrap();
    req.extensions_mut().insert(admin_principal(&["pengguna.kelola"]));
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[test]
fn csv_formula_injection_dual_actor_audit_and_perm_cache_ttl() {
    assert_eq!(sanitize_csv_cell("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
    assert_eq!(sanitize_csv_cell("+1+1"), "'+1+1");
    assert_eq!(sanitize_csv_cell("-2+3"), "'-2+3");
    assert_eq!(sanitize_csv_cell("@SUM(A1:A2)"), "'@SUM(A1:A2)");
    assert_eq!(sanitize_csv_cell("Budi Santoso"), "Budi Santoso");

    const { assert!(RedisAdapter::PERM_CACHE_TTL_SECS <= 15); }

    let mut p = admin_principal(&["pengguna.kelola"]);
    p.impersonation = Some(ImpersonationClaim {
        id: "imp-session-1".into(),
        by: ImpersonatedBy {
            user_id: "root-uuid".into(),
            name: "Root Admin".into(),
            email: "root@gardainflasi.id".into(),
            role: "ADMIN_SISTEM".into(),
        },
        started_at: Utc::now().timestamp(),
    });
    let meta = attach_impersonation_metadata(Some(json!({ "extra": 1 })), Some(&p)).unwrap();
    assert_eq!(meta["extra"], 1);
    assert_eq!(meta["impersonasi"]["pelaku_id"], "root-uuid");
    assert_eq!(meta["impersonasi"]["sasaran_id"], p.user_id);
}

async fn maybe_pg_pool() -> Option<PgPool> {
    let url = InfraConfig::from_env().postgres_url?;
    connect_pool(&PgConfig::new(url)).await.ok()
}

/// Active user with one live session.
async fn make_user_with_session(pool: &PgPool, tag: &str, role: &str, lapis: &str) -> (Uuid, Uuid) {
    let (id, family) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query(
        "INSERT INTO pengguna (id, nama, email, password_hash, peran, lapis, status, lembaga)
         VALUES ($1, $2, $3, '$2b$12$dummyhashdummyhashdummyhashdummyhashdummyhashdummyha', $4::peran, $5::lapis, 'AKTIF', 'IamTest')",
    )
    .bind(id)
    .bind(format!("Iam {tag}"))
    .bind(format!("iam-{tag}-{id}@gardainflasi.local"))
    .bind(role)
    .bind(lapis)
    .execute(pool)
    .await
    .expect("insert user");
    sqlx::query(
        "INSERT INTO refresh_tokens (user_id, token_hash, family_id, expires_at)
         VALUES ($1, $2, $3, NOW() + INTERVAL '1 day')",
    )
    .bind(id)
    .bind(security::sha256_hex(family.as_bytes()))
    .bind(family)
    .execute(pool)
    .await
    .expect("insert session");
    (id, family)
}

async fn count(pool: &PgPool, sql: &'static str, id: Uuid) -> i64 {
    sqlx::query_scalar(sql).bind(id).fetch_one(pool).await.expect("count")
}

const USER_ROWS: &str = "SELECT COUNT(*) FROM pengguna WHERE id = $1 AND status = 'AKTIF'";
const LIVE_SESSIONS: &str = "SELECT COUNT(*) FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL";
const DELETE_AUDITS: &str = "SELECT COUNT(*) FROM audit_log WHERE aksi = 'DELETE_USER' AND entitas_id = $1::text";

/// Regression: the endpoint used to answer 200 while only flipping the status to `NONAKTIF`, so the account
/// stayed in the list after a "Pengguna dihapus" toast.
#[tokio::test]
async fn delete_user_removes_the_account_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops = PgAdminMasterOps::new(pool.clone());
    let (admin, _) = make_user_with_session(&pool, "admin", "ADMIN_SISTEM", "SISTEM").await;
    let (target, family) = make_user_with_session(&pool, "target", "OPS_MAHASISWA", "OPERASIONAL").await;
    let principal = Principal { user_id: admin.to_string(), ..admin_principal(&["pengguna.kelola"]) };

    let (found, revoked) = ops.delete_user_tx(target, Some(&principal)).await.expect("delete");
    assert!(found);
    assert_eq!(revoked, vec![family], "live access tokens must still be revoked by the caller");
    assert!(ops.get_user_by_id(target).await.expect("get").is_none(), "account must be gone");
    assert_eq!(count(&pool, LIVE_SESSIONS, target).await, 0);
    assert_eq!(count(&pool, DELETE_AUDITS, target).await, 1);

    let (found, _) = ops.delete_user_tx(target, Some(&principal)).await.expect("second delete");
    assert!(!found, "an already deleted account is 404, not another success");

    // The admin now has an audit trail as actor: that is `SET NULL` and must not block deletion.
    let (found, _) = ops.delete_user_tx(admin, None).await.expect("delete admin with audit trail");
    assert!(found);
}

#[tokio::test]
async fn delete_user_rejections_leave_account_and_session_intact_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops = PgAdminMasterOps::new(pool.clone());
    let (admin, _) = make_user_with_session(&pool, "admin2", "ADMIN_SISTEM", "SISTEM").await;
    let (author, _) = make_user_with_session(&pool, "author", "OPS_MAHASISWA", "OPERASIONAL").await;
    let principal = Principal { user_id: admin.to_string(), ..admin_principal(&["pengguna.kelola"]) };

    // Still the recorded origin of data (`ON DELETE RESTRICT`) -> 409.
    let kode_usulan = format!("TST-DEL-{}", author.to_string()[..8].to_uppercase());
    let isi = serde_json::json!({ "nama": "Uji Hapus", "kategori": "Uji", "satuan": "kg", "harga_acuan": 1000, "shelf_life_hari": 7, "pilot": false });
    let usulan = postgres_primary::UsulanBaru {
        entitas: "komoditas",
        entitas_id: &kode_usulan,
        jenis: "TAMBAH",
        perubahan: isi.as_object().unwrap(),
        alasan: Some("uji hapus pengguna"),
    };
    let proposal = PgSecondaryOps::new(pool.clone())
        .create_perubahan_master_tx(&usulan, author, None)
        .await
        .expect("create proposal");
    let err = ops.delete_user_tx(author, Some(&principal)).await.expect_err("referenced account");
    assert!(matches!(&err, KernelError::Conflict(m) if m.contains("Nonaktifkan akun")), "{err:?}");

    // Own account, directly or through impersonation -> 400.
    let own = ops.delete_user_tx(admin, Some(&principal)).await.expect_err("own account");
    assert!(matches!(own, KernelError::Validation(_)), "{own:?}");
    let impersonating = Principal {
        user_id: author.to_string(),
        impersonation: Some(ImpersonationClaim {
            id: Uuid::new_v4().to_string(),
            by: ImpersonatedBy {
                user_id: admin.to_string(),
                name: String::new(),
                email: String::new(),
                role: "ADMIN_SISTEM".into(),
            },
            started_at: Utc::now().timestamp(),
        }),
        ..admin_principal(&["pengguna.kelola"])
    };
    let own = ops.delete_user_tx(admin, Some(&impersonating)).await.expect_err("real actor");
    assert!(matches!(own, KernelError::Validation(_)), "{own:?}");

    for id in [admin, author] {
        assert_eq!(count(&pool, USER_ROWS, id).await, 1, "account stays active");
        assert_eq!(count(&pool, LIVE_SESSIONS, id).await, 1, "session stays alive");
        assert_eq!(count(&pool, DELETE_AUDITS, id).await, 0, "a rejected delete is not audited as done");
    }

    sqlx::query("DELETE FROM perubahan_master WHERE id = $1").bind(proposal).execute(&pool).await.expect("cleanup");
    for id in [author, admin] {
        sqlx::query("DELETE FROM pengguna WHERE id = $1").bind(id).execute(&pool).await.expect("cleanup");
    }
}

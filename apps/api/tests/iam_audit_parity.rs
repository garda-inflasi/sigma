//! IAM & Audit integration tests:
//! - fail-closed guard (`403` without `pengguna.kelola` / `401` missing `X-Client-Key`)
//! - 1 MB CSV import cap -> `413 Payload Too Large`
//! - CSV formula injection sanitization
//! - dual-actor impersonation audit metadata attachment
//! - Redis permission cache TTL bound (<= 15s)

use api::build_merged_router;
use axum::body::Body;
use backoffice::sanitize_csv_cell;
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use kernel::{ImpersonatedBy, ImpersonationClaim, Principal, SecretString};
use postgres_primary::attach_impersonation_metadata;
use redis_adapter::RedisAdapter;
use serde_json::json;
use tower::ServiceExt;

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

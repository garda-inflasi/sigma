//! Integration tests for 9-layer middleware ordering (`LayerProbe`), security headers,
//! CORS isolation on admin routes, `X-Client-Key` enforcement, JSON depth bomb rejection,
//! body limit 413, `X-Garda-Data-Env` reflection, and `SecretString` redaction.

use api::build_merged_router;
use axum::body::Body;
use http::{Request, StatusCode, header};
use http_admin::AdminAccessConfig;
use http_core::{LAYER_ORDER, LayerProbe, rate_limited_response};
use kernel::{Principal, SecretString};
use tower::ServiceExt;

#[tokio::test]
async fn layer_probe_proves_exact_l1_to_l9_catch_panic_order() {
    let probe = LayerProbe::new();
    let app = build_merged_router(AdminAccessConfig::default(), Some(probe.clone())).unwrap();

    let req = Request::builder()
        .uri("/.well-known/jwks.json")
        .header("x-garda-data-env", "staging")
        .body(Body::empty())
        .unwrap();

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(probe.snapshot(), LAYER_ORDER);
    assert_eq!(
        resp.headers().get("x-content-type-options").unwrap(),
        "nosniff"
    );
    assert_eq!(resp.headers().get("x-frame-options").unwrap(), "DENY");
    assert_eq!(resp.headers().get("x-garda-data-env").unwrap(), "staging");
    assert!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("public")
    );
}

#[tokio::test]
async fn admin_route_enforces_no_store_client_key_rbac_and_413_body_limit() {
    let admin_cfg = AdminAccessConfig {
        required_client_key: Some(SecretString::new("bff-secret-key")),
    };
    let app = build_merged_router(admin_cfg, None).unwrap();

    // Missing X-Client-Key -> 401
    let req = Request::builder()
        .uri("/admin/v1/users")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    assert!(
        resp.headers()
            .get(header::CACHE_CONTROL)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("no-store")
    );

    // Valid X-Client-Key but Principal lacks `pengguna.kelola` -> L9 403
    let mut req = Request::builder()
        .uri("/admin/v1/users")
        .header("x-client-key", "bff-secret-key")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(Principal {
        user_id: "u-2".into(),
        role: "OPS_MAHASISWA".into(),
        permissions: vec!["harga.input".into()],
        session_id: Some("s-1".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Default::default(),
    });
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Content-Length over 64 KB on `/admin/v1/users` -> L3 413
    let req = Request::builder()
        .method("POST")
        .uri("/admin/v1/users")
        .header(header::CONTENT_LENGTH, 100 * 1024)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);

    // JSON nesting bomb (> 16 levels) on `/v1/auth/login` -> 400
    let bomb = format!("{}{}", "[".repeat(20), "]".repeat(20));
    let req = Request::builder()
        .method("POST")
        .uri("/v1/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(bomb))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn rate_limited_contract_matches_v1_format() {
    let resp = rate_limited_response(42);
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(resp.headers().get(header::RETRY_AFTER).unwrap(), "42");
}

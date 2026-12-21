use std::collections::HashSet;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use axum::routing::post;
use http_core::{ApiError, BearerAuthFn, RoutePolicy, RouteTable, StackConfig, build_9layer_stack};
use kernel::Principal;
use tower::ServiceExt;

fn test_router() -> Router {
    let mut rt = RouteTable::new();
    rt.insert(Method::POST, RoutePolicy::bearer("/v1/items")).unwrap();

    let bearer_auth: BearerAuthFn = Arc::new(|tok: String| {
        Box::pin(async move {
            if tok == "valid-jwt" {
                Ok(Principal {
                    user_id: "u1".into(),
                    role: "USER".into(),
                    permissions: vec![],
                    session_id: None,
                    password_change_required: false,
                    mfa_setup_required: false,
                    impersonation: None,
                    authenticated_at: chrono::Utc::now(),
                })
            } else {
                Err(ApiError::new(http_core::ProblemCode::Unauthorized, "bad token"))
            }
        })
    });

    let cfg = StackConfig {
        route_table: Arc::new(rt),
        allowed_origins: HashSet::from(["https://app.gardainflasi.id".to_string()]),
        bearer_auth: Some(bearer_auth),
        ..StackConfig::default()
    };

    let app = Router::new().route("/v1/items", post(|| async { StatusCode::OK }));
    build_9layer_stack(app, cfg)
}

#[tokio::test]
async fn sec01_csrf_enforced_for_cookie_mutations_only() {
    let app = test_router();

    // Cookie auth WITHOUT Origin / X-CSRF-Token MUST be rejected (403).
    let req = Request::builder()
        .method(Method::POST)
        .uri("/v1/items")
        .header(header::COOKIE, "garda_access=valid-jwt")
        .body(Body::from("{}"))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Cookie auth WITH valid Origin + matching double-submit CSRF token MUST succeed (200).
    let req = Request::builder()
        .method(Method::POST)
        .uri("/v1/items")
        .header(header::ORIGIN, "https://app.gardainflasi.id")
        .header(header::COOKIE, "garda_access=valid-jwt; garda_csrf=tok123")
        .header("x-csrf-token", "tok123")
        .body(Body::from("{}"))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Cookie auth WITH foreign Origin MUST be rejected (403).
    let req = Request::builder()
        .method(Method::POST)
        .uri("/v1/items")
        .header(header::ORIGIN, "https://evil.example")
        .header(header::COOKIE, "garda_access=valid-jwt; garda_csrf=tok123")
        .header("x-csrf-token", "tok123")
        .body(Body::from("{}"))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // Bearer header auth bypasses CSRF check (200).
    let req = Request::builder()
        .method(Method::POST)
        .uri("/v1/items")
        .header(header::AUTHORIZATION, "Bearer valid-jwt")
        .body(Body::from("{}"))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn sec12_body_limit_enforced_without_content_length() {
    let app = test_router();
    let oversized = vec![b'a'; 70 * 1024]; // > 64 KB default limit, NO Content-Length header
    let req = Request::builder()
        .method(Method::POST)
        .uri("/v1/items")
        .header(header::AUTHORIZATION, "Bearer valid-jwt")
        .body(Body::from(oversized))
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn sec17_cors_default_deny_for_unmatched_paths() {
    let app = test_router();
    let req = Request::builder()
        .method(Method::GET)
        .uri("/v1/users")
        .header(header::ORIGIN, "https://app.gardainflasi.id")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    assert!(resp.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
}

#[tokio::test]
async fn sanitizes_unsafe_x_request_id_header() {
    let app = test_router();

    // Unsafe characters (space / angle brackets / excessive length) MUST be replaced with UUID v4.
    let req = Request::builder()
        .method(Method::GET)
        .uri("/v1/unmatched")
        .header("x-request-id", "bad<script> id")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let rid = resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap();
    assert_ne!(rid, "bad<script> id");
    assert!(kernel::is_safe_request_id(rid));
    assert_eq!(rid.len(), 36);

    // Safe request ID is preserved verbatim.
    let req = Request::builder()
        .method(Method::GET)
        .uri("/v1/unmatched")
        .header("x-request-id", "trace-abc_123.45")
        .body(Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let rid = resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap();
    assert_eq!(rid, "trace-abc_123.45");
}

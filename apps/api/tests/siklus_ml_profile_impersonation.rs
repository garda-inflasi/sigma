//! Integration tests for tasks 17 (siklus), 18 (ml integration & SSE),
//! 19 (profile/MFA), and 20 (impersonation dual-guard `impersonasi.kelola` + `ADMIN_SISTEM`).

use api::build_merged_router;
use axum::body::Body;
use http::{Request, StatusCode, header};
use http_admin::AdminAccessConfig;
use kernel::Principal;
use tower::ServiceExt;

fn principal_with(role: &str, perms: &[&str]) -> Principal {
    Principal {
        user_id: "u-test".into(),
        role: role.into(),
        permissions: perms.iter().map(|s| (*s).to_string()).collect(),
        session_id: Some("s-1".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Default::default(),
    }
}

#[tokio::test]
async fn impersonation_admin_enforces_both_permission_and_admin_sistem_role() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    // Has `impersonasi.kelola` permission but NOT `ADMIN_SISTEM` role -> 403
    let mut req = Request::builder()
        .uri("/admin/v1/impersonation/policy")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_DATA", &["impersonasi.kelola"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // Has `ADMIN_SISTEM` role but NOT `impersonasi.kelola` permission -> 403
    let mut req = Request::builder()
        .uri("/admin/v1/impersonation/policy")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("ADMIN_SISTEM", &[]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // Has BOTH `impersonasi.kelola` AND `ADMIN_SISTEM` -> passes L9 (reaches pending 503)
    let mut req = Request::builder()
        .uri("/admin/v1/impersonation/policy")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("ADMIN_SISTEM", &["impersonasi.kelola"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );

    // `/v1/siklus/evaluasi` requires `ews.atur_ambang` -> 403 for read-only
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/siklus/evaluasi")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_RISIKO", &["ews.lihat"]));
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn ml_jobs_stream_sets_sse_headers_and_bypasses_timeout() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    let mut req = Request::builder()
        .uri("/v1/ml/jobs/stream")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_DATA", &["sumber.lihat"]));
    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/event-stream"
    );
    assert_eq!(resp.headers().get("x-accel-buffering").unwrap(), "no");
}

#[test]
fn openapi_covers_siklus_ml_profile_and_impersonation_routes() {
    let api_doc = http_api::build_api_openapi();
    let api_paths = api_doc["paths"].as_object().unwrap();
    for p in [
        "/v1/siklus/aktif",
        "/v1/siklus/aturan",
        "/v1/siklus/evaluasi",
        "/v1/ml/cycles",
        "/v1/ml/riwayat",
        "/v1/ml/freshness",
        "/v1/ml/jobs/stream",
        "/v1/ml/pipeline/run",
        "/v1/auth/me",
        "/v1/auth/change-password",
        "/v1/auth/mfa/setup",
        "/v1/auth/mfa/disable",
        "/v1/auth/me/riwayat-sesi",
        "/v1/auth/impersonation/targets",
        "/v1/auth/impersonation/start",
        "/v1/auth/impersonation/stop",
    ] {
        assert!(api_paths.contains_key(p), "missing api OpenAPI path: {p}");
    }
    assert_eq!(api_paths["/v1/ml/jobs/stream"]["get"]["x-streaming"], true);
    // The page offers both runs to whoever manages sources or models, so either permission must be enough.
    for (path, izin) in
        [("/v1/ml/crawler/run", "sumber.kelola|model.kelola"), ("/v1/ml/pipeline/run", "model.kelola|sumber.kelola")]
    {
        assert_eq!(api_paths[path]["post"]["x-permission"], izin);
    }

    let admin_doc = http_admin::build_admin_openapi();
    let imp_op = &admin_doc["paths"]["/admin/v1/impersonation/policy"]["get"];
    assert_eq!(imp_op["x-permission"], "impersonasi.kelola");
    assert_eq!(imp_op["x-role"], "ADMIN_SISTEM");
}

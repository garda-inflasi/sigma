#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use crawler::control::{ControlRunExecutor, CrawlerControlState, build_control_router};
use crawler::ops::{ReadinessState, build_ops_router};
use crawler::polite_http::{parse_robots, redact_secrets, validate_outbound_url};
use serde_json::{Value, json};
use tower::ServiceExt;

#[test]
fn robots_txt_and_ssrf_and_secret_redaction() {
    let robots = "User-agent: *\nDisallow: /alerts/\nAllow: /alerts/public/\n";
    let policy = parse_robots(robots, "garda-crawler/2.0");
    assert!(!policy.is_allowed("/alerts/nowcast/id"));
    assert!(policy.is_allowed("/alerts/public/feed"));
    assert!(policy.is_allowed("/publik/prakiraan-cuaca"));

    // SSRF guards
    assert!(validate_outbound_url("file:///etc/passwd", false).is_err());
    assert!(validate_outbound_url("http://127.0.0.1:8080/secret", false).is_err());
    assert!(validate_outbound_url("http://169.254.169.254/latest/meta-data/", false).is_err());
    assert!(validate_outbound_url("http://10.0.0.1/internal", false).is_err());
    assert!(validate_outbound_url("https://api.bmkg.go.id/publik/prakiraan-cuaca", false).is_ok());

    // Secret redaction
    let secrets = vec!["SUPER_SECRET_XYZ".to_string()];
    let raw = "GET https://api.bps.go.id/key/SECRET_PATH?api_key=ABC&token=DEF msg=SUPER_SECRET_XYZ";
    let masked = redact_secrets(raw, &secrets);
    assert!(!masked.contains("SECRET_PATH"));
    assert!(!masked.contains("ABC"));
    assert!(!masked.contains("DEF"));
    assert!(!masked.contains("SUPER_SECRET_XYZ"));
}

#[tokio::test]
async fn control_http_contract_matches_python_test_control_http() {
    let control = CrawlerControlState::new();
    let captured = Arc::new(Mutex::new(Vec::<(Vec<String>, bool, String)>::new()));
    let cap_clone = captured.clone();
    let exec: ControlRunExecutor = Arc::new(move |_st, sources, failed_only, job_id| {
        if let Ok(mut guard) = cap_clone.lock() {
            guard.push((sources, failed_only, job_id));
        }
    });
    let app = build_control_router(control.clone(), None, exec);

    // GET /health -> 200 {"ok": true}
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 4096).await.expect("bytes")).expect("json");
    assert_eq!(body, json!({"ok": true}));

    // GET /status -> exact keys
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/status").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::OK);
    let status: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 8192).await.expect("bytes")).expect("json");
    assert_eq!(status["berjalan"], json!(false));
    for key in ["job_id", "sumber", "gagal_saja", "tahap", "progress_pct", "logs", "hasil", "jadwal", "slot_terakhir"] {
        assert!(status.get(key).is_some(), "missing status key: {key}");
    }

    // POST /run -> 202 accepted
    let run_req = Request::builder()
        .method(Method::POST)
        .uri("/run")
        .header("content-type", "application/json")
        .body(Body::from(json!({"sumber": ["PIHPS", "BMKG"], "gagal_saja": false, "job_id": "j-1"}).to_string()))
        .expect("req");
    let resp = app.clone().oneshot(run_req).await.expect("resp");
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let acc: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 8192).await.expect("bytes")).expect("json");
    assert_eq!(acc["accepted"], json!(true));
    assert_eq!(acc["state"]["berjalan"], json!(true));

    // Double run while active -> 409 SEDANG_BERJALAN
    let dup_req = Request::builder()
        .method(Method::POST)
        .uri("/run")
        .header("content-type", "application/json")
        .body(Body::from(json!({"sumber": ["PIHPS"], "job_id": "j-2"}).to_string()))
        .expect("req");
    let resp = app.oneshot(dup_req).await.expect("resp");
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let conflict: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 8192).await.expect("bytes")).expect("json");
    assert_eq!(conflict["error"], json!("SEDANG_BERJALAN"));
    assert_eq!(
        *captured.lock().expect("lock"),
        vec![(vec!["PIHPS".into(), "BMKG".into()], false, "j-1".into())]
    );
}

#[tokio::test]
async fn ops_router_healthz_and_readyz_behave_properly() {
    let readiness = ReadinessState::new();
    let app = build_ops_router(readiness.clone(), None);
    let resp = app
        .clone()
        .oneshot(Request::builder().uri("/readyz").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::OK);

    readiness.shutting_down.store(true, std::sync::atomic::Ordering::Release);
    let resp = app
        .oneshot(Request::builder().uri("/readyz").body(Body::empty()).expect("req"))
        .await
        .expect("resp");
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

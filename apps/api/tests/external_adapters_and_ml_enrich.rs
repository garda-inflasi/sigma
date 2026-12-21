//! Integration tests for external/internal HTTP adapters:
//! - `ml_enrich_middleware` (`ml` enrichment without mutating `data`, `saring_demo_data` in `prod`)
//! - `MlServiceClient` isolated `503` & circuit breaker
//! - `ClaudeBriefAdapter` key redaction & template fallback
//! - `ValhallaAdapter` `exclude_polygons` & Haversine fallback
#![allow(deprecated)]

use std::sync::Arc;
use std::time::Duration;

use api::build_live_router;
use axum::body::{Body, to_bytes};
use axum::routing::get;
use axum::{Json, Router};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use http_api::ml_client::MlServiceClient;
use http_api::ml_enrich::ml_enrich_middleware;
use kernel::SecretString;
use llm_claude::{ClaudeBriefAdapter, DEFAULT_ANTHROPIC_ENDPOINT};
use policy_brief::BriefFacts;
use routing_valhalla::ValhallaAdapter;
use serde_json::{Value, json};
use spasial::Koordinat;
use tower::ServiceExt;

#[tokio::test]
async fn ml_enrich_middleware_filters_demo_in_prod_and_preserves_data() {
    let app = Router::new()
        .route(
            "/v1/sample",
            get(|| async {
                Json(json!({
                    "code": "OK",
                    "data": [
                        { "id": 1, "nama": "Riil" },
                        { "id": 2, "nama": "DemoRow", "is_demo": true },
                        { "id": 3, "nama": "StageRow", "data_env": "staging" }
                    ]
                }))
            }),
        )
        .layer(axum::middleware::from_fn(ml_enrich_middleware));

    // Prod mode strips demo/staging rows & adds `ml` without touching real row data.
    let resp_prod = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/sample")
                .header("x-garda-data-env", "prod")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_prod.status(), StatusCode::OK);
    let body_prod: Value =
        serde_json::from_slice(&to_bytes(resp_prod.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(body_prod["data_env"], "prod");
    assert_eq!(body_prod["ml"]["engine"], "mlv2-rust");
    assert_eq!(body_prod["ml"]["filtered_demo"], true);
    assert_eq!(body_prod["data"].as_array().unwrap().len(), 1);
    assert_eq!(body_prod["data"][0]["nama"], "Riil");

    // Staging mode keeps all 3 rows.
    let resp_stg = app
        .oneshot(
            Request::builder()
                .uri("/v1/sample")
                .header("x-garda-data-env", "staging")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let body_stg: Value =
        serde_json::from_slice(&to_bytes(resp_stg.into_body(), 1024 * 1024).await.unwrap()).unwrap();
    assert_eq!(body_stg["data_env"], "staging");
    assert_eq!(body_stg["data"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn ml_client_unreachable_degrades_to_isolated_503_and_trips_breaker() {
    let client = MlServiceClient::new(
        "http://127.0.0.1:1".into(),
        "http://127.0.0.1:1".into(),
    );
    for _ in 0..5 {
        let res = client
            .trigger_post(false, "/train", &json!({}), Duration::from_millis(300))
            .await;
        assert!(res.is_err());
    }
    assert!(client.is_open().await);

    // Public route stays 200 and `POST /v1/prediksi/latih` returns isolated 503
    // even when ML circuit breaker is completely open!
    let app = build_live_router(
        AdminAccessConfig::default(),
        None,
        G1LiveDeps {
            ml_client: Some(Arc::new(client)),
            ..G1LiveDeps::default()
        },
        None,
        100,
    )
    .unwrap();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/.well-known/jwks.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let mut ml_req = Request::builder()
        .method("POST")
        .uri("/v1/prediksi/latih")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    ml_req.extensions_mut().insert(kernel::Principal {
        user_id: uuid::Uuid::new_v4().to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: ["model.kelola".to_string()].into_iter().collect(),
        session_id: Some("s-ml".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: chrono::Utc::now(),
    });
    let ml_resp = app.oneshot(ml_req).await.unwrap();
    assert_eq!(ml_resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn valhalla_and_claude_adapters_redact_and_fallback_cleanly() {
    let polys = ValhallaAdapter::build_exclude_polygons(&[(5.55, 95.32, 300)]);
    assert_eq!(polys.len(), 1);
    assert_eq!(polys[0].first(), polys[0].last());

    let val = ValhallaAdapter::new(Some("http://127.0.0.1:1".into()));
    let d = val
        .compute_distance_async(
            Koordinat { lat: 5.55, lng: 95.32 },
            Koordinat { lat: 5.18, lng: 97.14 },
            &[(5.55, 95.32, 300)],
        )
        .await;
    assert_eq!(d.sumber, "haversine_fallback");

    let claude = ClaudeBriefAdapter::new(
        Some(SecretString::new("sk-ant-TEST-SECRET-DO-NOT-LOG")),
        "claude-sonnet-4-20250514".into(),
        DEFAULT_ANTHROPIC_ENDPOINT.into(),
    );
    assert!(!format!("{claude:?}").contains("sk-ant-TEST-SECRET-DO-NOT-LOG"));
    let claude_offline = ClaudeBriefAdapter::new(
        Some(SecretString::new("sk-ant-TEST-SECRET")),
        "claude-sonnet-4-20250514".into(),
        "http://127.0.0.1:1/v1/messages".into(),
    );
    let (brief, model) = claude_offline
        .generate_async(&BriefFacts {
            periode: "2026-12".into(),
            wilayah: "Aceh".into(),
            komoditas_utama: "Beras".into(),
            inflasi_mtm_pct: 0.8,
            jumlah_alert_kritis: 1,
        })
        .await;
    assert_eq!(model, "template_fallback");
    assert!(!brief.isi_markdown.is_empty());
}

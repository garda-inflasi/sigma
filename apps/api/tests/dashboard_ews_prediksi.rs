//! Integration tests for tasks 08 (dashboard operasional), 09 (dashboard eksekutif),
//! 10 (EWS SSE streaming), and 11 (prediksi & model.kelola guards).

use api::build_merged_router;
use axum::body::Body;
use http::{Request, StatusCode, header};
use http_admin::AdminAccessConfig;
use kernel::Principal;
use tower::ServiceExt;

fn principal_with(role: &str, perms: &[&str]) -> Principal {
    Principal {
        user_id: uuid::Uuid::nil().to_string(),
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
async fn dashboard_eksekutif_and_dual_permission_aktivitas_petugas() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    // `OPS_MAHASISWA` lacks `dashboard.eksekutif` -> 403
    let mut req = Request::builder()
        .uri("/v1/dashboard/eksekutif")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("OPS_MAHASISWA", &["harga.input"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // `dashboard.operasional` WITHOUT `harga.lihat` on `/aktivitas-petugas` -> 403
    let mut req = Request::builder()
        .uri("/v1/dashboard/operasional/aktivitas-petugas")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_MUTU", &["dashboard.operasional"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // With BOTH `dashboard.operasional` AND `harga.lihat` -> passes L9 (reaches pending 503)
    let mut req = Request::builder()
        .uri("/v1/dashboard/operasional/aktivitas-petugas")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(principal_with(
        "MANAJER_DATA",
        &["dashboard.operasional", "harga.lihat"],
    ));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );

    // `POST /v1/prediksi/latih` requires `model.kelola` -> 403 for read-only user
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/prediksi/latih")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("STRATEGIS_BI", &["prediksi.lihat"]));
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn ews_sse_stream_bypasses_short_timeout_and_sets_event_stream_headers() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    let mut req = Request::builder()
        .uri("/v1/ews/stream")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_RISIKO", &["ews.lihat"]));

    let resp = app.oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers().get(header::CONTENT_TYPE).unwrap(),
        "text/event-stream"
    );
    assert_eq!(resp.headers().get("x-accel-buffering").unwrap(), "no");
}

#[test]
fn api_openapi_covers_dashboard_eksekutif_ews_and_prediksi_paths() {
    let doc = http_api::build_api_openapi();
    let paths = doc["paths"].as_object().unwrap();

    for p in [
        "/v1/dashboard/operasional/kpi",
        "/v1/dashboard/operasional/aktivitas-petugas",
        "/v1/dashboard/operasional/stok",
        "/v1/dashboard/operasional/logistik",
        "/v1/dashboard/eksekutif",
        "/v1/ews",
        "/v1/ews/stream",
        "/v1/ews/evaluasi",
        "/v1/ews/notifikasi/langganan-push",
        "/v1/prediksi",
        "/v1/prediksi/simulasi",
        "/v1/prediksi/latih",
        "/v1/prediksi/registri/bulk",
    ] {
        assert!(paths.contains_key(p), "missing OpenAPI path: {p}");
    }

    assert_eq!(
        paths["/v1/dashboard/operasional/aktivitas-petugas"]["get"]["x-secondary-permission"],
        "harga.lihat"
    );
    assert_eq!(paths["/v1/ews/stream"]["get"]["x-streaming"], true);
    assert_eq!(
        paths["/v1/prediksi/latih"]["post"]["x-permission"],
        "model.kelola"
    );
}

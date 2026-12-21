//! Integration & fixture-parity tests for tasks 04 (master), 05 (ingestion),
//! 06 (harga), and 07 (lapangan), plus OWASP disallowed-character rejection checks.

use api::build_merged_router;
use axum::body::Body;
use http::{Request, StatusCode, header};
use http_admin::AdminAccessConfig;
use ingestion::{parse_bmkg_forecast, parse_bps_datacontent, parse_pihps_grid};
use kernel::Principal;
use tower::ServiceExt;

#[test]
fn ingestion_parsers_match_rust_crawler_fixtures() {
    // 1. PIHPS pihps_grid_banda_aceh.json
    let pihps_raw =
        std::fs::read("../../apps/crawler/tests/fixtures/pihps_grid_banda_aceh.json")
            .expect("read pihps fixture");
    let (records, skipped) = parse_pihps_grid(&pihps_raw).unwrap();
    assert!(!records.is_empty());
    // Must skip `"-"` cells on 17/11/2026!
    assert!(skipped > 0, "expected '-' PIHPS cells to be skipped, got {skipped}");
    assert!(
        records
            .iter()
            .any(|r| r.commodity_name.trim() == "Cabai Merah Keriting" && r.price.value() == 71_250)
    );
    assert!(
        records
            .iter()
            .any(|r| r.commodity_name == "Beras Kualitas Super I" && r.price.value() == 17_250)
    );

    // 2. BMKG bmkg_banda_aceh.json
    let bmkg_raw = std::fs::read("../../apps/crawler/tests/fixtures/bmkg_banda_aceh.json")
        .expect("read bmkg fixture");
    let weather = parse_bmkg_forecast(&bmkg_raw).unwrap();
    assert!(!weather.is_empty());
    assert_eq!(weather[0].adm4, "11.71.01.2001");
    assert_eq!(weather[0].temp_c, 28.0);
    assert_eq!(weather[0].humidity_pct, 80.0);

    // 3. BPS bps_inflasi_yoy_2025.json
    let bps_raw = std::fs::read("../../apps/crawler/tests/fixtures/bps_inflasi_yoy_2025.json")
        .expect("read bps fixture");
    let bps = parse_bps_datacontent(&bps_raw).unwrap();
    assert_eq!(bps.len(), 5);
    assert!(bps.iter().any(|r| r.key == "11711201259" && (r.value - 2.5).abs() < f64::EPSILON));
}

#[tokio::test]
async fn master_direct_admin_route_enforces_admin_sistem_role_and_body_limits() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    // Non-admin user calling `/admin/v1/master/langsung/komoditas` -> L9 403
    let mut req = Request::builder()
        .method("POST")
        .uri("/admin/v1/master/langsung/komoditas")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut().insert(Principal {
        user_id: "u-non-admin".into(),
        role: "MANAJER_DATA".into(),
        permissions: vec!["master.setujui".into()],
        session_id: Some("s-1".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Default::default(),
    });
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // ADMIN_SISTEM passes L9 (reaches pending adapter 503 with valid payload)
    let mut req = Request::builder()
        .method("POST")
        .uri("/admin/v1/master/langsung/komoditas")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"kode":"UJI-1","nama":"Uji","kategori":"Uji","satuan":"kg","harga_acuan":1000,"shelf_life_hari":7}"#))
        .unwrap();
    req.extensions_mut().insert(Principal {
        user_id: "u-admin".into(),
        role: "ADMIN_SISTEM".into(),
        permissions: vec![],
        session_id: Some("s-2".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Default::default(),
    });
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);

    // ADMIN_SISTEM sending HTML/script injection in master payload -> 400 VALIDATION_FAILED
    let mut req_xss = Request::builder()
        .method("POST")
        .uri("/admin/v1/master/langsung/komoditas")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"nama":"<script>alert(1)</script>"}"#))
        .unwrap();
    req_xss.extensions_mut().insert(Principal {
        user_id: "u-admin".into(),
        role: "ADMIN_SISTEM".into(),
        permissions: vec![],
        session_id: Some("s-2".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Default::default(),
    });
    assert_eq!(
        app.clone().oneshot(req_xss).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    // ADMIN_SISTEM sending unknown entity -> 400 VALIDATION_FAILED
    let mut req_bad_ent = Request::builder()
        .method("POST")
        .uri("/admin/v1/master/langsung/users")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req_bad_ent.extensions_mut().insert(Principal {
        user_id: "u-admin".into(),
        role: "ADMIN_SISTEM".into(),
        permissions: vec![],
        session_id: Some("s-2".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Default::default(),
    });
    assert_eq!(
        app.clone().oneshot(req_bad_ent).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    // `POST /v1/harga/bulk` > 256 KB -> L3 413
    let req = Request::builder()
        .method("POST")
        .uri("/v1/harga/bulk")
        .header(header::CONTENT_LENGTH, 300 * 1024)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // `POST /v1/lapangan/harga/1/foto` allows 2 MB (<= 5 MB) past L3 -> reaches handler (401 w/o principal), rejects 6 MB -> L3 413
    let req_ok = Request::builder()
        .method("POST")
        .uri("/v1/lapangan/harga/1/foto")
        .header(header::CONTENT_LENGTH, 2 * 1024 * 1024)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(req_ok).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let req_big = Request::builder()
        .method("POST")
        .uri("/v1/lapangan/harga/1/foto")
        .header(header::CONTENT_LENGTH, 6 * 1024 * 1024)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(req_big).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[test]
fn api_openapi_covers_all_master_sumber_harga_and_lapangan_paths() {
    let api_doc = http_api::build_api_openapi();
    let paths = api_doc["paths"].as_object().unwrap();

    for p in [
        "/v1/master/komoditas",
        "/v1/master/kecamatan",
        "/v1/master/perubahan/{id}/setujui",
        "/v1/sumber-data",
        "/v1/sumber-data/pipeline",
        "/v1/sumber-data/{id}/jalankan",
        "/v1/harga",
        "/v1/harga/{id}/lineage",
        "/v1/harga/bulk",
        "/v1/lapangan/tugas/saya",
        "/v1/lapangan/harga/{id}/foto",
        "/v1/lapangan/kode-etik/setuju",
    ] {
        assert!(paths.contains_key(p), "missing OpenAPI path: {p}");
    }
}

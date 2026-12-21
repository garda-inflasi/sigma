//! Integration & contract-parity tests for tasks 12 (spasial), 13 (cold-storage),
//! 14 (intervensi), 15 (policy-brief), and 16 (kpi).

use api::build_merged_router;
use axum::body::Body;
use http::{Request, StatusCode, header};
use http_admin::AdminAccessConfig;
use intervensi::TAHAP_CATALOG;
use kernel::Principal;
use serde_json::Value;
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

#[test]
fn intervensi_tahap_catalog_matches_contracts_json_verbatim() {
    let raw = std::fs::read_to_string("../../packages/contracts/intervensi-tahap.json")
        .expect("read packages/contracts/intervensi-tahap.json");
    let items: Vec<Value> = serde_json::from_str(&raw).unwrap();
    assert_eq!(items.len(), TAHAP_CATALOG.len());

    for (json_item, rust_def) in items.iter().zip(TAHAP_CATALOG.iter()) {
        assert_eq!(json_item["siklus"].as_str(), Some(rust_def.siklus));
        assert_eq!(json_item["kode"].as_str(), Some(rust_def.kode));
        assert_eq!(json_item["urutan"].as_u64(), Some(u64::from(rust_def.urutan)));
        assert_eq!(
            json_item["izin_dibutuhkan"].as_str(),
            Some(rust_def.izin_dibutuhkan)
        );
    }
}

#[tokio::test]
async fn guards_and_batch_limits_work_for_spasial_cs_intervensi_brief_and_kpi() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    // `POST /v1/spasial/gangguan-jalan` requires `logistik.kelola` -> 403 for viewer
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/spasial/gangguan-jalan")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_KEBIJAKAN", &["spasial.lihat"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // `POST /v1/cold-storage/telemetri/batch` > 256 KB -> 413
    let req = Request::builder()
        .method("POST")
        .uri("/v1/cold-storage/telemetri/batch")
        .header(header::CONTENT_LENGTH, 300 * 1024)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // `POST /v1/policy-brief/generate` requires `brief.susun` -> 403 for reader
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/policy-brief/generate")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("STRATEGIS_BI", &["brief.lihat"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    // `GET /v1/kpi/export` requires `kpi.lihat` -> 403 without perm, passes L9 with perm
    let mut req = Request::builder()
        .uri("/v1/kpi/export")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("OPS_MAHASISWA", &["harga.input"]));
    assert_eq!(
        app.clone().oneshot(req).await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    let mut req = Request::builder()
        .uri("/v1/kpi/export")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("STRATEGIS_BI", &["kpi.lihat"]));
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[test]
fn api_openapi_covers_spasial_cs_intervensi_brief_and_kpi_paths() {
    let doc = http_api::build_api_openapi();
    let paths = doc["paths"].as_object().unwrap();

    for p in [
        "/v1/spasial/jarak",
        "/v1/spasial/gangguan-jalan",
        "/v1/spasial/optimasi-rute",
        "/v1/cold-storage",
        "/v1/cold-storage/telemetri/batch",
        "/v1/cold-storage/transaksi",
        "/v1/intervensi",
        "/v1/intervensi/tahap",
        "/v1/intervensi/persetujuan/{pid}/keputusan",
        "/v1/intervensi/{id}/tahap",
        "/v1/policy-brief",
        "/v1/policy-brief/generate",
        "/v1/kpi",
        "/v1/kpi/export",
        "/v1/kpi/{kode}/riwayat",
    ] {
        assert!(paths.contains_key(p), "missing OpenAPI path: {p}");
    }

    assert_eq!(
        paths["/v1/policy-brief/generate"]["post"]["x-timeout-secs"],
        120
    );
    assert_eq!(
        paths["/v1/spasial/gangguan-jalan"]["post"]["x-permission"],
        "logistik.kelola"
    );
}

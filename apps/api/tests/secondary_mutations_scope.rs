//! Integration tests for secondary mutations, fail-closed `CakupanPeran`,
//! Photo storage: real JPEG/PNG byte-for-byte roundtrip, and `ADMIN_SISTEM` direct master guard.

use api::build_merged_router;
use axum::body::Body;
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use kernel::Principal;
use lapangan::application::ports::outbound::PenyimpananFoto;
use lapangan::{ImageFormat, new_safe_photo_key, sniff_image_magic_bytes};
use object_store_adapter::foto::FotoLokal;
use postgres_primary::CakupanPeran;
use tower::ServiceExt;
use uuid::Uuid;

fn principal_with(role: &str, perms: &[&str]) -> Principal {
    Principal {
        user_id: Uuid::new_v4().to_string(),
        role: role.into(),
        permissions: perms.iter().map(|s| (*s).to_string()).collect(),
        session_id: Some("s-1".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    }
}

#[tokio::test]
async fn photo_storage_real_jpeg_and_png_byte_for_byte_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("garda-photo-test-{}", Uuid::new_v4()));
    let storage = FotoLokal::new(tmp.clone());

    // Minimal valid JPEG & PNG magic-byte payloads.
    let jpeg_bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0xFF, 0xD9];
    let png_bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R'];

    assert_eq!(sniff_image_magic_bytes(&jpeg_bytes).unwrap(), ImageFormat::Jpeg);
    assert_eq!(sniff_image_magic_bytes(&png_bytes).unwrap(), ImageFormat::Png);

    let jk = new_safe_photo_key(ImageFormat::Jpeg);
    let pk = new_safe_photo_key(ImageFormat::Png);
    storage.simpan(&jk, jpeg_bytes.as_slice().into()).await.unwrap();
    storage.simpan(&pk, png_bytes.as_slice().into()).await.unwrap();

    assert_eq!(storage.ambil(&jk).await.unwrap(), Some(jpeg_bytes));
    assert_eq!(storage.ambil(&pk).await.unwrap(), Some(png_bytes));

    // Path traversal MUST be rejected.
    assert!(storage.ambil("../etc/passwd").await.is_err());

    storage.hapus(&jk).await.unwrap();
    storage.hapus(&pk).await.unwrap();
    let _ = tokio::fs::remove_dir_all(&tmp).await;
}

#[tokio::test]
async fn master_direct_requires_admin_sistem_and_routes_enforce_permissions() {
    let app = build_merged_router(AdminAccessConfig::default(), None).unwrap();

    // Non-ADMIN_SISTEM even WITH `master.setujui` -> 403 on emergency direct CRUD.
    let mut req = Request::builder()
        .method("POST")
        .uri("/admin/v1/master/langsung/pasar")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("MANAJER_DATA", &["master.setujui"]));
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    // Cold storage bulk requires `coldstorage.kelola`.
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/cold-storage/bulk")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("OPS_MAHASISWA", &["coldstorage.lihat"]));
    assert_eq!(app.clone().oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);

    // Intervensi create requires `intervensi.kelola`.
    let mut req = Request::builder()
        .method("POST")
        .uri("/v1/intervensi")
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    req.extensions_mut()
        .insert(principal_with("OPS_MAHASISWA", &["intervensi.lihat"]));
    assert_eq!(app.oneshot(req).await.unwrap().status(), StatusCode::FORBIDDEN);
}

#[test]
fn cakupan_peran_two_endpoint_and_closed_semantics() {
    let uid = Uuid::new_v4();
    let other = Uuid::new_v4();
    let closed = CakupanPeran::closed();
    assert!(!closed.allows_entry(Some("1171"), Some(uid)));
    assert!(!closed.allows_two_endpoints("1171", "1101"));

    let koor = CakupanPeran::from_role("OPS_KOORDINATOR", Some("1171".into()), uid);
    assert!(koor.allows_two_endpoints("1171", "1101"));
    assert!(koor.allows_two_endpoints("1101", "1171"));
    assert!(!koor.allows_two_endpoints("1102", "1103"));
    assert!(!koor.allows_entry(Some("1102"), Some(other)));
}

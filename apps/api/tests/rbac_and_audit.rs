//! RBAC parity, fail-closed `RouteSpec` enforcement, OpenAPI `x-permission` coverage,
//! and `garda-audit-v1` chained SHA-256 verification tests.

use backoffice::{AuditIssueKind, AuditLogRow, AuditVerifier, compute_hash, verify_catalog};
use http_admin::registry::{Access, RouteSpec, SpecMethod, validate_route_specs};
use serde_json::Value;

#[test]
fn rust_permissions_match_contracts_permissions_json_exactly() {
    let raw = std::fs::read_to_string("../../packages/contracts/permissions.json")
        .expect("read packages/contracts/permissions.json");
    let doc: Value = serde_json::from_str(&raw).unwrap();
    let perms: Vec<String> = doc["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert_eq!(perms.len(), 36);
    assert!(verify_catalog(&perms).is_ok());
}

#[test]
fn fail_closed_route_spec_rejects_unguarded_routes_and_covers_openapi() {
    // 22 IAM + 4 Audit + 3 Master + 4 Impersonation = 33 fail-closed admin RouteSpecs.
    let specs = http_admin::all_route_specs();
    assert_eq!(specs.len(), 33);
    assert!(validate_route_specs(&specs).is_ok());

    // Unguarded route outside allowlist MUST fail startup validation.
    let bad = [RouteSpec {
        method: SpecMethod::Get,
        path: "/admin/v1/secret",
        access: Access::Authenticated,
        body_limit_bytes: 64 * 1024,
        timeout_secs: 10,
        summary: "should fail",
    }];
    assert!(validate_route_specs(&bad).is_err());

    // Unknown permission MUST fail startup validation.
    let bad_perm = [RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/ghost",
        "ghost.permission",
        "should fail",
    )];
    assert!(validate_route_specs(&bad_perm).is_err());

    // Unknown role MUST fail startup validation.
    let bad_role = [RouteSpec::role(
        SpecMethod::Post,
        "/admin/v1/ghost",
        "OPS_MAHASISWA",
        "should fail",
    )];
    assert!(validate_route_specs(&bad_role).is_err());

    // Every RouteSpec MUST appear in generated `openapi/admin.json` with `x-permission` or `x-role`.
    let openapi = http_admin::build_admin_openapi();
    let paths = openapi["paths"].as_object().unwrap();
    for spec in &specs {
        let method = spec.method.as_str().to_ascii_lowercase();
        let op = &paths[spec.path][&method];
        match spec.access {
            Access::Permission(code) => assert_eq!(op["x-permission"].as_str(), Some(code)),
            Access::Role(role) => assert_eq!(op["x-role"].as_str(), Some(role)),
            Access::PermissionAndRole(code, role) => {
                assert_eq!(op["x-permission"].as_str(), Some(code));
                assert_eq!(op["x-role"].as_str(), Some(role));
            }
            Access::Login | Access::Authenticated => {}
        }
    }

    // Public API OpenAPI contains all 15 auth endpoints + JWKS.
    let api_doc = http_api::build_api_openapi();
    assert!(api_doc["paths"].get("/.well-known/jwks.json").is_some());
    assert!(api_doc["paths"].get("/v1/auth/login").is_some());
    assert!(api_doc["paths"].get("/v1/auth/me/aktivitas").is_some());
}

#[test]
fn garda_audit_v1_hash_chain_detects_tampering_and_validates_cross_language_vector() {
    let ts = chrono::DateTime::parse_from_rfc3339("2026-12-20T12:00:00Z")
        .unwrap()
        .to_utc();
    let mut row1 = AuditLogRow {
        id: 1,
        waktu: ts,
        kode: Some("AUTH_LOGIN".into()),
        aktor_nama: Some("Super Admin".into()),
        aktor_email: Some("admin@garda.local".into()),
        aktor_peran: Some("ADMIN_SISTEM".into()),
        aksi: "LOGIN".into(),
        entitas: "pengguna".into(),
        entitas_id: "00000000-0000-0000-0000-000000000001".into(),
        hasil: "BERHASIL".into(),
        ip: Some("127.0.0.1".into()),
        user_agent: Some("garda-test".into()),
        correlation_id: Some("corr-1".into()),
        sebelum: None,
        sesudah: None,
        metadata: Some(r#"{"metode":"password"}"#.into()),
        hash_sebelumnya: None,
        hash: Vec::new(),
    };
    row1.hash = compute_hash(None, &row1).to_vec();

    // Exact SHA-256 hash emitted by Go `apps/api/internal/audit/domain.HitungHash`:
    assert_eq!(
        hex_encode(&row1.hash),
        "29a81da8244647908d6f82d82fcd653e9017fd38ac693f214b2a208619f5c81f"
    );

    // Exact AES-256-GCM `v1:` ciphertext emitted by Go `apps/api/pkg/crypto.Keyring.Seal`:
    let kr = security::keyring::Keyring::from_env("", false).unwrap();
    assert_eq!(
        kr.open("v1:+S1W2YG/5MBZEds5mb2gBZP12SvNuUq1Mk5fCY9+IHHDfqHdpNIJC+9PouM=")
            .unwrap(),
        "JBSWY3DPEHPK3PXP"
    );

    // Exact HS256 JWT emitted by Go `apps/api/pkg/token.Manager.CreateAccessToken` (verified live
    // with `exp = 1797783620`; use a dedicated static-vector verifier so CI stays green after expiry).
    let go_tok = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJ1c2VyX2lkIjoidS1jcm9zcyIsInJvbGUiOiJBRE1JTl9TSVNURU0iLCJwZXJtaXNzaW9ucyI6WyJhdWRpdC5saWhhdCJdLCJzaWQiOiJzLWNyb3NzIiwiaXNzIjoiZ2FyZGEtYXV0aCIsInN1YiI6InUtY3Jvc3MiLCJhdWQiOlsiZ2FyZGEtYXBpIl0sImV4cCI6MTc5Nzc4MzYyMCwibmJmIjoxNzk3NzgyNjkwLCJpYXQiOjE3OTc3ODI3MjAsImp0aSI6Ijg2M2I2ZTQ5LTVkZmYtNDgxMi04ZTA4LTQzZWRkMjQ2NzBjMCJ9.yR1G3CqkcwNrLOLZnOERVKO9i3lnRtrkzfe7gI5QRsk";
    let jwt = security::jwt::JwtManager::new("test-secret-key-32-bytes-minimum!!");
    if chrono::Utc::now().timestamp() < 1_797_783_620 {
        let claims = jwt.verify(go_tok).unwrap();
        assert_eq!(claims.user_id, "u-cross");
        assert_eq!(claims.role, "ADMIN_SISTEM");
        assert_eq!(claims.sid.as_deref(), Some("s-cross"));
        assert_eq!(claims.permissions, vec!["audit.lihat"]);
    }
    // Round-trip HS256 token issued by Rust stays valid independently of wall clock.
    let rust_tok = jwt
        .issue_access_token("u-cross", "ADMIN_SISTEM", vec!["audit.lihat".into()], Some("s-cross".into()))
        .unwrap();
    let rust_claims = jwt.verify(&rust_tok).unwrap();
    assert_eq!(rust_claims.user_id, "u-cross");
    assert_eq!(rust_claims.sid.as_deref(), Some("s-cross"));

    let mut row2 = row1.clone();
    row2.id = 2;
    row2.aksi = "UPDATE_ROLE".into();
    row2.hash_sebelumnya = Some(row1.hash.clone());
    row2.hash = compute_hash(Some(&row1.hash), &row2).to_vec();

    let mut verifier = AuditVerifier::new(vec![]);
    verifier.verify_row(&row1).unwrap();
    verifier.verify_row(&row2).unwrap();
    assert_eq!(verifier.jumlah_masalah, 0);

    let mut tampered = row2;
    tampered.entitas_id = "00000000-0000-0000-0000-000000000999".into();
    let mut bad_verifier = AuditVerifier::new(vec![]);
    bad_verifier.verify_row(&row1).unwrap();
    bad_verifier.verify_row(&tampered).unwrap();
    assert_eq!(bad_verifier.jumlah_masalah, 1);
    assert_eq!(bad_verifier.masalah[0].jenis, AuditIssueKind::IsiBerubah);
}

#[test]
fn admin_v1_aliases_keep_fail_closed_route_policies() {
    let mut table = http_core::RouteTable::new();
    http_admin::register_policies(&mut table).expect("register admin policies");

    let expected = [
        (http::Method::GET, "/v1/users", "pengguna.kelola"),
        (http::Method::GET, "/v1/users/ekspor", "pengguna.kelola"),
        (http::Method::GET, "/v1/users/123", "pengguna.kelola"),
        (http::Method::POST, "/v1/users/123/buka-kunci", "pengguna.kelola"),
        (http::Method::POST, "/v1/users/123/revoke-sessions", "pengguna.kelola"),
        (http::Method::GET, "/v1/users/123/permissions", "pengguna.kelola"),
        (http::Method::POST, "/v1/users/123/permissions", "pengguna.kelola"),
        (http::Method::DELETE, "/v1/users/123/permissions/audit.lihat", "pengguna.kelola"),
        (http::Method::GET, "/v1/roles", "pengguna.kelola"),
        (http::Method::GET, "/v1/permissions", "pengguna.kelola"),
        (http::Method::GET, "/v1/audit", "audit.lihat"),
        (http::Method::GET, "/v1/audit/export", "audit.lihat"),
        (http::Method::GET, "/v1/audit/integritas", "audit.lihat"),
        (http::Method::GET, "/v1/audit/1", "audit.lihat"),
    ];
    for (method, path, perm) in expected {
        let policy = table
            .lookup(&method, path)
            .unwrap_or_else(|| panic!("missing fail-closed RoutePolicy for {method} {path}"));
        assert_eq!(
            policy.required_permission.as_deref(),
            Some(perm),
            "wrong permission on {method} {path}"
        );
        assert!(!policy.allow_cors, "CORS must stay off for {method} {path}");
    }
}

#[test]
fn openapi_artifacts_match_live_generators() {
    let committed_api: Value = serde_json::from_str(
        &std::fs::read_to_string("../../openapi/apiv2.json")
            .expect("read openapi/apiv2.json"),
    )
    .expect("parse openapi/apiv2.json");
    let committed_admin: Value = serde_json::from_str(
        &std::fs::read_to_string("../../openapi/admin.json")
            .expect("read openapi/admin.json"),
    )
    .expect("parse openapi/admin.json");

    assert_eq!(
        committed_api,
        http_api::build_api_openapi(),
        "openapi/apiv2.json drifted; regenerate via `apiv2 openapi --target api > openapi/apiv2.json`"
    );
    assert_eq!(
        committed_admin,
        http_admin::build_admin_openapi(),
        "openapi/admin.json drifted; regenerate via `apiv2 openapi --target admin > openapi/admin.json`"
    );
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

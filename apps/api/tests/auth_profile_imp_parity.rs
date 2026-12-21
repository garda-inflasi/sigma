//! Cross-language Go↔Rust `imp` JWT parity, MFA challenge audience separation,
//! secret/OTP/token redaction, QR SVG generation, and auth route wiring tests.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::body::Body;
use chrono::Utc;
use email_adapter::{EmailAdapter, EmailConfig};
use geoip::{GeoIpAdapter, parse_user_agent};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use kernel::{ImpersonatedBy, ImpersonationClaim, SecretString};
use security::jwt::{DEFAULT_API_AUDIENCE, DEFAULT_ISSUER, JwtManager};
use security::qr::{build_otpauth_uri, render_qr_data_url, render_qr_svg};
use security::totp::{hotp_code, verify_totp};
use serde_json::json;
use sso_oidc::{GOOGLE_AUTHORIZE_URL, GOOGLE_TOKEN_URL, GOOGLE_USERINFO_URL, SsoConfig, SsoOidcAdapter, generate_pkce_pair};
use tower::ServiceExt;

const TEST_SECRET: &str = "garda-cross-lang-test-secret-32b!";

fn admin_cfg() -> AdminAccessConfig {
    AdminAccessConfig {
        required_client_key: Some(SecretString::new("test-bff-key")),
    }
}

#[tokio::test]
async fn go_compatible_imp_jwt_claim_roundtrip_and_malformed_fail_closed() {
    let mgr = Arc::new(JwtManager::new(TEST_SECRET));
    let now = Utc::now().timestamp();

    // Exact wire JSON produced by Go `apps/api/pkg/token/impersonation.go` `WithImpersonation`.
    let go_wire_claims = json!({
        "user_id": "22222222-2222-2222-2222-222222222222",
        "role": "OPERATOR_DINAS",
        "permissions": ["harga.lihat"],
        "sid": "33333333-3333-3333-3333-333333333333",
        "metode_login": "password",
        "imp": {
            "id": "11111111-1111-1111-1111-111111111111",
            "by": {
                "user_id": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa",
                "name": "Super Admin",
                "email": "admin@gardainflasi.id",
                "role": "ADMIN_SISTEM"
            },
            "started_at": now - 60
        },
        "iss": DEFAULT_ISSUER,
        "aud": [DEFAULT_API_AUDIENCE],
        "exp": now + 900,
        "iat": now
    });

    let go_jwt = encode(
        &Header::new(Algorithm::HS256),
        &go_wire_claims,
        &EncodingKey::from_secret(TEST_SECRET.as_bytes()),
    )
    .expect("sign go wire jwt");

    // 1. Rust verifier parses Go wire format verbatim.
    let parsed = mgr.verify(&go_jwt).expect("rust verifies go jwt");
    let imp = parsed.imp.clone().expect("imp claim present");
    assert_eq!(
        imp,
        ImpersonationClaim {
            id: "11111111-1111-1111-1111-111111111111".into(),
            by: ImpersonatedBy {
                user_id: "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa".into(),
                name: "Super Admin".into(),
                email: "admin@gardainflasi.id".into(),
                role: "ADMIN_SISTEM".into(),
            },
            started_at: now - 60,
        }
    );
    assert!(imp.is_valid());

    // 2. Reverse direction: Rust-signed `imp` JWT serializes identical JSON keys for Go/Web.
    let rust_jwt = mgr.sign(&parsed).expect("rust signs imp jwt");
    let roundtrip = mgr.verify(&rust_jwt).expect("roundtrip verify");
    assert_eq!(roundtrip.imp, Some(imp));

    // 3. Fail-closed L7: without live PG/Redis session row, even valid Go `imp` JWT -> 401.
    let app = build_live_router(admin_cfg(), None, G1LiveDeps::default(), Some(Arc::clone(&mgr)), 100)
        .expect("build router");
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/auth/me")
                .header("authorization", format!("Bearer {go_jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 4. Malformed `imp` claim (blank `id`) -> 401 fail-closed (never treated as normal session).
    let bad_claims = json!({
        "user_id": "22222222-2222-2222-2222-222222222222",
        "role": "OPERATOR_DINAS",
        "permissions": [],
        "imp": {
            "id": "   ",
            "by": { "user_id": "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa" },
            "started_at": now
        },
        "iss": DEFAULT_ISSUER,
        "aud": [DEFAULT_API_AUDIENCE],
        "exp": now + 900
    });
    let bad_jwt = encode(
        &Header::new(Algorithm::HS256),
        &bad_claims,
        &EncodingKey::from_secret(TEST_SECRET.as_bytes()),
    )
    .unwrap();
    let bad_resp = app
        .oneshot(
            Request::builder()
                .uri("/v1/auth/me")
                .header("authorization", format!("Bearer {bad_jwt}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_resp.status(), StatusCode::UNAUTHORIZED);
}

#[test]
fn mfa_challenge_audience_separation_and_totp_replay_protection() {
    let mgr = JwtManager::new(TEST_SECRET);
    let access = mgr
        .issue_access_token("u-1", "ADMIN_SISTEM", vec![], Some("s-1".into()))
        .unwrap();
    let mfa = mgr
        .issue_mfa_challenge_token("u-1", "ADMIN_SISTEM", "sso_google")
        .unwrap();

    // Strict bidirectional audience separation.
    assert!(mgr.verify(&mfa).is_err());
    assert!(mgr.verify_mfa_challenge(&access).is_err());
    let mfa_claims = mgr.verify_mfa_challenge(&mfa).unwrap();
    assert_eq!(mfa_claims.metode_login.as_deref(), Some("sso_google"));

    // TOTP + replay protection + QR SVG/data URL.
    let secret = b"12345678901234567890";
    let ts = 1_700_000_010_i64;
    let step = ts / 30;
    let code = hotp_code(secret, step as u64);
    assert_eq!(verify_totp(secret, &code, ts, 0), Some(step));
    assert_eq!(verify_totp(secret, &code, ts, step), None);

    let uri = build_otpauth_uri("GardaInflasi", "user@gardainflasi.id", secret);
    let svg = render_qr_svg(&uri).unwrap();
    let data_url = render_qr_data_url(&uri).unwrap();
    assert!(svg.contains("<svg") && svg.contains("</svg>"));
    assert!(data_url.starts_with("data:image/svg+xml;base64,"));
}

#[tokio::test]
async fn adapters_redact_secrets_and_degrade_gracefully() {
    let email_cfg = EmailConfig {
        smtp_host: None,
        smtp_port: 1025,
        smtp_user: Some("mailer".into()),
        smtp_pass: Some(SecretString::new("SECRET_SMTP_PASS_999")),
        from_addr: "noreply@gardainflasi.id".into(),
        from_name: "Garda".into(),
        app_base_url: "http://localhost:3000".into(),
        allow_insecure_tls: true,
    };
    assert!(!format!("{email_cfg:?}").contains("SECRET_SMTP_PASS_999"));
    let email = EmailAdapter::new(email_cfg);
    email
        .send_password_reset("test@gardainflasi.id", "Tester", "SECRET_RESET_TOKEN_777")
        .await
        .unwrap();

    let sso_cfg = SsoConfig {
        enabled: true,
        client_id: "cid".into(),
        client_secret: SecretString::new("SECRET_OIDC_KEY_888"),
        redirect_uri: "http://localhost:3000/callback".into(),
        authorize_endpoint: GOOGLE_AUTHORIZE_URL.into(),
        token_endpoint: GOOGLE_TOKEN_URL.into(),
        userinfo_endpoint: GOOGLE_USERINFO_URL.into(),
        jwks_endpoint: sso_oidc::GOOGLE_JWKS_URL.into(),
        hosted_domain: None,
    };
    assert!(!format!("{sso_cfg:?}").contains("SECRET_OIDC_KEY_888"));
    let sso = SsoOidcAdapter::new(sso_cfg);
    let pkce = generate_pkce_pair();
    let auth_url = sso.build_authorize_url(&pkce).unwrap();
    assert!(auth_url.contains("code_challenge_method=S256"));
    assert!(!auth_url.contains(&pkce.code_verifier));

    let jwt_mgr = JwtManager::new("SECRET_JWT_SIGNING_KEY_555");
    assert!(!format!("{jwt_mgr:?}").contains("SECRET_JWT_SIGNING_KEY_555"));

    let geo = GeoIpAdapter::open_optional(None);
    assert!(!geo.is_loaded());
    assert_eq!(geo.lookup_str("127.0.0.1").unwrap().country.as_deref(), Some("LOCAL"));
    assert!(geo.lookup_str("8.8.8.8").is_none());
    let ua = parse_user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/537.36 Chrome/120.0.0.0 Safari/537.36");
    assert_eq!((ua.browser.as_str(), ua.os.as_str(), ua.device.as_str()), ("Chrome", "macOS", "Desktop"));
}

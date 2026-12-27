//! JWT HS256 issuer & verifier matching Go `apps/api/pkg/token/token.go` verbatim.

use std::collections::HashSet;

use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use kernel::{KernelError, TokenClaims};

pub const DEFAULT_ISSUER: &str = "garda-auth";
pub const DEFAULT_API_AUDIENCE: &str = "garda-api";
pub const MOBILE_API_AUDIENCE: &str = "garda-mobile";
pub const DEFAULT_MFA_AUDIENCE: &str = "garda-mfa";
pub const DEFAULT_CLOCK_SKEW_SECS: u64 = 30;
pub const DEFAULT_ACCESS_TTL_SECS: i64 = 15 * 60;
pub const DEFAULT_MFA_CHALLENGE_TTL_SECS: i64 = 5 * 60;

#[derive(Clone)]
pub struct JwtManager {
    secret: Vec<u8>,
    issuer: String,
    audience: String,
    clock_skew_secs: u64,
}

impl std::fmt::Debug for JwtManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JwtManager")
            .field("issuer", &self.issuer)
            .field("audience", &self.audience)
            .field("clock_skew_secs", &self.clock_skew_secs)
            .field("secret", &"[REDACTED]")
            .finish()
    }
}

impl JwtManager {
    pub fn new(secret: impl AsRef<[u8]>) -> Self {
        Self {
            secret: secret.as_ref().to_vec(),
            issuer: DEFAULT_ISSUER.into(),
            audience: DEFAULT_API_AUDIENCE.into(),
            clock_skew_secs: DEFAULT_CLOCK_SKEW_SECS,
        }
    }

    pub fn with_audience(mut self, aud: impl Into<String>) -> Self {
        self.audience = aud.into();
        self
    }

    pub fn sign(&self, claims: &TokenClaims) -> Result<String, KernelError> {
        // Mirror Go `pkg/token/token.go`: always include standard registered claims `sub` (= `user_id`)
        // and `nbf` (= `iat`), which Next.js BFF (`jose`) requires in `apps/web/src/lib/auth/resolve.ts`.
        #[derive(serde::Serialize)]
        struct WireClaims<'a> {
            sub: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            nbf: Option<i64>,
            #[serde(flatten)]
            inner: &'a TokenClaims,
        }
        let wire = WireClaims {
            sub: &claims.user_id,
            nbf: claims.iat,
            inner: claims,
        };
        encode(
            &Header::new(Algorithm::HS256),
            &wire,
            &EncodingKey::from_secret(&self.secret),
        )
        .map_err(|e| KernelError::Internal(format!("gagal menandatangani JWT: {e}")))
    }

    /// Sign an access token for the audience of this manager, so it is refused by the other API.
    pub fn sign_access(&self, claims: &TokenClaims) -> Result<String, KernelError> {
        self.sign(&TokenClaims { aud: vec![self.audience.clone()], ..claims.clone() })
    }

    /// The one refresh token that may replace `old`. Being derived, it can be sent again when the answer was lost,
    /// while the database still stores only hashes.
    pub fn refresh_successor(&self, old: &str) -> String {
        let key = crate::hmac_sha256(&self.secret, b"garda/refresh-key/v1");
        hex::encode(crate::hmac_sha256(&key, old.as_bytes()))
    }

    /// Verify HS256 JWT strictly rejecting `none`, wrong alg, wrong issuer, wrong audience, or expired tokens.
    pub fn verify(&self, token_str: &str) -> Result<TokenClaims, KernelError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.algorithms = vec![Algorithm::HS256];
        validation.iss = Some(HashSet::from([self.issuer.clone()]));
        validation.set_audience(&[self.audience.as_str()]);
        validation.leeway = self.clock_skew_secs;
        validation.validate_exp = true;

        let data = decode::<TokenClaims>(
            token_str,
            &DecodingKey::from_secret(&self.secret),
            &validation,
        )
        .map_err(|e| KernelError::Unauthorized(format!("token tidak valid: {e}")))?;

        Ok(data.claims)
    }

    /// Helper creating an access token compatible with Go `token.Manager`.
    pub fn issue_access_token(
        &self,
        user_id: impl Into<String>,
        role: impl Into<String>,
        permissions: Vec<String>,
        sid: Option<String>,
    ) -> Result<String, KernelError> {
        let now = Utc::now().timestamp();
        let claims = TokenClaims {
            user_id: user_id.into(),
            role: role.into(),
            permissions,
            wajib_ganti_password: false,
            wajib_setup_mfa: false,
            sid,
            metode_login: None,
            name: None,
            email: None,
            org: None,
            kab: None,
            imp: None,
            iss: self.issuer.clone(),
            aud: vec![self.audience.clone()],
            exp: now + DEFAULT_ACCESS_TTL_SECS,
            iat: Some(now),
            jti: None,
        };
        self.sign(&claims)
    }

    /// Verify a short-lived MFA challenge token strictly requiring `aud="garda-mfa"`.
    /// Regular `aud="garda-api"` access tokens are rejected automatically.
    pub fn verify_mfa_challenge(&self, token_str: &str) -> Result<TokenClaims, KernelError> {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.algorithms = vec![Algorithm::HS256];
        validation.iss = Some(HashSet::from([self.issuer.clone()]));
        validation.set_audience(&[DEFAULT_MFA_AUDIENCE]);
        validation.leeway = self.clock_skew_secs;
        validation.validate_exp = true;

        let data = decode::<TokenClaims>(
            token_str,
            &DecodingKey::from_secret(&self.secret),
            &validation,
        )
        .map_err(|e| KernelError::Unauthorized(format!("token tantangan MFA tidak valid: {e}")))?;

        Ok(data.claims)
    }

    /// Issue a short-lived MFA challenge token (`aud="garda-mfa"`, 5m TTL) carrying `metode_login`.
    /// Rejected automatically by regular access-token verifiers because audience differs.
    pub fn issue_mfa_challenge_token(
        &self,
        user_id: impl Into<String>,
        role: impl Into<String>,
        metode_login: impl Into<String>,
    ) -> Result<String, KernelError> {
        let now = Utc::now().timestamp();
        let claims = TokenClaims {
            user_id: user_id.into(),
            role: role.into(),
            permissions: Vec::new(),
            wajib_ganti_password: false,
            wajib_setup_mfa: false,
            sid: None,
            metode_login: Some(metode_login.into()),
            name: None,
            email: None,
            org: None,
            kab: None,
            imp: None,
            iss: self.issuer.clone(),
            aud: vec![DEFAULT_MFA_AUDIENCE.into()],
            exp: now + DEFAULT_MFA_CHALLENGE_TTL_SECS,
            iat: Some(now),
            jti: None,
        };
        self.sign(&claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jwt_enforces_hs256_issuer_audience_and_rejects_mfa_token_as_access() {
        let api_mgr = JwtManager::new("test-secret-key-32-bytes-minimum!!");
        let mfa_mgr = JwtManager::new("test-secret-key-32-bytes-minimum!!")
            .with_audience(DEFAULT_MFA_AUDIENCE);

        let tok = api_mgr
            .issue_access_token("u-1", "ADMIN_SISTEM", vec!["audit.lihat".into()], Some("s-1".into()))
            .unwrap();
        let claims = api_mgr.verify(&tok).unwrap();
        assert_eq!(claims.user_id, "u-1");
        assert_eq!(claims.sid.as_deref(), Some("s-1"));

        // MFA challenge token MUST be rejected by API verifier.
        let mfa_tok = mfa_mgr
            .issue_access_token("u-1", "ADMIN_SISTEM", vec![], None)
            .unwrap();
        assert!(api_mgr.verify(&mfa_tok).is_err());

        // A mobile token is refused by the web API and the other way round.
        let mobile = JwtManager::new("test-secret-key-32-bytes-minimum!!").with_audience(MOBILE_API_AUDIENCE);
        let mobile_tok = mobile.sign_access(&claims).unwrap();
        assert!(mobile.verify(&mobile_tok).is_ok() && mobile.verify(&tok).is_err());
        assert!(api_mgr.verify(&mobile_tok).is_err());

        assert_eq!(api_mgr.refresh_successor("a"), api_mgr.refresh_successor("a"));
        assert_ne!(api_mgr.refresh_successor("a"), api_mgr.refresh_successor("b"));

        // Wrong secret MUST fail.
        let other = JwtManager::new("different-secret-key-32-bytes!!!");
        assert!(other.verify(&tok).is_err());
        assert_ne!(other.refresh_successor("a"), api_mgr.refresh_successor("a"));
    }
}

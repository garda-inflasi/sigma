//! Google OIDC + PKCE (S256) adapter with strict `SecretString` redaction.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kernel::{KernelError, SecretString};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

pub const GOOGLE_AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const GOOGLE_USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
pub const GOOGLE_JWKS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";

#[derive(Clone)]
pub struct SsoConfig {
    pub enabled: bool,
    pub client_id: String,
    pub client_secret: SecretString,
    pub redirect_uri: String,
    pub authorize_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: String,
    pub jwks_endpoint: String,
    pub hosted_domain: Option<String>,
}

impl std::fmt::Debug for SsoConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SsoConfig")
            .field("enabled", &self.enabled)
            .field("client_id", &self.client_id)
            .field("client_secret", &"[REDACTED]")
            .field("redirect_uri", &self.redirect_uri)
            .finish()
    }
}

impl SsoConfig {
    pub fn from_env() -> Self {
        let client_id = std::env::var("GOOGLE_CLIENT_ID")
            .or_else(|_| std::env::var("SSO_GOOGLE_CLIENT_ID"))
            .unwrap_or_default();
        let client_secret = std::env::var("GOOGLE_CLIENT_SECRET")
            .or_else(|_| std::env::var("SSO_GOOGLE_CLIENT_SECRET"))
            .unwrap_or_default();
        let redirect_uri = std::env::var("GOOGLE_REDIRECT_URI")
            .or_else(|_| std::env::var("SSO_GOOGLE_REDIRECT_URI"))
            .unwrap_or_else(|_| "http://localhost:3000/auth/sso/callback".into());
        let flag = std::env::var("SSO_GOOGLE_ENABLED")
            .map(|v| matches!(v.as_str(), "1" | "true" | "TRUE"))
            .unwrap_or(false);
        let enabled = flag && !client_id.is_empty() && !client_secret.is_empty();
        Self {
            enabled,
            client_id,
            client_secret: SecretString::new(client_secret),
            redirect_uri,
            authorize_endpoint: std::env::var("SSO_GOOGLE_AUTHORIZE_URL")
                .unwrap_or_else(|_| GOOGLE_AUTHORIZE_URL.into()),
            token_endpoint: std::env::var("SSO_GOOGLE_TOKEN_URL")
                .unwrap_or_else(|_| GOOGLE_TOKEN_URL.into()),
            userinfo_endpoint: std::env::var("SSO_GOOGLE_USERINFO_URL")
                .unwrap_or_else(|_| GOOGLE_USERINFO_URL.into()),
            jwks_endpoint: std::env::var("SSO_GOOGLE_JWKS_URL")
                .unwrap_or_else(|_| GOOGLE_JWKS_URL.into()),
            hosted_domain: std::env::var("SSO_GOOGLE_HOSTED_DOMAIN")
                .ok()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PkcePair {
    pub code_verifier: String,
    pub code_challenge: String,
    pub state: String,
    pub nonce: String,
}

fn random_url_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// Generate a CSPRNG PKCE S256 verifier/challenge, state, and nonce.
pub fn generate_pkce_pair() -> PkcePair {
    let code_verifier = random_url_token(32);
    let code_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(code_verifier.as_bytes()));
    let state = random_url_token(24);
    let nonce = random_url_token(24);
    PkcePair {
        code_verifier,
        code_challenge,
        state,
        nonce,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedGoogleUser {
    pub subject: String,
    pub email: String,
    pub email_verified: bool,
    pub name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct IdClaims {
    nonce: Option<String>,
    hd: Option<String>,
    sub: Option<String>,
    email: Option<String>,
    email_verified: bool,
    name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SsoOidcAdapter {
    cfg: SsoConfig,
    http: reqwest::Client,
}

impl SsoOidcAdapter {
    pub fn new(cfg: SsoConfig) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client");
        Self { cfg, http }
    }

    pub fn from_env() -> Self {
        Self::new(SsoConfig::from_env())
    }

    pub fn is_enabled(&self) -> bool {
        self.cfg.enabled
    }

    pub fn build_authorize_url(&self, pkce: &PkcePair) -> Result<String, KernelError> {
        if !self.cfg.enabled {
            return Err(KernelError::Conflict("SSO Google belum diaktifkan".into()));
        }
        let mut url = Url::parse(&self.cfg.authorize_endpoint)
            .map_err(|e| KernelError::Internal(format!("authorize URL tidak valid: {e}")))?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.cfg.client_id)
            .append_pair("redirect_uri", &self.cfg.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "openid email profile")
            .append_pair("state", &pkce.state)
            .append_pair("nonce", &pkce.nonce)
            .append_pair("code_challenge", &pkce.code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("prompt", "select_account");
        Ok(url.to_string())
    }

    /// Exchange authorization code + PKCE verifier, then fetch verified user identity.
    pub async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
        expected_nonce: &str,
    ) -> Result<VerifiedGoogleUser, KernelError> {
        if !self.cfg.enabled {
            return Err(KernelError::Conflict("SSO Google belum diaktifkan".into()));
        }
        #[derive(Deserialize)]
        struct TokenResp {
            access_token: String,
            id_token: Option<String>,
        }
        let resp = self
            .http
            .post(&self.cfg.token_endpoint)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("client_id", self.cfg.client_id.as_str()),
                ("client_secret", self.cfg.client_secret.expose()),
                ("redirect_uri", self.cfg.redirect_uri.as_str()),
                ("code_verifier", code_verifier),
            ])
            .send()
            .await
            .map_err(|e| KernelError::Internal(format!("gagal tukar kode SSO: {e}")))?;
        if !resp.status().is_success() {
            return Err(KernelError::Unauthorized("kode otorisasi SSO tidak valid".into()));
        }
        let tok: TokenResp = resp
            .json()
            .await
            .map_err(|e| KernelError::Internal(format!("respons token SSO tidak valid: {e}")))?;

        // Strictly require & verify `id_token` (RS256 JWKS signature, iss, aud, exp, nonce, hd).
        let id_tok = tok
            .id_token
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| KernelError::Unauthorized("ID token SSO tidak ditemukan".into()))?;
        self.verifikasi_id_token(id_tok, expected_nonce).await?;

        let uresp = self
            .http
            .get(&self.cfg.userinfo_endpoint)
            .bearer_auth(&tok.access_token)
            .send()
            .await
            .map_err(|e| KernelError::Internal(format!("gagal baca profil SSO: {e}")))?;
        if !uresp.status().is_success() {
            return Err(KernelError::Unauthorized("gagal verifikasi identitas SSO".into()));
        }
        #[derive(Deserialize)]
        struct UserInfo {
            sub: String,
            email: String,
            #[serde(default)]
            email_verified: bool,
            name: Option<String>,
        }
        let info: UserInfo = uresp
            .json()
            .await
            .map_err(|e| KernelError::Internal(format!("profil SSO tidak valid: {e}")))?;
        if !info.email_verified {
            return Err(KernelError::Unauthorized("email Google belum terverifikasi".into()));
        }
        Ok(VerifiedGoogleUser {
            subject: info.sub,
            email: info.email.to_ascii_lowercase(),
            email_verified: info.email_verified,
            name: info.name,
        })
    }

    /// Identity from an ID token that the Google sign-in of a mobile app obtained for this client id.
    pub async fn user_from_id_token(&self, id_token: &str, nonce: &str) -> Result<VerifiedGoogleUser, KernelError> {
        if !self.cfg.enabled {
            return Err(KernelError::Conflict("SSO Google belum diaktifkan".into()));
        }
        let claims = self.verifikasi_id_token(id_token, nonce).await?;
        let (Some(subject), Some(email)) = (claims.sub, claims.email) else {
            return Err(KernelError::Unauthorized("ID token SSO tidak memuat identitas".into()));
        };
        if !claims.email_verified {
            return Err(KernelError::Unauthorized("email Google belum terverifikasi".into()));
        }
        Ok(VerifiedGoogleUser {
            subject,
            email: email.to_ascii_lowercase(),
            email_verified: true,
            name: claims.name,
        })
    }

    /// Check signature, issuer, audience, expiry, nonce and hosted domain of a Google ID token.
    async fn verifikasi_id_token(&self, id_tok: &str, expected_nonce: &str) -> Result<IdClaims, KernelError> {
        let header = jsonwebtoken::decode_header(id_tok)
            .map_err(|_| KernelError::Unauthorized("header ID token SSO tidak valid".into()))?;
        if header.alg != jsonwebtoken::Algorithm::RS256 {
            return Err(KernelError::Unauthorized("algoritma ID token SSO tidak diizinkan".into()));
        }
        let kid = header
            .kid
            .as_deref()
            .ok_or_else(|| KernelError::Unauthorized("kid ID token SSO tidak ditemukan".into()))?;
        let jwks_resp = self
            .http
            .get(&self.cfg.jwks_endpoint)
            .send()
            .await
            .map_err(|_| KernelError::Internal("gagal mengambil JWKS SSO".into()))?;
        if !jwks_resp.status().is_success() {
            return Err(KernelError::Unauthorized("gagal memverifikasi JWKS SSO".into()));
        }
        let jwks: jsonwebtoken::jwk::JwkSet = jwks_resp
            .json()
            .await
            .map_err(|_| KernelError::Unauthorized("format JWKS SSO tidak valid".into()))?;
        let jwk = jwks
            .find(kid)
            .ok_or_else(|| KernelError::Unauthorized("kunci JWKS SSO tidak cocok".into()))?;
        let decoding_key = jsonwebtoken::DecodingKey::from_jwk(jwk)
            .map_err(|_| KernelError::Unauthorized("kunci JWKS SSO tidak dapat diparse".into()))?;

        let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::RS256);
        validation.set_audience(&[self.cfg.client_id.as_str()]);
        if self.cfg.authorize_endpoint == GOOGLE_AUTHORIZE_URL {
            validation.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);
        }
        validation.validate_exp = true;

        let verified = jsonwebtoken::decode::<IdClaims>(id_tok, &decoding_key, &validation)
            .map_err(|_| KernelError::Unauthorized("verifikasi tanda tangan/klaim ID token SSO gagal".into()))?;
        if verified.claims.nonce.as_deref() != Some(expected_nonce) {
            return Err(KernelError::Unauthorized("nonce ID token SSO tidak cocok atau hilang".into()));
        }
        if let Some(ref allowed_hd) = self.cfg.hosted_domain {
            let actual_hd = verified
                .claims
                .hd
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase());
            if actual_hd.as_deref() != Some(allowed_hd.as_str()) {
                return Err(KernelError::Forbidden("domain akun Google tidak diizinkan".into()));
            }
        }

        Ok(verified.claims)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_url_builder_and_debug_redaction() {
        let cfg = SsoConfig {
            enabled: true,
            client_id: "client-123".into(),
            client_secret: SecretString::new("super-secret-oidc-key"),
            redirect_uri: "http://localhost:3000/callback".into(),
            authorize_endpoint: GOOGLE_AUTHORIZE_URL.into(),
            token_endpoint: GOOGLE_TOKEN_URL.into(),
            userinfo_endpoint: GOOGLE_USERINFO_URL.into(),
            jwks_endpoint: GOOGLE_JWKS_URL.into(),
            hosted_domain: None,
        };
        assert!(!format!("{cfg:?}").contains("super-secret-oidc-key"));
        let pkce = generate_pkce_pair();
        assert_eq!(
            pkce.code_challenge,
            URL_SAFE_NO_PAD.encode(Sha256::digest(pkce.code_verifier.as_bytes()))
        );
        let adapter = SsoOidcAdapter::new(cfg);
        let url = adapter.build_authorize_url(&pkce).unwrap();
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains(&format!("state={}", pkce.state)));
    }
}

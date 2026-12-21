//! Outbound ports for identity bounded context (implemented in adapters).

use chrono::{DateTime, Utc};
use kernel::{KernelError, TokenClaims};
use uuid::Uuid;

use crate::domain::{LoginLockoutState, RefreshTokenRecord, SessionRecord, UserAccount};

pub trait AuthRepo: Send + Sync {
    fn find_user_by_email(&self, email: &str) -> Result<Option<UserAccount>, KernelError>;
    fn find_user_by_id(&self, id: Uuid) -> Result<Option<UserAccount>, KernelError>;
    fn get_lockout(&self, email: &str) -> Result<LoginLockoutState, KernelError>;
    fn save_lockout(&self, email: &str, state: &LoginLockoutState) -> Result<(), KernelError>;
}

pub trait SessionRepo: Send + Sync {
    fn create_session(&self, session: &SessionRecord) -> Result<(), KernelError>;
    fn list_active_sessions(&self, user_id: Uuid, now: DateTime<Utc>) -> Result<Vec<SessionRecord>, KernelError>;
    fn revoke_session(&self, user_id: Uuid, session_id: Uuid, now: DateTime<Utc>) -> Result<bool, KernelError>;
    fn revoke_all_sessions(&self, user_id: Uuid, except: Option<Uuid>, now: DateTime<Utc>) -> Result<u64, KernelError>;
    fn find_refresh_token(&self, token_hash: &str) -> Result<Option<RefreshTokenRecord>, KernelError>;
}

pub trait RevocationStore: Send + Sync {
    fn is_session_revoked(&self, session_id: &str) -> Result<bool, KernelError>;
    fn mark_session_revoked(&self, session_id: &str, ttl_secs: u64) -> Result<(), KernelError>;
}

pub trait PasswordHasher: Send + Sync {
    fn hash(&self, password: &str) -> Result<String, KernelError>;
    fn verify(&self, hash: &str, password: &str) -> bool;
    /// Constant-time dummy check used when email is not found.
    fn dummy_verify(&self, password: &str);
}

pub trait TokenIssuer: Send + Sync {
    fn sign_access(&self, claims: &TokenClaims) -> Result<String, KernelError>;
    fn verify_access(&self, token: &str) -> Result<TokenClaims, KernelError>;
    fn verify_mfa_challenge(&self, token: &str) -> Result<TokenClaims, KernelError>;
}

pub trait SecretCipher: Send + Sync {
    fn seal(&self, plaintext: &str) -> Result<String, KernelError>;
    fn open(&self, sealed: &str) -> Result<String, KernelError>;
}

pub trait TotpVerifier: Send + Sync {
    fn verify_code(&self, base32_secret: &str, code: &str, unix_secs: i64, last_step: Option<i64>) -> Result<i64, KernelError>;
}

pub trait EmailSender: Send + Sync {
    fn send_password_reset(&self, to: &str, token: &str) -> Result<(), KernelError>;
    fn send_invitation(&self, to: &str, token: &str) -> Result<(), KernelError>;
}

pub trait OidcClient: Send + Sync {
    fn is_enabled(&self) -> bool;
    fn authorize_url(&self, state: &str, code_challenge: &str) -> Result<String, KernelError>;
}

pub trait GeoIpLookup: Send + Sync {
    fn lookup_label(&self, ip: &str) -> Option<String>;
}

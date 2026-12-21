//! Active outbound ports for IAM (#01–#03, #19, #20) — zero speculative `*UseCase` traits.

use async_trait::async_trait;
use kernel::KernelError;
use serde_json::Value;
use uuid::Uuid;

#[async_trait]
pub trait AuthRepo: Send + Sync {
    async fn find_user_by_email(&self, email: &str) -> Result<Option<Value>, KernelError>;
    async fn check_lockout_secs(&self, email_hash: &str) -> Result<Option<u64>, KernelError>;
}

#[async_trait]
pub trait SessionRepo: Send + Sync {
    async fn create_session(&self, user_id: Uuid, token_hash: &str) -> Result<Uuid, KernelError>;
    async fn revoke_family(&self, family_id: Uuid) -> Result<(), KernelError>;
}

#[async_trait]
pub trait RevocationStore: Send + Sync {
    async fn is_revoked(&self, jti_or_sid: &str) -> Result<bool, KernelError>;
    async fn revoke(&self, jti_or_sid: &str, ttl_secs: u64) -> Result<(), KernelError>;
}

pub trait PasswordHasher: Send + Sync {
    fn verify(&self, password: &str, hash: &str) -> bool;
}

pub trait TokenIssuer: Send + Sync {
    fn issue_access(&self, claims: &Value) -> Result<String, KernelError>;
}

pub trait SecretCipher: Send + Sync {
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, KernelError>;
    fn decrypt(&self, ciphertext: &[u8]) -> Result<Vec<u8>, KernelError>;
}

pub trait TotpVerifier: Send + Sync {
    fn verify_code(&self, secret_b32: &str, code: &str) -> bool;
}

#[async_trait]
pub trait EmailSender: Send + Sync {
    async fn send_password_reset(
        &self,
        to_email: &str,
        nama: &str,
        raw_token: &str,
    ) -> Result<(), KernelError>;
}

#[async_trait]
pub trait OidcClient: Send + Sync {
    async fn exchange_code(&self, code: &str, code_verifier: &str) -> Result<Value, KernelError>;
}

pub trait GeoIpLookup: Send + Sync {
    fn lookup_country(&self, ip: &str) -> Option<String>;
}

#[async_trait]
pub trait AuditQueryRepo: Send + Sync {
    async fn verify_chain(&self) -> Result<Value, KernelError>;
}

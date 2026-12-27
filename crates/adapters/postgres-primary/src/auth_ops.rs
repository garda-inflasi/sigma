//! Sessions and impersonation of signed-in accounts. Signing in itself is in the `identity` context.

use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct PgAuthOps {
    pub(crate) pool: PgPool,
}

/// `kunci_login` key counting wrong MFA codes of an account, separate from the e-mail key of wrong passwords.
pub(crate) fn mfa_attempts_key(user_id: Uuid) -> String {
    security::sha256_hex(format!("mfa:{user_id}").as_bytes())
}

impl PgAuthOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

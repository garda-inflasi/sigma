//! bcrypt cost-12 password hashing matching Go `apps/api/pkg/crypto/crypto.go`.

use std::sync::LazyLock;

use kernel::KernelError;

pub const BCRYPT_COST: u32 = 12;
pub const MAX_PASSWORD_BYTES: usize = 72;

/// Precomputed bcrypt cost-12 hash used for constant-time dummy checks on unknown emails.
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    bcrypt::hash("garda-dummy-timing-shield-never-matches", BCRYPT_COST)
        .expect("static dummy bcrypt hash must succeed")
});

/// Hash a password with bcrypt cost 12 (rejects passwords exceeding bcrypt's 72-byte limit).
pub fn hash_password(password: &str) -> Result<String, KernelError> {
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(KernelError::Validation(format!(
            "kata sandi maksimal {MAX_PASSWORD_BYTES} byte"
        )));
    }
    bcrypt::hash(password, BCRYPT_COST)
        .map_err(|e| KernelError::Internal(format!("gagal hash kata sandi: {e}")))
}

/// Verify a password against an existing Go/Rust bcrypt hash.
pub fn verify_password(password: &str, hash: &str) -> bool {
    bcrypt::verify(password, hash).unwrap_or(false)
}

/// Run a bcrypt cost-12 verification against a dummy hash so unknown-email login attempts
/// match the timing profile of existing accounts (mitigates email enumeration).
pub fn dummy_verify(password: &str) {
    let _ = bcrypt::verify(password, &DUMMY_HASH);
}

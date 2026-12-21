//! Concrete `AuthService` enforcing normalized email & lockout check before login.

use std::sync::Arc;

use kernel::KernelError;

use super::super::domain::auth::normalize_email;
use super::super::ports::AuthRepo;

pub struct AuthService {
    repo: Arc<dyn AuthRepo>,
}

impl std::fmt::Debug for AuthService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthService").finish()
    }
}

impl AuthService {
    pub fn new(repo: Arc<dyn AuthRepo>) -> Self {
        Self { repo }
    }

    #[tracing::instrument(skip(self, raw_email, email_hash))]
    pub async fn ensure_not_locked(
        &self,
        raw_email: &str,
        email_hash: &str,
    ) -> Result<String, KernelError> {
        let email = normalize_email(raw_email)?;
        if let Some(wait_secs) = self.repo.check_lockout_secs(email_hash).await? {
            return Err(KernelError::Conflict(format!(
                "akun dikunci sementara selama {wait_secs} detik"
            )));
        }
        Ok(email)
    }
}

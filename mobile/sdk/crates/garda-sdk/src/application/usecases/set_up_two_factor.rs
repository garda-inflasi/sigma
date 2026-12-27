use std::sync::Arc;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::RahasiaMfaDto;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// What the authenticator app needs. Shown once and never stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoFactorSecret {
    /// Base32, to type by hand.
    pub secret: Secret,
    /// Content of the QR code; also opens an authenticator on this phone.
    pub otpauth_url: Secret,
}

#[derive(Debug)]
pub struct SetUpTwoFactor {
    pub sessions: Arc<SessionManager>,
}

impl SetUpTwoFactor {
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<TwoFactorSecret, SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/mfa/setup");
        let answer: RahasiaMfaDto = self
            .sessions
            .request(vault, account_id, request)
            .await?
            .decode()?;
        Ok(TwoFactorSecret {
            secret: Secret::new(answer.secret),
            otpauth_url: Secret::new(answer.otpauth_url),
        })
    }
}

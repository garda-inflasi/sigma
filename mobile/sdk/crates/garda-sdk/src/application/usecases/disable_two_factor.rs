use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::SandiReq;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Turns two-factor off. The backup codes are worthless afterwards.
#[derive(Debug)]
pub struct DisableTwoFactor {
    pub sessions: Arc<SessionManager>,
}

/// A request the server only accepts with the password.
pub(crate) fn confirmed_request(path: &str, password: &Secret) -> Result<ApiRequest, SdkError> {
    let mut body = SandiReq {
        password: password.expose().to_owned(),
    };
    let request = ApiRequest::new(HttpMethod::Post, path).with_json(&body);
    body.password.zeroize();
    request
}

impl DisableTwoFactor {
    pub async fn execute(&self, vault: &dyn TokenVault, password: &Secret) -> Result<(), SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = confirmed_request("/v1/auth/mfa/disable", password)?;
        self.sessions.request(vault, account_id, request).await?;
        Ok(())
    }
}

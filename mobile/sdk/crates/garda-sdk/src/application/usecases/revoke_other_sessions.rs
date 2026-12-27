use std::sync::Arc;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::DicabutDto;
use crate::domain::error::SdkError;

/// Signs out every device but this one.
#[derive(Debug)]
pub struct RevokeOtherSessions {
    pub sessions: Arc<SessionManager>,
}

impl RevokeOtherSessions {
    /// How many devices were signed out.
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<u64, SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = ApiRequest {
            is_repeatable: true,
            ..ApiRequest::new(HttpMethod::Post, "/v1/auth/sessions/revoke-others")
        };
        let answer: DicabutDto = self
            .sessions
            .request(vault, account_id, request)
            .await?
            .decode()?;
        Ok(answer.dicabut)
    }
}

use std::sync::Arc;

use uuid::Uuid;
use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, Preferences, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::{PerangkatPushDto, TokenPushReq};
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Id of the registration, which is not a secret. The token itself is never stored.
pub(crate) const PUSH_REGISTRATION: &str = "push.registration";

/// Tells the server where to send notifications for this account. Runs after signing in and when the token changes.
pub struct RegisterPushToken {
    pub sessions: Arc<SessionManager>,
    pub preferences: Arc<dyn Preferences>,
    pub device_id: Uuid,
    pub platform: &'static str,
}

impl std::fmt::Debug for RegisterPushToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RegisterPushToken")
    }
}

impl RegisterPushToken {
    pub async fn execute(&self, vault: &dyn TokenVault, token: &Secret) -> Result<(), SdkError> {
        let account_id = self.sessions.require_account()?;
        let mut body = TokenPushReq {
            device_id: self.device_id,
            platform: self.platform.to_owned(),
            token: token.expose().to_owned(),
            // Empty means every kind.
            topik: Vec::new(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/devices/push-token").with_json(&body);
        body.token.zeroize();
        let request = ApiRequest {
            is_repeatable: true,
            ..request?
        };
        let answer: PerangkatPushDto = self
            .sessions
            .request(vault, account_id, request)
            .await?
            .decode()?;
        self.preferences
            .write(PUSH_REGISTRATION, Some(&answer.id.to_string()))
    }
}

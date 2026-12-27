use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::api_client::ApiPayload;
use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::GantiSandiReq;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;
use crate::domain::session::Session;

/// This phone goes on with new tokens; every other device is signed out.
#[derive(Debug)]
pub struct ChangePassword {
    pub sessions: Arc<SessionManager>,
}

impl ChangePassword {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        current_password: &Secret,
        new_password: &Secret,
    ) -> Result<Session, SdkError> {
        let mut body = GantiSandiReq {
            password_baru: new_password.expose().to_owned(),
            password_lama: current_password.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/change-password").with_json(&body);
        body.password_baru.zeroize();
        body.password_lama.zeroize();
        let (_, session) = self
            .sessions
            .replace_tokens(vault, request?, ApiPayload::decode)
            .await?;
        Ok(session)
    }
}

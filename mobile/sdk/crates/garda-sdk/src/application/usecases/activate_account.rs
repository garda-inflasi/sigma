use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::AktivasiReq;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;
use crate::domain::session::SignInResult;

/// Turns an invitation into an account and signs in.
#[derive(Debug)]
pub struct ActivateAccount {
    pub sessions: Arc<SessionManager>,
    pub device_name: Option<String>,
}

impl ActivateAccount {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        invitation_token: &Secret,
        password: &Secret,
    ) -> Result<SignInResult, SdkError> {
        let mut body = AktivasiReq {
            device: self.device_name.clone(),
            kode_undangan: invitation_token.expose().to_owned(),
            password: password.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/aktivasi").with_json(&body);
        body.kode_undangan.zeroize();
        body.password.zeroize();
        let answer = self.sessions.client().request(&request?).await?.decode()?;
        self.sessions.open(vault, answer, None).await
    }
}

use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::MasukReq;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;
use crate::domain::session::SignInResult;

#[derive(Debug)]
pub struct SignIn {
    pub sessions: Arc<SessionManager>,
    /// Name of this phone in the list of devices.
    pub device_name: Option<String>,
}

impl SignIn {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        email: &str,
        password: &Secret,
    ) -> Result<SignInResult, SdkError> {
        self.sessions.drop_pending_two_factor();
        let email = email.trim();
        let mut body = MasukReq {
            device: self.device_name.clone(),
            email: email.to_owned(),
            password: password.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/login").with_json(&body);
        body.password.zeroize();
        let answer = self.sessions.client().request(&request?).await?.decode()?;
        self.sessions.open(vault, answer, Some(email)).await
    }
}

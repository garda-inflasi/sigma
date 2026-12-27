use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::AppScreen;
use crate::contract::types::MfaReq;
use crate::domain::error::{RecoveryAction, SdkError};
use crate::domain::secret::Secret;
use crate::domain::session::SignInResult;

/// Second step of signing in.
#[derive(Debug)]
pub struct VerifyTwoFactor {
    pub sessions: Arc<SessionManager>,
    pub device_name: Option<String>,
}

impl VerifyTwoFactor {
    /// `is_backup_code`: one of the codes for when the authenticator is lost.
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        code: &Secret,
        is_backup_code: bool,
    ) -> Result<SignInResult, SdkError> {
        let (token, email) = self.sessions.pending_two_factor()?;
        let code = Some(code.expose().trim().to_owned());
        let (backup_code, code) = if is_backup_code {
            (code, None)
        } else {
            (None, code)
        };
        let mut body = MfaReq {
            backup_code,
            code,
            device: self.device_name.clone(),
            mfa_token: token.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/mfa/validate").with_json(&body);
        body.backup_code.zeroize();
        body.code.zeroize();
        body.mfa_token.zeroize();
        let answer = self.sessions.client().request(&request?).await;
        if let Err(error) = &answer
            && error.action == RecoveryAction::OpenScreen(AppScreen::SignIn)
        {
            self.sessions.drop_pending_two_factor();
        }
        self.sessions.open(vault, answer?.decode()?, Some(&email)).await
    }

    /// Back to the sign-in form.
    pub fn cancel(&self) {
        self.sessions.drop_pending_two_factor();
    }
}

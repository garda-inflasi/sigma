use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::{KodeMfaReq, MfaAktifDto};
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;
use crate::domain::session::Session;

/// Turns two-factor on with the first code of the authenticator.
#[derive(Debug)]
pub struct ConfirmTwoFactor {
    pub sessions: Arc<SessionManager>,
}

impl ConfirmTwoFactor {
    /// The backup codes are shown this one time only.
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        code: &Secret,
    ) -> Result<(Session, Vec<Secret>), SdkError> {
        let mut body = KodeMfaReq {
            code: code.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/mfa/verify").with_json(&body);
        body.code.zeroize();
        let (payload, session) = self
            .sessions
            .replace_tokens(vault, request?, |payload| {
                Ok(payload.decode::<MfaAktifDto>()?.sesi)
            })
            .await?;
        let codes = payload.decode::<MfaAktifDto>()?.backup_codes;
        Ok((session, codes.into_iter().map(Secret::new).collect()))
    }
}

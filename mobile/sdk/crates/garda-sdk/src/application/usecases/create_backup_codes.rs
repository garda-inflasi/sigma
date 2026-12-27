use std::sync::Arc;

use crate::application::ports::TokenVault;
use crate::application::session_manager::SessionManager;
use crate::application::usecases::disable_two_factor::confirmed_request;
use crate::contract::types::KodeCadanganDto;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Ten new codes; the old ones are worthless afterwards.
#[derive(Debug)]
pub struct CreateBackupCodes {
    pub sessions: Arc<SessionManager>,
}

impl CreateBackupCodes {
    /// The codes are shown this one time only.
    pub async fn execute(&self, vault: &dyn TokenVault, password: &Secret) -> Result<Vec<Secret>, SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = confirmed_request("/v1/auth/mfa/backup-codes", password)?;
        let answer: KodeCadanganDto = self
            .sessions
            .request(vault, account_id, request)
            .await?
            .decode()?;
        Ok(answer.backup_codes.into_iter().map(Secret::new).collect())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{SignedIn, error, response};
    use crate::application::usecases::disable_two_factor::DisableTwoFactor;
    use crate::domain::error::RecoveryAction;

    #[tokio::test]
    async fn a_wrong_password_does_not_end_the_session() {
        let env = SignedIn::replying([
            Ok(error(422, "PASSWORD_SALAH")),
            Ok(error(422, "PASSWORD_SALAH")),
            Ok(response(200, &json!({"data": {"backup_codes": ["7K2M-9QXT"]}}))),
            Ok(response(204, &json!(null))),
        ]);
        let sessions = env.sessions.clone();
        let (create, disable) = (
            CreateBackupCodes {
                sessions: sessions.clone(),
            },
            DisableTwoFactor { sessions },
        );
        let password = Secret::new("Rahasia-9");
        let refused = create.execute(&env.vault, &password).await.unwrap_err();
        assert_eq!(
            (refused.action, refused.message.as_str()),
            (RecoveryAction::ShowMessage, "Kata sandi salah.")
        );
        assert!(disable.execute(&env.vault, &password).await.is_err());
        assert!(env.sessions.active_account().is_some());
        let codes = create.execute(&env.vault, &password).await.unwrap();
        assert_eq!(codes[0].expose(), "7K2M-9QXT");
        disable.execute(&env.vault, &password).await.unwrap();
    }
}

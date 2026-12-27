use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{ApiRequest, HttpMethod, Preferences, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::usecases::register_push_token::PUSH_REGISTRATION;
use crate::domain::error::{RecoveryAction, SdkError};

/// Stops notifications to this phone, before signing out. When there is no time for it, signing out stops them too.
pub struct RemovePushToken {
    pub sessions: Arc<SessionManager>,
    pub preferences: Arc<dyn Preferences>,
}

impl std::fmt::Debug for RemovePushToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RemovePushToken")
    }
}

impl RemovePushToken {
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<(), SdkError> {
        let known = self.preferences.read(PUSH_REGISTRATION);
        let Some(id) = known.and_then(|id| id.parse::<Uuid>().ok()) else {
            return Ok(());
        };
        let account_id = self.sessions.require_account()?;
        let request = ApiRequest::new(HttpMethod::Delete, format!("/v1/devices/push-token/{id}"));
        match self.sessions.request(vault, account_id, request).await {
            Err(error) if error.action == RecoveryAction::Retry => Err(error),
            // Deleted now, or gone already.
            _ => self.preferences.write(PUSH_REGISTRATION, None),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::testing::{FakePreferences, SignedIn, error, response};
    use crate::application::usecases::register_push_token::RegisterPushToken;
    use crate::domain::error::ErrorKind;
    use crate::domain::secret::Secret;

    #[tokio::test]
    async fn a_registration_is_replaced_and_removed_once() {
        let env = SignedIn::replying([
            Ok(response(201, &json!({"data": {"id": Uuid::from_u128(5)}}))),
            Ok(response(200, &json!({"data": {"id": Uuid::from_u128(5)}}))),
            Err(ErrorKind::Network),
            Ok(error(404, "TIDAK_DITEMUKAN")),
        ]);
        let preferences = Arc::new(FakePreferences::default());
        let register = RegisterPushToken {
            sessions: env.sessions.clone(),
            preferences: preferences.clone(),
            device_id: Uuid::from_u128(1),
            platform: "android",
        };
        let remove = RemovePushToken {
            sessions: env.sessions.clone(),
            preferences: preferences.clone(),
        };
        remove.execute(&env.vault).await.unwrap();
        for token in ["first", "second"] {
            register.execute(&env.vault, &Secret::new(token)).await.unwrap();
        }
        let sent: Value = serde_json::from_slice(&env.transport.last_request().json.unwrap()).unwrap();
        assert_eq!(
            sent,
            json!({"token": "second", "platform": "android", "device_id": Uuid::from_u128(1)})
        );
        assert!(!preferences.read(PUSH_REGISTRATION).unwrap().contains("second"));
        assert!(remove.execute(&env.vault).await.is_err());
        for _ in 0..2 {
            remove.execute(&env.vault).await.unwrap();
        }
        let path = format!("/v1/devices/push-token/{}", Uuid::from_u128(5));
        assert_eq!(env.transport.count_of(&path), 2);
    }
}

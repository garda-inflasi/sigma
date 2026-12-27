use std::sync::Arc;

use crate::application::ports::TokenVault;
use crate::application::session_manager::SessionManager;
use crate::domain::error::SdkError;

/// Signs out and leaves nothing of this account on the phone: no database, photos, keys or tokens. What was not sent is
/// lost, so the officer is warned first.
#[derive(Debug)]
pub struct EraseLocalData {
    pub sessions: Arc<SessionManager>,
}

impl EraseLocalData {
    /// Works offline. The session is ended on the server when there is a signal; otherwise it expires there, because
    /// keeping its token for later would leave something behind.
    pub async fn execute(&self, vault: &dyn TokenVault) -> Result<(), SdkError> {
        self.sessions.erase(vault).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::ports::LocalStorage;
    use crate::application::testing::{ACCOUNT, SignedIn, response};
    use crate::application::usecases::load_history::tests::{local, put};
    use crate::domain::error::ErrorKind;

    /// K4
    #[tokio::test]
    async fn nothing_of_the_account_stays_on_the_phone() {
        for is_online in [true, false] {
            let env = SignedIn::with_server(move |request| {
                assert_eq!(request.path, "/v1/auth/logout");
                if is_online {
                    Ok(response(204, &json!(null)))
                } else {
                    Err(ErrorKind::Network)
                }
            });
            put(&env, local(1, None));
            env.vault
                .write("last_email", &crate::domain::secret::Secret::new("a@b.id"))
                .await
                .unwrap();
            // Another account on the same phone.
            env.vault
                .write("database_key.other", &crate::domain::secret::Secret::new("x"))
                .await
                .unwrap();
            let use_case = EraseLocalData {
                sessions: env.sessions.clone(),
            };
            use_case.execute(&env.vault).await.unwrap();
            assert!(!env.has_files(ACCOUNT));
            assert_eq!(env.vault.keys(), ["database_key.other"]);
            assert!(env.sessions.active_account().is_none());
            assert!(env.sessions.storage(&env.vault).await.is_err());
            assert_eq!(
                env.storage.entries().unwrap().len(),
                1,
                "the old handle is separate"
            );
            // Signed out already: nothing more to do.
            use_case.execute(&env.vault).await.unwrap();
        }
    }
}

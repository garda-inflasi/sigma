use std::sync::Arc;

use crate::application::ports::TokenVault;
use crate::application::session_manager::SessionManager;
use crate::domain::session::Session;

/// Session on this phone. Works offline: the server is asked only by the first request that needs a token.
#[derive(Debug)]
pub struct RestoreSession {
    pub sessions: Arc<SessionManager>,
}

impl RestoreSession {
    /// `None` means sign in.
    pub async fn execute(&self, vault: &dyn TokenVault) -> Option<Session> {
        self.sessions.restore(vault).await
    }

    /// Fills in the sign-in form.
    pub async fn last_email(&self, vault: &dyn TokenVault) -> Option<String> {
        self.sessions.last_email(vault).await
    }
}

use std::sync::Arc;

use crate::application::ports::TokenVault;
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::SyncQueue;
use crate::domain::error::SdkError;

/// Signs out this phone, also without a signal.
#[derive(Debug)]
pub struct SignOut {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
}

impl SignOut {
    /// The queue stays for the next sign-in, unless the officer chose to give it up. Only this account is touched.
    pub async fn execute(&self, vault: &dyn TokenVault, discard_queue: bool) -> Result<(), SdkError> {
        if discard_queue {
            let (_, storage) = self.sessions.storage(vault).await?;
            self.queue.discard(&*storage)?;
        }
        self.sessions.sign_out(vault).await
    }

    /// Tells the server about it. Runs after signing out and at every start.
    pub async fn revoke_pending(&self, vault: &dyn TokenVault) {
        self.sessions.revoke_pending(vault).await;
    }
}

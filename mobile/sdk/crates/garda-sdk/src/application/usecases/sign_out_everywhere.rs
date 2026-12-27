use std::sync::Arc;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::application::sync_queue::SyncQueue;
use crate::domain::error::SdkError;

/// Ends every session of the account, on the web too. Needs a signal; without it nothing changes.
#[derive(Debug)]
pub struct SignOutEverywhere {
    pub sessions: Arc<SessionManager>,
    pub queue: Arc<SyncQueue>,
}

impl SignOutEverywhere {
    /// `discard_queue` deletes what was not sent, but only once the server has agreed.
    pub async fn execute(&self, vault: &dyn TokenVault, discard_queue: bool) -> Result<(), SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/logout-all");
        self.sessions.request(vault, account_id, request).await?;
        if discard_queue {
            let (_, storage) = self.sessions.storage(vault).await?;
            self.queue.discard(&*storage)?;
        }
        self.sessions.forget_session(vault, account_id).await;
        Ok(())
    }
}

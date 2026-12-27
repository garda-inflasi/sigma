use std::sync::Arc;

use crate::application::ports::TokenVault;
use crate::application::session_manager::SessionManager;
use crate::application::usecases::load_sign_in_history::load_page;
use crate::contract::types::AktivitasDto;
use crate::domain::account_activity::{Activity, Page};
use crate::domain::error::SdkError;

#[derive(Debug)]
pub struct LoadActivity {
    pub sessions: Arc<SessionManager>,
}

impl LoadActivity {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        cursor: Option<String>,
    ) -> Result<Page<Activity>, SdkError> {
        let page: Page<AktivitasDto> =
            load_page(&self.sessions, vault, "/v1/auth/me/aktivitas", cursor).await?;
        let items = page.items.into_iter().map(|activity| Activity {
            summary: activity.ringkasan,
            happened_at: activity.waktu,
        });
        Ok(Page {
            items: items.collect(),
            next_cursor: page.next_cursor,
        })
    }
}

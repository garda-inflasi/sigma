use std::sync::Arc;

use crate::application::ports::{ApiRequest, CacheEntry, Clock, HttpMethod, TokenVault};
use crate::application::session_manager::{PROFILE, SessionManager};
use crate::application::usecases::load_profile::from_contract;
use crate::contract::types::{ProfilDto, UbahProfilReq};
use crate::domain::error::SdkError;
use crate::domain::profile::{Profile, checked_name, checked_phone};

/// Changes what officers may change themselves. Needs a signal.
#[derive(Debug)]
pub struct UpdateProfile {
    pub sessions: Arc<SessionManager>,
    pub clock: Arc<dyn Clock>,
}

impl UpdateProfile {
    /// `phone` are the digits after `+62`; empty removes the number.
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        name: &str,
        phone: &str,
    ) -> Result<Profile, SdkError> {
        let body = UbahProfilReq {
            nama: Some(checked_name(name)?),
            telepon: Some(checked_phone(phone)?),
        };
        let (account_id, storage) = self.sessions.storage(vault).await?;
        let request = ApiRequest {
            is_repeatable: true,
            ..ApiRequest::new(HttpMethod::Patch, "/v1/auth/me").with_json(&body)?
        };
        let payload = self.sessions.request(vault, account_id, request).await?;
        let profile: ProfilDto = payload.decode()?;
        let entry = CacheEntry {
            body: payload.data.to_string().into_bytes(),
            // The answer of another request, so it says nothing about the next `GET`.
            etag: None,
            server_time: payload.server_time.unwrap_or_else(|| self.clock.now()),
        };
        storage.write_cache(PROFILE, &entry)?;
        Ok(from_contract(profile))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::testing::{SignedIn, response};
    use crate::application::usecases::load_profile::{LoadProfile, tests::profile};

    #[tokio::test]
    async fn the_new_profile_is_also_there_without_a_signal() {
        let mut changed = profile();
        changed["nama"] = json!("Aulia R");
        let env = SignedIn::replying([Ok(response(200, &json!({ "data": changed })))]);
        let update = UpdateProfile {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        for (name, phone) in [("Au", ""), ("Aulia", "0812"), ("Aulia", "08126677441")] {
            assert!(update.execute(&env.vault, name, phone).await.is_err());
        }
        let updated = update
            .execute(&env.vault, " Aulia R ", "812 6677-4410")
            .await
            .unwrap();
        let sent: Value = serde_json::from_slice(&env.transport.last_request().json.unwrap()).unwrap();
        assert_eq!(sent, json!({"nama": "Aulia R", "telepon": "+6281266774410"}));
        let load = LoadProfile {
            sessions: env.sessions.clone(),
            clock: env.clock.clone(),
        };
        assert_eq!(load.cached(&env.vault).await.unwrap().unwrap().value, updated);
    }
}

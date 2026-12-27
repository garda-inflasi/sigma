use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::domain::error::{ErrorKind, SdkError};

/// Signs out one other device.
#[derive(Debug)]
pub struct RevokeSession {
    pub sessions: Arc<SessionManager>,
}

impl RevokeSession {
    /// Succeeds when it was already gone.
    pub async fn execute(&self, vault: &dyn TokenVault, session_id: Uuid) -> Result<(), SdkError> {
        let account_id = self.sessions.require_account()?;
        let request = ApiRequest {
            is_repeatable: true,
            ..ApiRequest::new(HttpMethod::Delete, format!("/v1/auth/sessions/{session_id}"))
        };
        match self.sessions.request(vault, account_id, request).await {
            Err(error) if matches!(error.kind, ErrorKind::Server { status: 404, .. }) => Ok(()),
            result => result.map(|_| ()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{SignedIn, error, response, time};
    use crate::application::usecases::load_sessions::LoadSessions;
    use crate::application::usecases::revoke_other_sessions::RevokeOtherSessions;

    #[tokio::test]
    async fn other_devices_are_signed_out_but_never_this_one() {
        let device = |number: u128, is_this: bool| {
            json!({"id": Uuid::from_u128(number), "perangkat": "Redmi", "klien": "MOBILE", "lokasi_baru": !is_this,
                   "saat_ini": is_this, "terakhir_aktif": time(3)})
        };
        let env = SignedIn::replying([
            Ok(response(
                200,
                &json!({"data": [device(1, false), device(2, true)]}),
            )),
            Ok(response(204, &json!(null))),
            Ok(error(404, "TIDAK_DITEMUKAN")),
            Ok(error(409, "SESI_SEDANG_DIPAKAI")),
            Ok(response(200, &json!({"data": {"dicabut": 2}}))),
        ]);
        let load = LoadSessions {
            sessions: env.sessions.clone(),
        };
        let devices = load.execute(&env.vault).await.unwrap();
        assert!(devices[0].is_this_device && devices[1].is_new_location);
        let revoke = RevokeSession {
            sessions: env.sessions.clone(),
        };
        for _ in 0..2 {
            revoke.execute(&env.vault, Uuid::from_u128(1)).await.unwrap();
        }
        let refused = revoke.execute(&env.vault, Uuid::from_u128(2)).await.unwrap_err();
        assert_eq!(
            refused.message,
            "Ini HP yang sedang dipakai. Gunakan tombol Keluar."
        );
        let others = RevokeOtherSessions {
            sessions: env.sessions.clone(),
        };
        assert_eq!(others.execute(&env.vault).await.unwrap(), 2);
        assert!(env.sessions.active_account().is_some());
    }
}

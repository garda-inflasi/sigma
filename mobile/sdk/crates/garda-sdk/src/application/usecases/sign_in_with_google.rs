use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::ports::{ApiRequest, HttpMethod, TokenVault};
use crate::application::session_manager::SessionManager;
use crate::contract::types::GoogleReq;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;
use crate::domain::session::SignInResult;

/// Only for accounts that exist already. Two-factor still applies.
#[derive(Debug)]
pub struct SignInWithGoogle {
    pub sessions: Arc<SessionManager>,
    /// Name of this phone in the list of devices.
    pub device_name: Option<String>,
}

impl SignInWithGoogle {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        id_token: &Secret,
        state: &Secret,
    ) -> Result<SignInResult, SdkError> {
        self.sessions.drop_pending_two_factor();
        let mut body = GoogleReq {
            device: self.device_name.clone(),
            id_token: id_token.expose().to_owned(),
            state: state.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/sso/google/mobile").with_json(&body);
        body.id_token.zeroize();
        body.state.zeroize();
        let answer = self.sessions.client().request(&request?).await?.decode()?;
        self.sessions.open(vault, answer, None).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::testing::{SignedIn, TestEnvironment, error, response};
    use crate::application::usecases::load_profile::tests::profile;
    use crate::application::usecases::start_google_sign_in::StartGoogleSignIn;

    #[tokio::test]
    async fn the_state_of_the_start_returns_with_the_token() {
        let env = TestEnvironment::new([
            Ok(response(200, &json!({"data": {"google": true}}))),
            Ok(response(200, &json!({"data": {"nonce": "n", "state": "s"}}))),
        ]);
        let start = StartGoogleSignIn {
            client: env.client.clone(),
        };
        assert!(start.is_available().await.unwrap());
        let challenge = start.execute().await.unwrap();
        assert_eq!((challenge.nonce.expose(), challenge.state.expose()), ("n", "s"));

        let session = json!({"access_token": "a", "refresh_token": "r", "expires_in": 900, "mfa_required": false,
                             "wajib_ganti_password": false, "wajib_setup_mfa": false});
        let two_factor = json!({"expires_in": 300, "mfa_required": true, "mfa_token": "m",
                                "wajib_ganti_password": false, "wajib_setup_mfa": false});
        let env = SignedIn::replying([
            Ok(error(403, "AKUN_TIDAK_TERDAFTAR")),
            Ok(response(200, &json!({ "data": two_factor }))),
            Ok(response(200, &json!({ "data": session }))),
            Ok(response(200, &json!({"data": profile()}))),
        ]);
        let sign_in = SignInWithGoogle {
            sessions: env.sessions.clone(),
            device_name: None,
        };
        let token = Secret::new("id-token");
        let attempt = async || sign_in.execute(&env.vault, &token, &challenge.state).await;
        // N6
        assert_eq!(
            attempt().await.unwrap_err().message,
            "Akun Google ini belum terdaftar. Hubungi koordinator."
        );
        let sent: Value = serde_json::from_slice(&env.transport.last_request().json.unwrap()).unwrap();
        assert_eq!(sent, json!({"id_token": "id-token", "state": "s"}));
        assert_eq!(attempt().await.unwrap(), SignInResult::TwoFactorRequired);
        assert!(matches!(attempt().await.unwrap(), SignInResult::SignedIn(_)));
    }
}

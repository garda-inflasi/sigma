use std::sync::Arc;

use crate::application::api_client::ApiClient;
use crate::application::ports::{ApiRequest, HttpMethod};
use crate::contract::types::{AwalGoogleDto, SsoDto};
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Ties the answer of Google to this one attempt. Works once, for ten minutes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleSignInChallenge {
    /// For Google.
    pub nonce: Secret,
    /// For `SignInWithGoogle`.
    pub state: Secret,
}

#[derive(Debug)]
pub struct StartGoogleSignIn {
    pub client: Arc<ApiClient>,
}

impl StartGoogleSignIn {
    /// Whether the button may be shown at all.
    pub async fn is_available(&self) -> Result<bool, SdkError> {
        let request = ApiRequest::new(HttpMethod::Get, "/v1/auth/sso/status");
        Ok(self.client.request(&request).await?.decode::<SsoDto>()?.google)
    }

    pub async fn execute(&self) -> Result<GoogleSignInChallenge, SdkError> {
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/sso/google/mobile/mulai");
        let answer: AwalGoogleDto = self.client.request(&request).await?.decode()?;
        Ok(GoogleSignInChallenge {
            nonce: Secret::new(answer.nonce),
            state: Secret::new(answer.state),
        })
    }
}

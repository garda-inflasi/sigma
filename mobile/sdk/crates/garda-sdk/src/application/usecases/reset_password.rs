use std::sync::Arc;

use zeroize::Zeroize;

use crate::application::api_client::ApiClient;
use crate::application::ports::{ApiRequest, HttpMethod};
use crate::contract::types::ResetSandiReq;
use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Sets a new password with the link from the email. Every session of the account ends, so signing in comes next.
#[derive(Debug)]
pub struct ResetPassword {
    pub client: Arc<ApiClient>,
}

impl ResetPassword {
    pub async fn execute(&self, link_token: &Secret, password: &Secret) -> Result<(), SdkError> {
        let mut body = ResetSandiReq {
            password: password.expose().to_owned(),
            token: link_token.expose().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/reset-password").with_json(&body);
        body.password.zeroize();
        body.token.zeroize();
        self.client.request(&request?).await.map(|_| ())
    }
}

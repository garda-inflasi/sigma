use std::sync::Arc;

use crate::application::api_client::ApiClient;
use crate::application::ports::{ApiRequest, HttpMethod};
use crate::contract::types::LupaSandiReq;
use crate::domain::error::SdkError;

/// Asks for a reset link by email. The server answers the same for an unknown address.
#[derive(Debug)]
pub struct RequestPasswordReset {
    pub client: Arc<ApiClient>,
}

impl RequestPasswordReset {
    pub async fn execute(&self, email: &str) -> Result<(), SdkError> {
        let body = LupaSandiReq {
            email: email.trim().to_owned(),
        };
        let request = ApiRequest::new(HttpMethod::Post, "/v1/auth/forgot-password").with_json(&body)?;
        self.client.request(&request).await.map(|_| ())
    }
}

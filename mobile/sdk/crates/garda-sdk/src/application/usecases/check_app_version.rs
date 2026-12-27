use std::sync::Arc;

use crate::application::api_client::ApiClient;
use crate::application::ports::{ApiRequest, HttpMethod};
use crate::contract::types::DataVersiDto;
use crate::domain::error::SdkError;

/// Versions the server still supports. Needs no session.
#[derive(Debug, Clone)]
pub struct CheckAppVersion {
    pub client: Arc<ApiClient>,
    /// `android` or `ios`.
    pub platform: &'static str,
}

impl CheckAppVersion {
    pub async fn execute(&self) -> Result<DataVersiDto, SdkError> {
        let query = vec![("platform", self.platform.to_owned())];
        let request = ApiRequest {
            query,
            ..ApiRequest::new(HttpMethod::Get, "/v1/app/version")
        };
        self.client.request(&request).await?.decode()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::testing::{TestEnvironment, response};

    #[tokio::test]
    async fn a_missing_store_link_is_not_an_error() {
        let body = json!({"data": {"force_update": true, "min_version": "1.2.0", "store_url": null}});
        let env = TestEnvironment::new([Ok(response(200, &body))]);
        let version = CheckAppVersion {
            client: env.client.clone(),
            platform: "android",
        }
        .execute()
        .await
        .unwrap();
        assert!(version.force_update && version.store_url.is_none());
        assert_eq!(
            env.transport.last_request().query,
            [("platform", "android".to_owned())]
        );
    }
}

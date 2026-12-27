use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::application::api_client::ApiClient;
use crate::application::ports::{ApiRequest, HttpMethod, Preferences};
use crate::contract::types::DataVersiDto;
use crate::domain::app_version::{AppVersionStatus, is_newer};
use crate::domain::error::SdkError;

const LAST_CHECK: &str = "app_version.last_check";
const POSTPONED: &str = "app_version.postponed";

/// Versions the server still supports. Needs no session.
#[derive(Clone)]
pub struct CheckAppVersion {
    pub client: Arc<ApiClient>,
    pub preferences: Arc<dyn Preferences>,
    /// `android` or `ios`.
    pub platform: &'static str,
    pub app_version: String,
}

impl std::fmt::Debug for CheckAppVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CheckAppVersion({} {})", self.platform, self.app_version)
    }
}

#[derive(Serialize, Deserialize)]
struct LastCheck {
    checked_by: String,
    answer: DataVersiDto,
}

impl CheckAppVersion {
    /// Never fails: a failed check must not lock an officer out of prices that are on the phone. The last answer keeps
    /// counting while offline, so a blocked version stays blocked.
    pub async fn execute(&self) -> AppVersionStatus {
        let request = ApiRequest {
            query: vec![("platform", self.platform.to_owned())],
            ..ApiRequest::new(HttpMethod::Get, "/v1/app/version")
        };
        let answer = match self.client.request(&request).await {
            Ok(payload) => payload.decode::<DataVersiDto>().ok(),
            Err(_) => None,
        };
        let Some(answer) = answer else {
            return self.last_status();
        };
        let last_check = LastCheck {
            checked_by: self.app_version.clone(),
            answer,
        };
        if let Ok(json) = serde_json::to_string(&last_check) {
            // Without it only the offline answer is missing.
            let _ = self.preferences.write(LAST_CHECK, Some(&json));
        }
        self.status(last_check.answer)
    }

    /// The last answer, without asking the server.
    pub fn last_status(&self) -> AppVersionStatus {
        let last_check = self
            .preferences
            .read(LAST_CHECK)
            .and_then(|json| serde_json::from_str::<LastCheck>(&json).ok());
        match last_check {
            // An answer to an older version says nothing about this one.
            Some(last_check) if last_check.checked_by == self.app_version => self.status(last_check.answer),
            _ => AppVersionStatus::default(),
        }
    }

    /// Do not offer `version` again. A newer one is offered.
    pub fn postpone(&self, version: &str) -> Result<(), SdkError> {
        self.preferences.write(POSTPONED, Some(version))
    }

    fn status(&self, answer: DataVersiDto) -> AppVersionStatus {
        let postponed = self.preferences.read(POSTPONED);
        let offered_version = answer.latest_version.filter(|latest| {
            !answer.force_update
                && is_newer(latest, &self.app_version)
                && postponed
                    .as_deref()
                    .is_none_or(|postponed| is_newer(latest, postponed))
        });
        AppVersionStatus {
            is_update_required: answer.force_update,
            offered_version,
            // Opened outside the app, so only a web address is accepted.
            store_url: answer.store_url.filter(|url| url.starts_with("https://")),
            message: answer.pesan.filter(|text| !text.trim().is_empty()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::application::testing::{FakePreferences, TestEnvironment, response};
    use crate::domain::error::ErrorKind;

    fn use_case(
        env: &TestEnvironment,
        preferences: &Arc<FakePreferences>,
        app_version: &str,
    ) -> CheckAppVersion {
        CheckAppVersion {
            client: env.client.clone(),
            preferences: preferences.clone(),
            platform: "android",
            app_version: app_version.into(),
        }
    }

    fn answer(data: &Value) -> TestEnvironment {
        TestEnvironment::new([Ok(response(200, &json!({ "data": data })))])
    }

    fn offline() -> TestEnvironment {
        TestEnvironment::new([
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
            Err(ErrorKind::Network),
        ])
    }

    #[tokio::test]
    async fn a_blocked_version_stays_blocked_offline_until_the_app_is_updated() {
        let preferences = Arc::new(FakePreferences::default());
        let env = answer(&json!({"force_update": true, "store_url": null, "pesan": "Perbarui."}));
        let expected = AppVersionStatus {
            is_update_required: true,
            message: Some("Perbarui.".into()),
            ..Default::default()
        };
        assert_eq!(use_case(&env, &preferences, "1.0.0").execute().await, expected);
        assert_eq!(
            env.transport.last_request().query,
            [("platform", "android".to_owned())]
        );
        assert_eq!(
            use_case(&offline(), &preferences, "1.0.0").execute().await,
            expected
        );
        assert_eq!(
            use_case(&offline(), &preferences, "1.1.0").execute().await,
            AppVersionStatus::default()
        );
    }

    #[tokio::test]
    async fn a_newer_version_is_offered_once() {
        let preferences = Arc::new(FakePreferences::default());
        for (latest, current, expected) in [
            ("1.10.0", "1.9.0", Some("1.10.0")),
            ("1.10.0", "1.9.0", None),
            ("1.11.0", "1.9.0", Some("1.11.0")),
            ("1.9.0", "1.10.0", None),
        ] {
            let env = answer(&json!({"force_update": false, "latest_version": latest}));
            let use_case = use_case(&env, &preferences, current);
            let offered = use_case.execute().await.offered_version;
            assert_eq!(offered.as_deref(), expected, "{latest} for {current}");
            if let Some(version) = offered {
                use_case.postpone(&version).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn a_strange_answer_or_store_address_does_not_block_the_app() {
        let preferences = Arc::new(FakePreferences::default());
        let env = answer(&json!("login wifi"));
        assert_eq!(
            use_case(&env, &preferences, "1.0.0").execute().await,
            AppVersionStatus::default()
        );
        let env = answer(&json!({"force_update": true, "store_url": "intent://x"}));
        assert_eq!(
            use_case(&env, &preferences, "1.0.0").execute().await.store_url,
            None
        );
    }
}

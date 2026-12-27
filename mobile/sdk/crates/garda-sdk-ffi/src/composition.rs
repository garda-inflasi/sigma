use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use garda_sdk::application::api_client::ApiClient;
use garda_sdk::application::usecases::check_app_version::CheckAppVersion;
use garda_sdk::domain::error::SdkError;
use garda_sdk_adapters::storage::installation_id;
use garda_sdk_adapters::system::{SystemClock, SystemRandom};
use garda_sdk_adapters::transport::{HttpConfig, HttpTransport};

const PLATFORM: &str = if cfg!(target_os = "ios") { "ios" } else { "android" };

/// Use cases wired to their real adapters.
pub struct Composition {
    pub check_app_version: CheckAppVersion,
}

static SHARED: Mutex<Option<Arc<Composition>>> = Mutex::new(None);

impl Composition {
    pub fn shared(base_url: String, folder: String, app_version: String) -> Result<Arc<Self>, SdkError> {
        let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(composition) = &*shared {
            return Ok(composition.clone());
        }
        let device_id = installation_id(Path::new(&folder))?;
        let http = HttpTransport::new(&HttpConfig {
            base_url,
            app_version,
            platform: PLATFORM,
            device_id,
        })?;
        let client = Arc::new(ApiClient::new(
            Arc::new(http),
            Arc::new(SystemClock),
            Arc::new(SystemRandom),
        ));
        let composition = Arc::new(Self {
            check_app_version: CheckAppVersion {
                client,
                platform: PLATFORM,
            },
        });
        *shared = Some(composition.clone());
        Ok(composition)
    }
}

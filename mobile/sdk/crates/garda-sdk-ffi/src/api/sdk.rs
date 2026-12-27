use std::sync::Arc;

use flutter_rust_bridge::frb;

use super::error::SdkException;
use crate::composition::Composition;

/// Handle owned by one isolate. Its content is one per process, so screens and background tasks share the same SDK.
#[frb(opaque)]
pub struct Sdk {
    #[frb(ignore)]
    composition: Arc<Composition>,
}

impl std::fmt::Debug for Sdk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sdk")
    }
}

#[derive(Debug)]
pub struct AppVersionStatus {
    pub is_update_required: bool,
    /// `None` while the app is not in the store.
    pub store_url: Option<String>,
}

impl Sdk {
    /// `folder` is the app's private folder. Later calls in the same process keep the settings of the first one.
    #[frb(sync)]
    pub fn open(base_url: String, folder: String, app_version: String) -> Result<Sdk, SdkException> {
        Ok(Sdk {
            composition: Composition::shared(base_url, folder, app_version)?,
        })
    }

    pub async fn check_app_version(&self) -> Result<AppVersionStatus, SdkException> {
        let version = self.composition.check_app_version.execute().await?;
        Ok(AppVersionStatus {
            is_update_required: version.force_update,
            store_url: version.store_url,
        })
    }
}

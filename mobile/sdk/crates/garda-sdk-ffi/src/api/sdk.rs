use std::sync::Arc;

use flutter_rust_bridge::{DartFnFuture, frb};

use super::auth::RequiredAction;
use super::error::SdkException;
use crate::composition::{Composition, Install};
use crate::dart_token_vault::DartTokenVault;
pub use crate::dart_token_vault::VaultAnswer;
use crate::frb_generated::StreamSink;

/// Handle owned by one isolate. Its content is one per process, so screens and background tasks share the same SDK. Only
/// the vault is per isolate, because its callbacks die with the isolate.
#[frb(opaque)]
pub struct Sdk {
    #[frb(ignore)]
    pub(crate) composition: Arc<Composition>,
    #[frb(ignore)]
    pub(crate) vault: DartTokenVault,
}

impl std::fmt::Debug for Sdk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sdk")
    }
}

/// Something the whole app must react to, whichever request noticed it.
#[derive(Debug, Clone, Copy)]
pub enum AppEvent {
    UpdateRequired,
    /// Sign in again. The queue stays.
    SessionEnded,
    ActionRequired(RequiredAction),
    /// The old data on this phone could not be read any more, so a new store was made.
    LocalDataLost,
    /// Whether `api-mobile` answers.
    ConnectionChanged(bool),
}

#[derive(Debug)]
pub struct AppVersionStatus {
    pub is_update_required: bool,
    /// A newer version that was not postponed yet.
    pub offered_version: Option<String>,
    /// `None` while the app is not in the store.
    pub store_url: Option<String>,
    pub message: Option<String>,
}

impl From<garda_sdk::domain::app_version::AppVersionStatus> for AppVersionStatus {
    fn from(status: garda_sdk::domain::app_version::AppVersionStatus) -> Self {
        Self {
            is_update_required: status.is_update_required,
            offered_version: status.offered_version,
            store_url: status.store_url,
            message: status.message,
        }
    }
}

impl Sdk {
    /// `folder` is the app's private folder. Later calls in the same process keep the settings of the first one.
    #[frb(sync)]
    pub fn open(
        base_url: String,
        folder: String,
        app_version: String,
        device_name: Option<String>,
        read_vault: impl Fn(String) -> DartFnFuture<VaultAnswer> + Send + Sync + 'static,
        write_vault: impl Fn(String, Option<String>) -> DartFnFuture<VaultAnswer> + Send + Sync + 'static,
    ) -> Result<Sdk, SdkException> {
        Ok(Sdk {
            composition: Composition::shared(Install {
                base_url,
                folder,
                app_version,
                device_name,
            })?,
            vault: DartTokenVault {
                read: Arc::new(read_vault),
                write: Arc::new(write_vault),
            },
        })
    }

    pub fn watch_events(&self, sink: StreamSink<AppEvent>) {
        self.composition.events.subscribe(sink);
    }

    /// Uses the last answer while offline.
    pub async fn check_app_version(&self) -> AppVersionStatus {
        self.composition.check_app_version.execute().await.into()
    }

    #[frb(sync)]
    pub fn last_app_version_status(&self) -> AppVersionStatus {
        self.composition.check_app_version.last_status().into()
    }

    #[frb(sync)]
    pub fn postpone_update(&self, version: String) -> Result<(), SdkException> {
        Ok(self.composition.check_app_version.postpone(&version)?)
    }
}

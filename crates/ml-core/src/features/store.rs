//! Feature store port contract for persisting versioned feature panel metadata per `cycle_id`.

use crate::domain::features::FeaturePanelMetadata;
use crate::domain::model::MlCoreError;

pub trait FeatureStorePort: Send + Sync {
    fn save_metadata(&self, meta: &FeaturePanelMetadata) -> Result<(), MlCoreError>;
    fn load_metadata(&self, cycle_id: &str) -> Result<Option<FeaturePanelMetadata>, MlCoreError>;
}

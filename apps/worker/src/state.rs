//! Compile-time dependency-injection root for `apps/worker` (`WorkerRuntimeState`).

use std::sync::Arc;

use kernel::{CacheEpochPort, Clock, NoopCacheEpoch, SystemClock};

#[derive(Clone)]
pub struct WorkerRuntimeState {
    pub clock: Arc<dyn Clock>,
    pub cache_epoch: Arc<dyn CacheEpochPort>,
    pub owner_tag: &'static str,
}

impl std::fmt::Debug for WorkerRuntimeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerRuntimeState")
            .field("owner_tag", &self.owner_tag)
            .finish()
    }
}

impl WorkerRuntimeState {
    pub fn for_testing() -> Self {
        Self {
            clock: Arc::new(SystemClock),
            cache_epoch: Arc::new(NoopCacheEpoch),
            owner_tag: "rust",
        }
    }
}

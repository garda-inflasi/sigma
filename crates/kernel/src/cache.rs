//! Generic cache-epoch invalidation port (used by `harga`, `dashboard`, `spasial`, `worker`).

use async_trait::async_trait;

use crate::KernelError;

/// Canonical cache-epoch keys shared across `apiv2` and `worker`.
pub const DASHBOARD_EPOCH_KEY: &str = "apiv2:dash:epoch";
pub const SPASIAL_EPOCH_KEY: &str = "apiv2:spasial:epoch";

#[async_trait]
pub trait CacheEpochPort: Send + Sync {
    async fn current_epoch(&self, key: &str) -> Result<u64, KernelError>;
    async fn incr_epoch(&self, key: &str) -> Result<u64, KernelError>;
}

/// Safe no-op cache epoch implementation for pure unit tests and degraded startup.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoopCacheEpoch;

#[async_trait]
impl CacheEpochPort for NoopCacheEpoch {
    async fn current_epoch(&self, _key: &str) -> Result<u64, KernelError> {
        Ok(0)
    }

    async fn incr_epoch(&self, _key: &str) -> Result<u64, KernelError> {
        Ok(0)
    }
}

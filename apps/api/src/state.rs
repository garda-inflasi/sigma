//! Compile-time dependency-injection root (`AppState` with `axum::extract::FromRef`).
//!
//! Replaces `Extension<G1LiveDeps>` / `Extension<AdminLiveDeps>` slice-by-slice across Tasks 06-15.

use std::sync::Arc;

use axum::extract::FromRef;
use kernel::{CacheEpochPort, Clock, NoopCacheEpoch, SystemClock};
use redis_adapter::RedisAdapter;

#[derive(Clone)]
pub struct AppState {
    pub clock: Arc<dyn Clock>,
    pub cache_epoch: Arc<dyn CacheEpochPort>,
    pub redis: Option<Arc<RedisAdapter>>,
}

impl FromRef<AppState> for Arc<dyn Clock> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.clock)
    }
}

impl FromRef<AppState> for Arc<dyn CacheEpochPort> {
    fn from_ref(state: &AppState) -> Self {
        Arc::clone(&state.cache_epoch)
    }
}

impl FromRef<AppState> for Option<Arc<RedisAdapter>> {
    fn from_ref(state: &AppState) -> Self {
        state.redis.clone()
    }
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("redis_configured", &self.redis.is_some())
            .finish()
    }
}

impl AppState {
    pub fn for_testing() -> Self {
        Self {
            clock: Arc::new(SystemClock),
            cache_epoch: Arc::new(NoopCacheEpoch),
            redis: None,
        }
    }

    pub fn with_redis(mut self, redis: Arc<RedisAdapter>) -> Self {
        self.redis = Some(redis);
        self
    }
}

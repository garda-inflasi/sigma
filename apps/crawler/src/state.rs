//! Shared runtime state linking orchestrator, control server (`:8091`), and ops server (`:9094`).

use sqlx::PgPool;
use tokio_util::sync::CancellationToken;

use crate::config::CrawlerConfig;
use crate::control::CrawlerControlState;
use crate::ops::ReadinessState;
use crate::orchestrator::CrawlOrchestrator;
use crate::storage::Zone1ParquetWriter;

#[derive(Clone)]
pub struct CrawlerState {
    pub config: CrawlerConfig,
    pub pool: Option<PgPool>,
    pub writer: Zone1ParquetWriter,
    /// Shared by scheduled and manual runs, so together they stay within the worker limit.
    pub orchestrator: CrawlOrchestrator,
    pub control: CrawlerControlState,
    pub readiness: ReadinessState,
    pub cancel: CancellationToken,
}

impl std::fmt::Debug for CrawlerState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrawlerState")
            .field("has_pool", &self.pool.is_some())
            .field("writer", &self.writer)
            .field("config", &self.config)
            .finish()
    }
}

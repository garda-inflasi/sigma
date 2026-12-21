//! Ingestion periodic scheduler job wrapper delegating to `worker::execute_job_once("ingestion")`,
//! plus helper constructor for the feature-gated `HttpIngestionConnector`.

use infra_clients::ingestion_connectors::{ConnectorKind, HttpIngestionConnector};
use postgres_primary::PgWorkerOps;
use redis_adapter::RedisAdapter;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

pub fn build_connector(kind: ConnectorKind, cancel: CancellationToken) -> HttpIngestionConnector {
    HttpIngestionConnector::from_env(kind, cancel)
}

pub async fn run_once(
    ops: &PgWorkerOps,
    redis: Option<&RedisAdapter>,
    manual: bool,
) -> Result<Value, String> {
    crate::execute_job_once(ops, redis, "ingestion", manual).await
}

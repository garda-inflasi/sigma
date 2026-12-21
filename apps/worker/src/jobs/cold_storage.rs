//! Cold storage archival job wrapper delegating to `worker::execute_job_once("audit_partisi")`
//! until dedicated `cold_storage` archival cron is promoted in Task 16.

use postgres_primary::PgWorkerOps;
use redis_adapter::RedisAdapter;
use serde_json::Value;

pub async fn run_once(
    ops: &PgWorkerOps,
    redis: Option<&RedisAdapter>,
    manual: bool,
) -> Result<Value, String> {
    crate::execute_job_once(ops, redis, "audit_partisi", manual).await
}

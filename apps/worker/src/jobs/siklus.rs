//! Economic cycle evaluation job wrapper using unified `aturan_siklus` state machine.

use postgres_primary::PgWorkerOps;
use redis_adapter::RedisAdapter;
use serde_json::Value;

pub async fn run_once(
    ops: &PgWorkerOps,
    redis: Option<&RedisAdapter>,
    manual: bool,
) -> Result<Value, String> {
    crate::execute_job_once(ops, redis, "siklus_evaluasi", manual).await
}

//! Events written in the transaction of the change they report; the worker passes them on.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Peristiwa<'a> {
    /// Writing the same id twice is one event.
    pub event_id: Uuid,
    pub event_type: &'a str,
    pub aggregate_type: &'a str,
    pub aggregate_id: &'a str,
    pub payload: Value,
    pub max_attempts: i32,
}

pub async fn tulis(conn: &mut PgConnection, p: &Peristiwa<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO outbox (event_id, event_type, aggregate_type, aggregate_id, payload, max_attempts)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (event_id) DO NOTHING",
    )
    .bind(p.event_id)
    .bind(p.event_type)
    .bind(p.aggregate_type)
    .bind(p.aggregate_id)
    .bind(&p.payload)
    .bind(p.max_attempts.max(1))
    .execute(conn)
    .await?;
    Ok(())
}

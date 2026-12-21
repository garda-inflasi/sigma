//! Internal ops server (`:9090`) serving `/healthz`, `/readyz` (real PG + Redis probe),
//! and `/metrics`.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use http_core::RedMetrics;
use postgres_primary::PgG1Repo;
use redis_adapter::RedisAdapter;
use serde_json::json;

#[derive(Debug, Clone, Default)]
pub struct OpsState {
    pub pg: Option<Arc<PgG1Repo>>,
    pub redis: Option<Arc<RedisAdapter>>,
    pub metrics: RedMetrics,
}

async fn healthz() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "status": "ok" })))
}

async fn readyz(State(state): State<OpsState>) -> impl IntoResponse {
    let (db_ok, schema_ver) = match &state.pg {
        Some(pg) => match postgres_primary::healthcheck(pg.pool()).await {
            Ok(v) => (true, v),
            Err(e) => {
                tracing::error!(error = %e, "readyz postgres check failed");
                (false, None)
            }
        },
        None => (false, None),
    };

    let redis_ok = match &state.redis {
        Some(r) => r.ping().await.is_ok(),
        None => false,
    };

    if !db_ok {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({
                "status": "not_ready",
                "db": "down",
                "redis": if redis_ok { "ok" } else { "degraded" }
            })),
        );
    }

    let overall = if redis_ok { "ok" } else { "degraded" };
    (
        StatusCode::OK,
        Json(json!({
            "status": overall,
            "db": "ok",
            "schema_version": schema_ver,
            "redis": if redis_ok { "ok" } else { "degraded" }
        })),
    )
}

async fn metrics(State(state): State<OpsState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        state.metrics.render_prometheus(),
    )
}

pub fn ops_router(state: OpsState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics))
        .with_state(state)
}

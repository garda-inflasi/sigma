//! Executive dashboard HTTP route (`GET /v1/dashboard/eksekutif`, live G1 slice).

use axum::extract::{Extension, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http::Method;
use http_core::{ApiError, ProblemCode, RoutePolicy, RouteTable};
use kernel::Principal;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;

pub const EKSEKUTIF_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[(
    Method::GET,
    "/v1/dashboard/eksekutif",
    "dashboard.eksekutif",
    64 * 1024,
    10,
    "Ringkasan eksekutif (inflasi, strategis, fiskal, neraca wilayah)",
)];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in EKSEKUTIF_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = std::time::Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct EksekutifQuery {
    wilayah: Option<String>,
}

async fn get_eksekutif(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<EksekutifQuery>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk dashboard eksekutif belum di-wire",
        )
        .into_response();
    };
    let Some(pg) = live.pg else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk dashboard eksekutif belum di-wire",
        )
        .into_response();
    };

    let wilayah = q
        .wilayah
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or("11");
    let include_fiskal = principal
        .as_ref()
        .is_some_and(|Extension(p)| p.has_permission("fiskal.lihat"));

    let cache_key = format!("apiv2:eksekutif:{wilayah}:f{}", u8::from(include_fiskal));
    if let Some(ref redis) = live.redis
        && let Some(cached) = redis.get_string(&cache_key).await
        && let Ok(val) = serde_json::from_str::<Value>(&cached)
    {
        return Json(val).into_response();
    }

    match pg.get_eksekutif_summary(wilayah, include_fiskal).await {
        Ok(summary) => {
            let body = json!({
                "code": "OK",
                "message": "Ringkasan eksekutif berhasil diambil",
                "data": summary
            });
            if let Some(ref redis) = live.redis
                && let Ok(s) = serde_json::to_string(&body)
            {
                redis.set_string_ex(&cache_key, &s, 20).await;
            }
            Json(body).into_response()
        }
        Err(e) => http_core::internal_error("eksekutif", e),
    }
}

pub fn routes() -> Router {
    Router::new().route("/v1/dashboard/eksekutif", get(get_eksekutif))
}

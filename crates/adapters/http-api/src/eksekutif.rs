//! Executive dashboard HTTP route (`GET /v1/dashboard/eksekutif`, live G1 slice).

use axum::extract::{Extension, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http::Method;
use http_core::{ApiError, DataEnv, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal, validate_wilayah_kode};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::umum::tanpa_demo;

pub const EKSEKUTIF_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[(
    Method::GET,
    "/v1/dashboard/eksekutif",
    "dashboard.eksekutif",
    64 * 1024,
    10,
    "Ringkasan eksekutif (inflasi, strategis, fiskal, neraca wilayah, 23 kab/kota, prioritas dan dampak pemerataan)",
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

/// BPS region code: 2 digits (province) or 4 digits (regency); `11` (Aceh) when absent.
fn wilayah_valid(raw: Option<&str>) -> Result<String, KernelError> {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok("11".into());
    };
    let kode = validate_wilayah_kode(raw)?;
    if !matches!(kode.len(), 2 | 4) || !kode.bytes().all(|b| b.is_ascii_digit()) {
        return Err(KernelError::Validation(
            "wilayah harus kode BPS 2 atau 4 digit".into(),
        ));
    }
    Ok(kode)
}

async fn get_eksekutif(
    deps: Option<Extension<G1LiveDeps>>,
    env: Option<Extension<DataEnv>>,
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

    let wilayah = match wilayah_valid(q.wilayah.as_deref()) {
        Ok(w) => w,
        Err(e) => return http_core::map_kernel_error(e),
    };
    let wilayah = wilayah.as_str();
    let include_fiskal = principal
        .as_ref()
        .is_some_and(|Extension(p)| p.has_permission("fiskal.lihat"));

    // Production reads leave seed rows out, so the two environments never share a cached summary.
    let tanpa_demo = tanpa_demo(env.as_ref());
    let cache_key = format!(
        "apiv2:eksekutif:{wilayah}:f{}:{}",
        u8::from(include_fiskal),
        if tanpa_demo { "prod" } else { "staging" }
    );
    if let Some(ref redis) = live.redis
        && let Some(cached) = redis.get_string(&cache_key).await
        && let Ok(val) = serde_json::from_str::<Value>(&cached)
    {
        return Json(val).into_response();
    }

    match pg
        .get_eksekutif_summary(wilayah, include_fiskal, tanpa_demo)
        .await
    {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilayah_harus_kode_bps() {
        assert_eq!(wilayah_valid(None).unwrap(), "11");
        assert_eq!(wilayah_valid(Some(" ")).unwrap(), "11");
        assert_eq!(wilayah_valid(Some("1171")).unwrap(), "1171");
        for salah in ["11;DROP", "../11", "abcd", "111", "11711", "11 71", "1\u{0}1"] {
            assert!(
                matches!(wilayah_valid(Some(salah)), Err(KernelError::Validation(_))),
                "{salah}"
            );
        }
    }
}

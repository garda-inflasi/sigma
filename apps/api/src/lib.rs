//! Composition root helpers exposed for integration tests and `main.rs`.
#![allow(deprecated)]

pub mod config;
pub mod state;

use std::sync::Arc;

use axum::{Extension, Router};
use http_admin::{AdminAccessConfig, AdminLiveDeps};
use http_api::G1LiveDeps;
use http_core::{LayerProbe, RouteTable};
use http_wiring::{Opsi, tumpuk};
use security::jwt::JwtManager;

pub fn build_merged_router(
    admin_access: AdminAccessConfig,
    probe: Option<LayerProbe>,
) -> Result<Router, String> {
    build_live_router(admin_access, probe, G1LiveDeps::default(), None, 10)
}

pub fn build_live_router(
    admin_access: AdminAccessConfig,
    probe: Option<LayerProbe>,
    g1_deps: G1LiveDeps,
    jwt_manager: Option<Arc<JwtManager>>,
    auth_rate_limit_per_min: u64,
) -> Result<Router, String> {
    build_live_router_with(admin_access, g1_deps, Opsi { jwt: jwt_manager, auth_rate_limit_per_min, probe, ..Opsi::default() })
}

pub fn build_live_router_with(
    admin_access: AdminAccessConfig,
    g1_deps: G1LiveDeps,
    opsi: Opsi,
) -> Result<Router, String> {
    let mut route_table = RouteTable::new();
    http_api::register_policies(&mut route_table)?;
    http_admin::register_policies(&mut route_table)?;

    let admin_deps = AdminLiveDeps {
        domain: g1_deps.domain.clone(),
        ops: g1_deps.master_ops.clone(),
        auth_ops: g1_deps.auth_ops.clone(),
        ops_17_21: g1_deps.ops_17_21.clone(),
        secondary: g1_deps.secondary.clone(),
        redis: g1_deps.redis.clone(),
        email: g1_deps.email.clone(),
    };

    let routes = Router::new()
        .merge(http_api::build_api_router())
        .merge(http_admin::build_admin_router(admin_access)?.layer(Extension(admin_deps)));
    Ok(tumpuk(routes, route_table, g1_deps, opsi))
}

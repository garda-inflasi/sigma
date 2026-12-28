//! Public HTTP API adapter (`/v1/auth/*`, `/v1/auth/me/aktivitas`, `/.well-known/jwks.json`).
//! STRICT ISOLATION: MUST NEVER depend on `http-admin`.
#![allow(deprecated)]

pub mod auth;
pub mod cold_storage;
pub mod core;
pub mod crawler_dataset;
pub mod dashboard;
pub mod eksekutif;
pub mod ews;
pub mod harga;
pub mod hnt;
pub mod inflasi;
pub mod impersonation;
pub mod impor_data;
pub mod kalender;
pub mod indikator;
pub mod intervensi;
pub mod kpi;
pub mod lapangan;
pub mod live;
pub mod master;
pub mod ml;
pub mod ml_client;
pub mod ml_enrich;
mod ml_lampiran;
pub mod openapi;
mod passkey;
pub mod policy_brief;
pub mod prediksi;
pub mod profile;
mod sesi;
pub mod siklus;
pub mod spasial;
pub mod sumber_data;
pub mod umum;

use axum::Router;
use http_core::RouteTable;

pub use live::G1LiveDeps;
pub use sesi::nama_perangkat;
pub use openapi::build_api_openapi;

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    auth::register_policies(table)?;
    profile::register_policies(table)?;
    impersonation::register_policies(table)?;
    master::register_policies(table)?;
    sumber_data::register_policies(table)?;
    crawler_dataset::register_policies(table)?;
    impor_data::register_policies(table)?;
    kalender::register_policies(table)?;
    indikator::register_policies(table)?;
    hnt::register_policies(table)?;
    inflasi::register_policies(table)?;
    harga::register_policies(table)?;
    lapangan::register_policies(table)?;
    dashboard::register_policies(table)?;
    eksekutif::register_policies(table)?;
    ews::register_policies(table)?;
    prediksi::register_policies(table)?;
    spasial::register_policies(table)?;
    cold_storage::register_policies(table)?;
    intervensi::register_policies(table)?;
    policy_brief::register_policies(table)?;
    kpi::register_policies(table)?;
    siklus::register_policies(table)?;
    ml::register_policies(table)?;
    Ok(())
}

pub fn build_api_router() -> Router {
    Router::new()
        .merge(auth::routes())
        .merge(profile::routes())
        .merge(impersonation::routes())
        .merge(master::routes())
        .merge(sumber_data::routes())
        .merge(crawler_dataset::routes())
        .merge(impor_data::routes())
        .merge(kalender::routes())
        .merge(indikator::routes())
        .merge(hnt::routes())
        .merge(inflasi::routes())
        .merge(harga::routes())
        .merge(lapangan::routes())
        .merge(dashboard::routes())
        .merge(eksekutif::routes())
        .merge(ews::routes())
        .merge(prediksi::routes())
        .merge(spasial::routes())
        .merge(cold_storage::routes())
        .merge(intervensi::routes())
        .merge(policy_brief::routes())
        .merge(kpi::routes())
        .merge(siklus::routes())
        .merge(ml::routes())
        .layer(axum::middleware::from_fn(ml_enrich::ml_enrich_middleware))
}

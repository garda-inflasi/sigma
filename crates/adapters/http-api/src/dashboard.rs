//! `/v1/dashboard/operasional/*`. Every read is limited to the regencies of the caller, read fresh from the database;
//! a filter outside that scope gives an empty answer. The three aggregated reads are kept in Redis for a few seconds.

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Extension, Query};
use axum::response::Response;
use axum::routing::get;
use chrono::{NaiveDate, Utc};
use dashboard::saringan::{Permintaan, Saringan};
use dashboard::{DASHBOARD_CACHE_TTL_SECS, build_cache_key, kpi, today_wib};
use http::Method;
use http_core::{DataEnv, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal};
use postgres_primary::{PgOps0510, Wilayah};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::umum::{galat, ok, pemanggil, tanpa_demo, tidak_siap};

pub const DASHBOARD_ROUTE_SPECS: &[(Method, &str, &str, Option<&str>, &str)] = &[
    (Method::GET, "/v1/dashboard/operasional/kpi", "dashboard.operasional", None, "KPI operasional"),
    (Method::GET, "/v1/dashboard/operasional/heatmap", "dashboard.operasional", None, "Heatmap perubahan harga per komoditas dan kabupaten"),
    (Method::GET, "/v1/dashboard/operasional/aktivitas-lapangan", "dashboard.operasional", None, "Agregat aktivitas lapangan"),
    (Method::GET, "/v1/dashboard/operasional/pembanding-harga", "dashboard.operasional", None, "Pembanding harga vs sumber eksternal"),
    (Method::GET, "/v1/dashboard/operasional/cuaca", "dashboard.operasional", None, "Cuaca harian wilayah"),
    (Method::GET, "/v1/dashboard/operasional/aktivitas-petugas", "dashboard.operasional", Some("harga.lihat"), "Aktivitas petugas 7 hari WIB (wajib harga.lihat)"),
    (Method::GET, "/v1/dashboard/operasional/stok", "dashboard.operasional", None, "Stok cold storage per komoditas"),
    (Method::GET, "/v1/dashboard/operasional/produsen", "dashboard.operasional", None, "Harga, margin, dan produksi di tingkat produsen"),
    (Method::GET, "/v1/dashboard/operasional/logistik", "dashboard.operasional", None, "Pergerakan stok dan rute aktif 7 hari"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, secondary, _) in DASHBOARD_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.required_permission = Some((*perm).to_string());
        policy.secondary_permission = secondary.map(ToOwned::to_owned);
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct FilterQuery {
    kabupaten_kode: Option<String>,
    komoditas_kode: Option<String>,
    dari: Option<String>,
    sampai: Option<String>,
}

type Deps = Option<Extension<G1LiveDeps>>;
type Pemanggil = Option<Extension<Principal>>;

/// Checked filter and scope of one request.
struct Baca {
    live: G1LiveDeps,
    ops: Arc<PgOps0510>,
    hari: NaiveDate,
    saringan: Saringan,
    /// `None`: nothing of what was asked for is in the caller's scope.
    wilayah: Option<Wilayah>,
}

impl Baca {
    async fn mulai(deps: Deps, principal: Pemanggil, f: FilterQuery) -> Result<Self, Box<Response>> {
        let (_, uid) = pemanggil(principal)?;
        let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("dashboard"))) };
        let (Some(ops), Some(sec)) = (live.ops_05_10.clone(), live.secondary.clone()) else {
            return Err(Box::new(tidak_siap("dashboard")));
        };
        let hari = today_wib(Utc::now());
        let minta = Permintaan {
            kabupaten_kode: f.kabupaten_kode,
            komoditas_kode: f.komoditas_kode,
            dari: f.dari,
            sampai: f.sampai,
        };
        let saringan = Saringan::baca(&minta, hari).map_err(|m| Box::new(galat(ProblemCode::ValidationFailed, m)))?;
        let cakupan = sec.load_cakupan_from_db(uid).await.map_err(|e| Box::new(http_core::internal_error("dashboard", e)))?;
        let wilayah = Wilayah::irisi(&cakupan, saringan.kabupaten_kode.as_deref());
        Ok(Self { live, ops, hari, saringan, wilayah })
    }

    fn komoditas(&self) -> Option<&str> {
        self.saringan.komoditas_kode.as_deref()
    }

    /// Result of `hitung`, or the one of a few seconds ago for the same scope and filter.
    async fn simpanan<F>(&self, nama: &str, hitung: F) -> Response
    where
        F: Future<Output = Result<Value, KernelError>>,
    {
        let s = &self.saringan;
        let kunci = match &self.live.redis {
            None => None,
            Some(r) => {
                let epoch = r.get_epoch("apiv2:dash:epoch").await;
                let wilayah = self.wilayah.as_ref().map_or("-", |w| w.kode().unwrap_or("semua"));
                let filter = format!("{}:{}:{}:{}", s.komoditas_kode.as_deref().unwrap_or("semua"), s.dari, s.sampai, s.periode);
                Some((r, build_cache_key(nama, epoch, wilayah, &filter, self.hari)))
            }
        };
        if let Some((r, k)) = &kunci
            && let Some(v) = r.get_string(k).await.and_then(|v| serde_json::from_str::<Value>(&v).ok())
        {
            return ok(v);
        }
        match hitung.await {
            Ok(v) => {
                if let Some((r, k)) = &kunci {
                    r.set_string_ex(k, &v.to_string(), DASHBOARD_CACHE_TTL_SECS).await;
                }
                ok(v)
            }
            Err(e) => http_core::internal_error("dashboard", e),
        }
    }
}

fn jawab(hasil: Result<impl Into<Value>, KernelError>) -> Response {
    match hasil {
        Ok(v) => ok(v),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_kpi(deps: Deps, principal: Pemanggil, Query(f): Query<FilterQuery>) -> Response {
    let b = match Baca::mulai(deps, principal, f).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    let s = &b.saringan;
    b.simpanan("kpi", async {
        let (fakta, target) = match &b.wilayah {
            None => (Vec::new(), Vec::new()),
            Some(w) => {
                let fakta = b.ops.dashboard_fakta_kpi(w, b.komoditas(), kpi::awal_fakta(s), s.sampai).await?;
                // Targets are set for the province, so a part of it is not judged against them.
                let seluruh_aceh = w.kode().is_none() && s.komoditas_kode.is_none();
                (fakta, if seluruh_aceh { b.ops.dashboard_target_kpi(s.sampai).await? } else { Vec::new() })
            }
        };
        serde_json::to_value(kpi::rakit(&fakta, s, b.hari, &target)).map_err(|e| KernelError::Internal(e.to_string()))
    })
    .await
}

async fn get_heatmap(deps: Deps, principal: Pemanggil, Query(f): Query<FilterQuery>) -> Response {
    let b = match Baca::mulai(deps, principal, f).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    b.simpanan("heatmap", async {
        match &b.wilayah {
            Some(w) => b.ops.dashboard_heatmap(w, &b.saringan).await,
            None => Ok(json!({ "kabupaten": [], "komoditas": [], "sel": [] })),
        }
    })
    .await
}

async fn get_produsen(deps: Deps, principal: Pemanggil, Query(f): Query<FilterQuery>) -> Response {
    let b = match Baca::mulai(deps, principal, f).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    b.simpanan("produsen", b.ops.dashboard_produsen(b.wilayah.as_ref(), b.komoditas(), b.hari)).await
}

async fn get_aktivitas_lapangan(deps: Deps, principal: Pemanggil) -> Response {
    let b = match Baca::mulai(deps, principal, FilterQuery::default()).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match &b.wilayah {
        Some(w) => jawab(b.ops.dashboard_aktivitas_lapangan(w, b.hari).await),
        None => ok(json!([])),
    }
}

async fn get_pembanding_harga(deps: Deps, principal: Pemanggil) -> Response {
    match Baca::mulai(deps, principal, FilterQuery::default()).await {
        Ok(b) => jawab(b.ops.dashboard_pembanding_harga(b.wilayah.as_ref(), b.hari).await),
        Err(r) => *r,
    }
}

async fn get_cuaca(deps: Deps, principal: Pemanggil) -> Response {
    let b = match Baca::mulai(deps, principal, FilterQuery::default()).await {
        Ok(b) => b,
        Err(r) => return *r,
    };
    match &b.wilayah {
        Some(w) => jawab(b.ops.dashboard_cuaca(w, b.hari).await),
        None => ok(json!([])),
    }
}

async fn get_aktivitas_petugas(deps: Deps, principal: Pemanggil, Query(f): Query<FilterQuery>) -> Response {
    match Baca::mulai(deps, principal, f).await {
        Ok(b) => jawab(b.ops.dashboard_aktivitas_petugas(b.wilayah.as_ref(), b.hari, Utc::now()).await),
        Err(r) => *r,
    }
}

async fn get_stok(deps: Deps, principal: Pemanggil, Query(f): Query<FilterQuery>) -> Response {
    match Baca::mulai(deps, principal, f).await {
        Ok(b) => jawab(b.ops.dashboard_stok(b.wilayah.as_ref(), b.komoditas(), b.hari).await),
        Err(r) => *r,
    }
}

async fn get_logistik(
    deps: Deps,
    env: Option<Extension<DataEnv>>,
    principal: Pemanggil,
    Query(f): Query<FilterQuery>,
) -> Response {
    let tanpa_demo = tanpa_demo(env.as_ref());
    match Baca::mulai(deps, principal, f).await {
        Ok(b) => jawab(
            b.ops
                .dashboard_logistik(b.wilayah.as_ref(), b.komoditas(), b.hari, tanpa_demo)
                .await,
        ),
        Err(r) => *r,
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/dashboard/operasional/kpi", get(get_kpi))
        .route("/v1/dashboard/operasional/heatmap", get(get_heatmap))
        .route("/v1/dashboard/operasional/aktivitas-lapangan", get(get_aktivitas_lapangan))
        .route("/v1/dashboard/operasional/pembanding-harga", get(get_pembanding_harga))
        .route("/v1/dashboard/operasional/cuaca", get(get_cuaca))
        .route("/v1/dashboard/operasional/aktivitas-petugas", get(get_aktivitas_petugas))
        .route("/v1/dashboard/operasional/stok", get(get_stok))
        .route("/v1/dashboard/operasional/produsen", get(get_produsen))
        .route("/v1/dashboard/operasional/logistik", get(get_logistik))
}

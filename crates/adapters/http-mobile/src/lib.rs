//! HTTP adapter of `api-mobile`: envelope, errors, version gate and the routes whose context has been moved.
//!
//! Every other feature is still served by the handlers of the web (`http-api`), in the shape of the web. Those routes
//! are not in `openapi/mobile.json` and not part of the contract. Admin routes live in `http-admin`, which this crate
//! must never depend on.

pub mod acuan;
pub mod balasan;
pub mod ekstrak;
pub mod foto;
pub mod galat;
pub mod harga;
pub mod kinerja;
pub mod klien;
pub mod kode_etik;
pub mod kode_galat;
pub mod masuk;
pub mod openapi;
pub mod perangkat;
pub mod profil;
pub mod push;
pub mod rute;
pub mod sinkron;
pub mod tugas;
pub mod versi;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Extension, Request};
use axum::routing::{any_service, get};
use http::Method;
use http_core::{ApiError, PeriksaAwalFn, ProblemCode, RedMetrics, RoutePolicy, RouteTable, TulisGalatFn};
use serde_json::json;

use crate::klien::KlienApp;
use crate::rute::Daftar;
use crate::versi::{KebijakanVersi, versi_app};

pub const VERSI_PATH: &str = "/v1/app/version";
/// Leaving must always be possible, also from an application that is too old.
const TANPA_BATAS_VERSI: &[&str] = &[VERSI_PATH, masuk::LOGOUT_PATH];

/// Web routes that make no sense on a phone: a Google sign-in that returns to a web page, and the work of a coordinator.
const HANYA_WEB: &[(Method, &str)] = &[
    (Method::POST, "/v1/auth/sso/google/authorize"),
    (Method::POST, "/v1/auth/sso/google/callback"),
    (Method::POST, "/v1/lapangan/tugas"),
    (Method::PATCH, "/v1/lapangan/tugas/{id}"),
    (Method::GET, "/v1/lapangan/tugas/penerima"),
];

fn is_hanya_web(metode: &Method, path: &str) -> bool {
    HANYA_WEB.iter().any(|(m, web)| m == metode && *web == path)
}

/// Contexts behind the routes of this crate.
#[derive(Debug, Clone, Default)]
pub struct UseCases {
    pub harga: Option<::harga::application::HargaUseCases>,
    pub lapangan: Option<lapangan::application::LapanganUseCases>,
    pub identitas: Option<identity::application::IdentitasUseCases>,
    pub notifikasi: Option<notifikasi::application::NotifikasiUseCases>,
    pub sinkron: sinkron::Sinkron,
}

/// Routes of this crate; their set is the contract in `openapi/mobile.json`.
pub fn rute_mobile(versi: Arc<KebijakanVersi>, uc: UseCases) -> Daftar {
    Daftar::default()
        .rute(
            Method::GET,
            RoutePolicy::default_public(VERSI_PATH),
            get(versi_app).layer(Extension(versi)),
        )
        .gabung(masuk::rute(uc.identitas.clone()))
        .gabung(profil::rute(uc.identitas.clone()))
        .gabung(perangkat::rute(uc.identitas))
        .gabung(push::rute(uc.notifikasi))
        .gabung(harga::rute(uc.harga.clone()))
        .gabung(harga::rincian::rute(uc.harga.clone()))
        .gabung(sinkron::rute(uc.harga, uc.sinkron))
        .gabung(tugas::rute(uc.lapangan.clone()))
        .gabung(acuan::rute(uc.lapangan.clone()))
        .gabung(kinerja::rute(uc.lapangan.clone()))
        .gabung(kode_etik::rute(uc.lapangan.clone()))
        .gabung(foto::rute(uc.lapangan))
}

fn tabel_web() -> Result<RouteTable, String> {
    let mut web = RouteTable::new();
    http_api::register_policies(&mut web)?;
    Ok(web)
}

fn tabel_sendiri(rute: &Daftar) -> Result<RouteTable, String> {
    let mut sendiri = RouteTable::new();
    for (metode, kebijakan) in &rute.kebijakan {
        sendiri.insert(metode.clone(), kebijakan.clone())?;
    }
    Ok(sendiri)
}

/// Fixed web paths that a parameter of this crate would swallow: `/v1/harga/hnt` also fits `/v1/harga/{id}`. They are
/// declared again next to it, where the fixed path wins, or they would run with the policy of the parameter.
fn tertutup(web: &RouteTable, sendiri: &RouteTable) -> Result<Vec<(Method, RoutePolicy)>, String> {
    let ada = |path: &str| sendiri.semua().iter().any(|(_, p)| p.path_template == path);
    let mut hasil = Vec::new();
    for (metode, kebijakan) in web.semua() {
        let path = &kebijakan.path_template;
        if ada(path) || sendiri.metode(path).is_empty() {
            continue;
        }
        if path.contains('{') {
            return Err(format!("{metode} {path} tertutup rute lain; pindahkan juga"));
        }
        hasil.push((metode.clone(), kebijakan.clone()));
    }
    Ok(hasil)
}

/// Policies of this crate, with those of the web behind them for routes that have not moved.
///
/// A path moves with all its methods: [`router`] would answer `405` to a method that stayed behind.
pub fn tabel(rute: &Daftar) -> Result<RouteTable, String> {
    let web = tabel_web()?;
    let mut sendiri = tabel_sendiri(rute)?;
    for (_, kebijakan) in &rute.kebijakan {
        let path = &kebijakan.path_template;
        let is_pindah = |m: &Method| sendiri.lookup(m, path).is_some();
        let sisa = web
            .metode(path)
            .into_iter()
            .filter(|m| !is_hanya_web(m, path))
            .find(|m| !is_pindah(m) && web.lookup(m, path).is_some_and(|p| p.path_template == *path));
        if let Some(m) = sisa {
            return Err(format!(
                "{m} {path} masih di http-api; pindahkan bersama metode lainnya"
            ));
        }
    }
    for (metode, kebijakan) in tertutup(&web, &sendiri)? {
        sendiri.insert(metode, kebijakan)?;
    }
    Ok(sendiri.dengan_cadangan(web))
}

pub fn router(rute: Daftar) -> Result<Router, String> {
    let web = http_api::build_api_router();
    let mut tetap: Vec<String> = tertutup(&tabel_web()?, &tabel_sendiri(&rute)?)?
        .into_iter()
        .map(|(_, p)| p.path_template)
        .collect();
    tetap.sort_unstable();
    tetap.dedup();
    let sendiri = tetap
        .iter()
        .fold(rute.router, |r, path| r.route(path, any_service(web.clone())));
    Ok(sendiri.fallback_service(web))
}

fn is_dilayani(table: &RouteTable, metode: &Method, path: &str) -> bool {
    table
        .lookup(metode, path)
        .is_some_and(|p| !is_hanya_web(metode, &p.path_template))
}

/// `404` to everything without a policy, so a route that was added to a router but not to the table is unreachable
/// instead of open; `405` when only the method is wrong.
fn gerbang(table: &RouteTable, metode: &Method, path: &str) -> Result<(), Box<ApiError>> {
    if is_dilayani(table, metode, path) {
        return Ok(());
    }
    let ada: Vec<&str> = table
        .metode(path)
        .into_iter()
        .filter(|m| is_dilayani(table, m, path))
        .map(Method::as_str)
        .collect();
    Err(Box::new(if ada.is_empty() {
        ApiError::new(ProblemCode::NotFound, "rute tidak ditemukan")
    } else {
        ApiError::new(
            ProblemCode::MethodNotAllowed,
            format!("metode {metode} tidak didukung"),
        )
        .dengan_rincian(json!({ "metode": ada.join(", ") }))
    }))
}

/// Unknown routes, missing headers and old versions are answered before rate limit and sign-in.
pub fn periksa_awal(
    table: RouteTable,
    versi: Arc<KebijakanVersi>,
    metrics: Option<RedMetrics>,
) -> PeriksaAwalFn {
    Arc::new(move |req: &mut Request<Body>| {
        let path = req.uri().path();
        gerbang(&table, req.method(), path)?;
        let klien = KlienApp::dari_header(req.headers());
        if path == VERSI_PATH {
            if let Ok(k) = klien {
                req.extensions_mut().insert(k);
            }
            return Ok(());
        }
        let klien = klien?;
        if let Some(m) = &metrics {
            m.record_version(klien.platform.nama(), klien.versi.to_string());
        }
        if !TANPA_BATAS_VERSI.contains(&path) {
            versi.periksa(&klien)?;
        }
        let span = tracing::Span::current();
        span.record("platform", klien.platform.nama());
        span.record("versi_app", tracing::field::display(klien.versi));
        req.extensions_mut().insert(klien);
        Ok(())
    })
}

pub fn tulis_galat() -> TulisGalatFn {
    // The last step of every request, inside its span: one line with its id, account, route and version.
    Arc::new(|resp, id: &str| {
        tracing::info!(status = resp.status().as_u16(), "permintaan selesai");
        galat::tulis(resp, id)
    })
}

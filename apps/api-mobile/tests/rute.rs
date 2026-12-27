#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! The mobile API serves what the web API serves, behind the same checks, and nothing else.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use http_core::{AuthMode, RoutePolicy, RouteTable};
use http_mobile::UseCases;
use http_mobile::versi::KebijakanVersi;
use http_wiring::Opsi;
use security::jwt::{JwtManager, MOBILE_API_AUDIENCE};
use tower::ServiceExt;

const SECRET: &str = "rahasia-uji-yang-cukup-panjang-32b";

fn web() -> Router {
    let jwt = Some(Arc::new(JwtManager::new(SECRET)));
    api::build_live_router(
        AdminAccessConfig::default(),
        None,
        G1LiveDeps::default(),
        jwt,
        1000,
    )
    .unwrap()
}

fn mobile() -> Router {
    let jwt = Some(Arc::new(
        JwtManager::new(SECRET).with_audience(MOBILE_API_AUDIENCE),
    ));
    api_mobile::susun(
        G1LiveDeps::default(),
        Opsi {
            jwt,
            auth_rate_limit_per_min: 1000,
            ..Opsi::default()
        },
        KebijakanVersi::default(),
    )
    .unwrap()
}

async fn status(app: &Router, method: &Method, path: &str, token: Option<&str>) -> StatusCode {
    let mut req = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .header("x-app-version", "1.0.0")
        .header("x-platform", "android");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    app.clone()
        .oneshot(req.body(Body::from("{}")).unwrap())
        .await
        .unwrap()
        .status()
}

/// Every documented route of the public API as `(method, path with ids filled in, template)`.
fn rute(doc: &serde_json::Value) -> Vec<(Method, String, String)> {
    let mut all = Vec::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        for method in item.as_object().unwrap().keys() {
            let Ok(m) = method.to_ascii_uppercase().parse::<Method>() else {
                continue;
            };
            let filled = path
                .split('/')
                .map(|s| if s.starts_with('{') { "1" } else { s })
                .collect::<Vec<_>>()
                .join("/");
            all.push((m, filled, path.clone()));
        }
    }
    all
}

/// What a phone is answered on a route that only the web has.
fn hanya_web(method: &Method, path: &str) -> Option<StatusCode> {
    match (method.as_str(), path) {
        (_, "/v1/auth/sso/google/authorize" | "/v1/auth/sso/google/callback")
        | ("POST", "/v1/lapangan/tugas")
        | ("GET", "/v1/lapangan/tugas/penerima") => Some(StatusCode::NOT_FOUND),
        // The phone reads the same path.
        ("PATCH", "/v1/lapangan/tugas/{id}") => Some(StatusCode::METHOD_NOT_ALLOWED),
        _ => None,
    }
}

/// Moved routes that are open to more people than on the web: `(path, permission here, permission on the web)`.
/// An officer reads their own entry; the handler keeps those of others from them.
/// Leaving works without a valid access token, so here it needs no sign-in.
const KELUAR: &str = "/v1/auth/logout";
const LEBIH_LUAS: [(&str, &str, &str); 1] = [("/v1/harga/{id}", "harga.lihat|harga.input", "harga.lihat")];

#[tokio::test]
async fn every_web_feature_is_there_with_the_same_policy() {
    let (web, mobile) = (web(), mobile());
    let mut of_web = RouteTable::new();
    http_api::register_policies(&mut of_web).unwrap();
    let sendiri = http_mobile::rute_mobile(Arc::default(), UseCases::default());
    let of_mobile = http_mobile::tabel(&sendiri).unwrap();
    let pindah: Vec<_> = sendiri
        .kebijakan
        .iter()
        .map(|(m, p)| (m.clone(), p.path_template.clone()))
        .collect();
    let all = rute(&http_api::build_api_openapi());
    assert!(all.len() > 140, "{}", all.len());
    for (method, path, template) in all {
        if let Some(harap) = hanya_web(&method, &template) {
            assert_eq!(
                status(&mobile, &method, &path, None).await,
                harap,
                "{method} {path}"
            );
            continue;
        }
        if template == KELUAR {
            assert_eq!(
                status(&mobile, &method, &path, None).await,
                StatusCode::SERVICE_UNAVAILABLE,
                "reaches its handler, which has no database here"
            );
            continue;
        }
        let policy = of_mobile.lookup(&method, &path);
        assert!(policy.is_some(), "{method} {path}");
        let policy_web = of_web.lookup(&method, &path);
        if pindah.contains(&(method.clone(), template.clone())) {
            // Its body limit and timeout are its own; who may call it is not.
            let siapa = |p: Option<&RoutePolicy>| p.map(|p| (p.auth_mode, p.required_permission.clone()));
            if let Some((_, di_sini, di_web)) = LEBIH_LUAS.iter().find(|l| l.0 == template) {
                let izin = |p: Option<&RoutePolicy>| p.and_then(|p| p.required_permission.clone());
                assert_eq!(izin(policy).as_deref(), Some(*di_sini), "{method} {path}");
                assert_eq!(izin(policy_web).as_deref(), Some(*di_web), "{method} {path}");
                assert_eq!(
                    policy.map(|p| p.auth_mode),
                    policy_web.map(|p| p.auth_mode),
                    "{method} {path}"
                );
            } else {
                assert_eq!(siapa(policy), siapa(policy_web), "{method} {path}");
            }
        } else {
            assert_eq!(policy, policy_web, "{method} {path}");
        }
        let (w, m) = (
            status(&web, &method, &path, None).await,
            status(&mobile, &method, &path, None).await,
        );
        assert_eq!(w, m, "{method} {path} without a token");
        assert_ne!(m, StatusCode::NOT_FOUND, "{method} {path}");
    }
}

#[tokio::test]
async fn admin_and_unknown_routes_do_not_exist() {
    let app = mobile();
    let mut found = 0;
    for (method, path, template) in rute(&http_admin::build_admin_openapi()) {
        found += 1;
        for path in [
            path.clone(),
            path.replacen("/admin/v1/", "/v1/", 1),
            path.replacen("/admin/v1/", "/v1/admin/", 1),
        ] {
            assert_eq!(
                status(&app, &method, &path, None).await,
                StatusCode::NOT_FOUND,
                "{method} {path} ({template})"
            );
        }
    }
    assert!(found > 25, "{found}");
    for path in ["/", "/healthz", "/metrics", "/v1/harga/", "/v1//harga"] {
        assert_eq!(
            status(&app, &Method::GET, path, None).await,
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
}

#[tokio::test]
async fn head_needs_a_token_like_get() {
    for app in [web(), mobile()] {
        for path in [
            "/v1/harga",
            "/v1/auth/sessions",
            "/v1/lapangan/harga/1/foto",
            "/v1/auth/me",
        ] {
            assert_eq!(
                status(&app, &Method::GET, path, None).await,
                StatusCode::UNAUTHORIZED,
                "GET {path}"
            );
            assert_eq!(
                status(&app, &Method::HEAD, path, None).await,
                StatusCode::UNAUTHORIZED,
                "HEAD {path}"
            );
        }
    }
}

#[test]
fn the_openapi_file_is_current() {
    let berkas = concat!(env!("CARGO_MANIFEST_DIR"), "/../../openapi/mobile.json");
    let isi = std::fs::read_to_string(berkas).unwrap();
    assert!(
        isi == api_mobile::openapi().unwrap(),
        "openapi/mobile.json usang: jalankan `make mobile/openapi`"
    );
}

#[test]
fn the_openapi_document_has_exactly_the_routes_of_this_api() {
    let rute = http_mobile::rute_mobile(Arc::default(), UseCases::default());
    let doc = http_mobile::openapi::dokumen(&rute).unwrap();
    let mut di_dokumen: Vec<String> = Vec::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        di_dokumen.extend(item.as_object().unwrap().keys().map(|m| format!("{m} {path}")));
    }
    let mut di_server: Vec<String> = Vec::new();
    for (metode, kebijakan) in &rute.kebijakan {
        let (m, path) = (metode.as_str().to_ascii_lowercase(), &kebijakan.path_template);
        let operasi = &doc["paths"][path][&m];
        let bearer = operasi["security"].as_array().is_some_and(|s| !s.is_empty());
        assert_eq!(bearer, kebijakan.auth_mode == AuthMode::Bearer, "{m} {path}");
        let izin = operasi["x-izin"].as_array().map(|semua| {
            semua
                .iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("|")
        });
        assert_eq!(izin, kebijakan.required_permission, "{m} {path}");
        di_server.push(format!("{m} {path}"));
    }
    di_dokumen.sort();
    di_server.sort();
    assert_eq!(di_dokumen, di_server);
}

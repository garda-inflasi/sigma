#![allow(clippy::unwrap_used, clippy::panic, deprecated)]
//! A panic in a handler or a layer is answered with 500 in the format of the API and leaves no secret in the log.

use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::routing::get;
use http::{Method, Request};
use http_api::G1LiveDeps;
use http_core::{RedMetrics, RoutePolicy, RouteTable};
use http_wiring::{Kontrak, Opsi, tumpuk};
use serde_json::Value;
use tower::ServiceExt;

const RAHASIA: &str = "sandi-petugas-123";

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, isi: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(isi);
        Ok(isi.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn handler_panik() -> &'static str {
    tokio::task::yield_now().await;
    panic!("gagal membaca {RAHASIA}")
}

fn app(kontrak: Kontrak, metrics: &RedMetrics) -> Router {
    let mut tabel = RouteTable::new();
    for path in ["/v1/panik", "/v1/baik"] {
        tabel
            .insert(Method::GET, RoutePolicy::default_public(path))
            .unwrap();
    }
    let rute = Router::new()
        .route("/v1/panik", get(handler_panik))
        .route("/v1/baik", get(|| async { "baik" }));
    let opsi = Opsi {
        metrics: Some(metrics.clone()),
        kontrak,
        ..Opsi::default()
    };
    tumpuk(rute, tabel, G1LiveDeps::default(), opsi)
}

async fn minta(app: &Router, path: &str) -> (u16, http::HeaderMap, String) {
    let req = Request::get(path)
        .header("x-request-id", "uji-panik-1")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let (status, headers) = (resp.status().as_u16(), resp.headers().clone());
    let isi = to_bytes(resp.into_body(), 1 << 16).await.unwrap();
    (status, headers, String::from_utf8(isi.to_vec()).unwrap())
}

/// One test: the panic hook and the log belong to the whole process.
#[tokio::test]
async fn a_panic_is_answered_logged_and_counted_without_its_message() {
    let log = Log::default();
    let tujuan = log.clone();
    tracing_subscriber::fmt()
        .json()
        .with_writer(move || tujuan.clone())
        .init();
    http_wiring::catat_panik();

    let web = Kontrak::default;
    let mobile = || Kontrak {
        periksa_awal: None,
        tulis_galat: Some(http_mobile::tulis_galat()),
    };
    // Runs in the layer of the rate limit, outside `INNER_CATCH_PANIC`.
    let lapisan = |k: Kontrak| Kontrak {
        periksa_awal: Some(Arc::new(|req| {
            assert!(req.uri().path() != "/v1/panik", "gagal membaca {RAHASIA}");
            Ok(())
        })),
        ..k
    };
    let kasus = [
        ("web handler", web(), false),
        ("mobile handler", mobile(), true),
        ("web layer", lapisan(web()), false),
        ("mobile layer", lapisan(mobile()), true),
    ];
    for (nama, kontrak, is_mobile) in kasus {
        log.0.lock().unwrap().clear();
        let metrics = RedMetrics::new();
        let app = app(kontrak, &metrics);
        let (status, headers, teks) = minta(&app, "/v1/panik").await;
        assert_eq!(status, 500, "{nama}");
        assert_eq!(headers["x-request-id"], "uji-panik-1", "{nama}");
        assert_eq!(headers["x-content-type-options"], "nosniff", "{nama}");
        assert!(
            headers["cache-control"].to_str().unwrap().contains("no-store"),
            "{nama}"
        );
        let isi: Value = serde_json::from_str(&teks).unwrap();
        if is_mobile {
            assert_eq!(isi["error"]["code"], "KESALAHAN_SERVER", "{nama}: {teks}");
            assert_eq!(isi["error"]["request_id"], "uji-panik-1", "{nama}: {teks}");
        } else {
            assert_eq!(headers["content-type"], "application/problem+json", "{nama}");
            assert_eq!(isi["code"], "INTERNAL_ERROR", "{nama}: {teks}");
        }
        assert!(
            !teks.contains(RAHASIA) && !teks.contains("panik.rs"),
            "{nama}: {teks}"
        );

        let catatan = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        let baris: Vec<Value> = catatan
            .lines()
            .map(|b| serde_json::from_str(b).unwrap())
            .collect();
        let hook = baris.iter().find(|b| b["fields"]["message"] == "panic").unwrap();
        assert!(
            hook["fields"]["lokasi"].as_str().unwrap().contains("panik.rs"),
            "{hook}"
        );
        assert_eq!(hook["span"]["request_id"], "uji-panik-1", "{nama}: {hook}");
        assert!(!catatan.contains(RAHASIA), "{nama}: {catatan}");

        assert!(
            metrics
                .render_prometheus()
                .contains("route=\"/v1/panik\",status=\"500\"} 1"),
            "{nama}"
        );
        assert_eq!(
            minta(&app, "/v1/baik").await.0,
            200,
            "{nama}: the next request works"
        );
    }
}

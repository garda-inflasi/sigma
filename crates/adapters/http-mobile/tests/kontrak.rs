#![allow(clippy::unwrap_used)]
//! One error format from every layer, the version gate, and the two rate limits.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::routing::{get, post};
use http_core::{
    ApiError, BearerAuthFn, LimitedJson, ProblemCode, RateLimitFn, RoutePolicy, RouteTable, SISA_HEADER,
    StackConfig, UserLimitFn, build_9layer_stack,
};
use http_mobile::rute::berizin;
use http_mobile::versi::{KebijakanVersi, VersiPlatform, versi_app};
use kernel::Principal;
use serde_json::{Value, json};
use tower::ServiceExt;

const PER_PENGGUNA: u64 = 3;

fn masuk() -> BearerAuthFn {
    Arc::new(|token: String| {
        Box::pin(async move {
            let Some(akun) = token.strip_prefix("akun-") else {
                return Err(ApiError::new(ProblemCode::Unauthorized, "token salah"));
            };
            Ok(Principal {
                user_id: akun.into(),
                role: "OPS_MAHASISWA".into(),
                permissions: vec![],
                session_id: None,
                password_change_required: false,
                mfa_setup_required: false,
                impersonation: None,
                authenticated_at: chrono::Utc::now(),
            })
        })
    })
}

fn hitung(pakai: &Mutex<HashMap<String, u64>>, kunci: String, batas: u64) -> Result<u64, u64> {
    let mut pakai = pakai.lock().unwrap();
    let n = pakai.entry(kunci).or_insert(0);
    *n += 1;
    batas.checked_sub(*n).ok_or(30)
}

fn versi() -> Arc<KebijakanVersi> {
    let android = VersiPlatform::baru(
        Some("1.4.0"),
        Some("1.10.0"),
        Some("https://play.google.com/store/apps/details?id=uji"),
        None,
    );
    Arc::new(KebijakanVersi {
        android: android.unwrap(),
        ios: VersiPlatform::default(),
    })
}

fn tabel() -> RouteTable {
    let mut t = RouteTable::new();
    for (m, k) in [
        (Method::GET, RoutePolicy::default_public(http_mobile::VERSI_PATH)),
        (Method::GET, RoutePolicy::bearer("/v1/ok")),
        (Method::GET, berizin("/v1/rahasia", "a.b")),
        (Method::GET, RoutePolicy::bearer("/v1/rusak")),
        (Method::GET, RoutePolicy::bearer("/v1/lama")),
        (Method::POST, RoutePolicy::bearer("/v1/isi")),
        (Method::POST, RoutePolicy::bearer("/v1/auth/logout")),
    ] {
        let k = RoutePolicy {
            body_limit_bytes: 64,
            timeout: Duration::from_millis(100),
            ..k
        };
        t.insert(m, k).unwrap();
    }
    t
}

fn app(per_ip: u64) -> Router {
    app_versi(per_ip, versi())
}

fn app_versi(per_ip: u64, versi: Arc<KebijakanVersi>) -> Router {
    let router = Router::new()
        .route(
            http_mobile::VERSI_PATH,
            get(versi_app).layer(axum::Extension(versi.clone())),
        )
        .route("/v1/ok", get(|| async { "ok" }))
        .route("/v1/rahasia", get(|| async { "ok" }))
        .route(
            "/v1/rusak",
            get(|| async {
                ApiError::new(
                    ProblemCode::InternalError,
                    "sqlx: SELECT x FROM pengguna, /srv/app",
                )
            }),
        )
        .route("/v1/lama", get(|| tokio::time::sleep(Duration::from_secs(5))))
        .route(
            "/v1/isi",
            post(|LimitedJson(_): LimitedJson<HashMap<String, u8>>| async { "ok" }),
        )
        .route("/v1/auth/logout", post(|| async { "ok" }));
    let (ip, akun) = (Mutex::default(), Mutex::default());
    let rate_limiter: RateLimitFn = Arc::new(move |alamat, _| {
        let hasil = hitung(&ip, alamat, per_ip);
        Box::pin(async move { hasil })
    });
    let user_limiter: UserLimitFn = Arc::new(move |id| {
        let hasil = hitung(&akun, id, PER_PENGGUNA);
        Box::pin(async move { hasil })
    });
    build_9layer_stack(
        router,
        StackConfig {
            route_table: Arc::new(tabel()),
            rate_limiter: Some(rate_limiter),
            user_limiter: Some(user_limiter),
            bearer_auth: Some(masuk()),
            periksa_awal: Some(http_mobile::periksa_awal(tabel(), versi, None)),
            tulis_galat: Some(http_mobile::tulis_galat()),
            ..StackConfig::default()
        },
    )
}

struct Kirim<'a> {
    metode: Method,
    path: &'a str,
    token: &'a str,
    versi: Option<&'a str>,
    isi: String,
}

fn ambil<'a>(path: &'a str, token: &'a str) -> Kirim<'a> {
    Kirim {
        metode: Method::GET,
        path,
        token,
        versi: Some("1.4.0"),
        isi: String::new(),
    }
}

fn post_isi(isi: &str) -> Kirim<'static> {
    Kirim {
        metode: Method::POST,
        isi: isi.into(),
        ..ambil("/v1/isi", "akun-a")
    }
}

async fn kirim(app: &Router, k: Kirim<'_>) -> (u16, HeaderMap, Value) {
    let mut req = Request::builder()
        .method(k.metode)
        .uri(k.path)
        .header("content-type", "application/json")
        .header("content-length", k.isi.len())
        .header("authorization", format!("Bearer {}", k.token));
    if let Some(v) = k.versi {
        req = req.header("x-app-version", v).header("x-platform", "android");
    }
    let resp = app
        .clone()
        .oneshot(req.body(Body::from(k.isi)).unwrap())
        .await
        .unwrap();
    let (status, headers) = (resp.status(), resp.headers().clone());
    let isi = to_bytes(resp.into_body(), 1 << 16).await.unwrap();
    (
        status.as_u16(),
        headers,
        serde_json::from_slice(&isi).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn every_layer_answers_in_one_error_format() {
    let app = app(1000);
    for (k, status, kode) in [
        (
            Kirim {
                versi: None,
                ..ambil("/v1/ok", "akun-a")
            },
            400,
            "HEADER_WAJIB",
        ),
        (post_isi("{rusak"), 400, "VALIDASI_GAGAL"),
        (ambil("/v1/ok", "salah"), 401, "TOKEN_TIDAK_VALID"),
        (ambil("/v1/rahasia", "akun-b"), 403, "TIDAK_BERIZIN"),
        (ambil("/v1/tidak-ada", "akun-a"), 404, "TIDAK_DITEMUKAN"),
        (
            Kirim {
                metode: Method::DELETE,
                ..ambil("/v1/ok", "akun-a")
            },
            405,
            "METODE_TIDAK_DIDUKUNG",
        ),
        (post_isi(&"x".repeat(65)), 413, "BODY_TERLALU_BESAR"),
        (
            Kirim {
                versi: Some("1.3.9"),
                ..ambil("/v1/ok", "akun-a")
            },
            426,
            "VERSI_KEDALUWARSA",
        ),
        (ambil("/v1/rusak", "akun-c"), 500, "KESALAHAN_SERVER"),
        (ambil("/v1/lama", "akun-d"), 504, "WAKTU_HABIS"),
    ] {
        let path = k.path.to_owned();
        let (s, headers, isi) = kirim(&app, k).await;
        assert_eq!(
            (s, isi["error"]["code"].as_str()),
            (status, Some(kode)),
            "{path} {isi}"
        );
        assert_eq!(headers["content-type"], "application/json", "{path}");
        assert_eq!(
            headers["x-request-id"],
            isi["error"]["request_id"].as_str().unwrap(),
            "{path}"
        );
        assert!(isi["error"]["details"].is_object(), "{isi}");
        assert!(
            !isi.to_string().contains("sqlx") && !isi.to_string().contains("/srv"),
            "{isi}"
        );
    }
}

#[tokio::test]
async fn an_old_version_is_told_to_update_before_anything_else() {
    let app = app(1000);
    let (status, _, isi) = kirim(
        &app,
        Kirim {
            versi: Some("1.3.9"),
            ..ambil("/v1/ok", "salah")
        },
    )
    .await;
    assert_eq!(status, 426);
    assert_eq!(isi["error"]["details"]["min_version"], "1.4.0");
    assert!(
        isi["error"]["details"]["store_url"]
            .as_str()
            .unwrap()
            .starts_with("https://")
    );
    for versi in ["1.4.0", "1.10.0"] {
        let (status, ..) = kirim(
            &app,
            Kirim {
                versi: Some(versi),
                ..ambil("/v1/ok", "akun-a")
            },
        )
        .await;
        assert_eq!(status, 200, "{versi}");
    }
    let keluar = Kirim {
        metode: Method::POST,
        versi: Some("1.0.0"),
        ..ambil("/v1/auth/logout", "akun-a")
    };
    assert_eq!(kirim(&app, keluar).await.0, 200);

    let (status, _, isi) = kirim(
        &app,
        Kirim {
            versi: Some("1.0.0"),
            ..ambil(http_mobile::VERSI_PATH, "")
        },
    )
    .await;
    assert_eq!(status, 200, "{isi}");
    assert_eq!(isi["data"]["force_update"], true);
    assert!(isi["meta"]["request_id"].is_string());
    let tanpa = |path| Kirim {
        versi: None,
        ..ambil(path, "")
    };
    let (status, _, isi) = kirim(&app, tanpa("/v1/app/version?platform=ios")).await;
    assert_eq!(
        (status, &isi["data"]["min_version"], &isi["data"]["force_update"]),
        (200, &json!(null), &json!(false))
    );
    assert_eq!(kirim(&app, tanpa(http_mobile::VERSI_PATH)).await.0, 400);
    assert_eq!(kirim(&app, tanpa("/v1/app/version?platform=web")).await.0, 400);
}

#[tokio::test]
async fn an_app_that_is_not_in_a_store_yet_gets_null_instead_of_a_link() {
    let android = VersiPlatform::baru(
        Some("1.0.0"),
        Some("1.1.0"),
        Some(" "),
        Some("Minta APK ke koordinator."),
    );
    let app = app_versi(
        1000,
        Arc::new(KebijakanVersi {
            android: android.unwrap(),
            ios: VersiPlatform::default(),
        }),
    );
    // A minor version behind the newest one is not blocked.
    for (terpasang, wajib) in [("1.0.0", false), ("0.9.0", true)] {
        let versi = Kirim {
            versi: Some(terpasang),
            ..ambil(http_mobile::VERSI_PATH, "")
        };
        let (status, _, isi) = kirim(&app, versi).await;
        assert_eq!(status, 200, "{isi}");
        assert_eq!(
            isi["data"],
            json!({ "min_version": "1.0.0", "latest_version": "1.1.0", "force_update": wajib,
                    "store_url": null, "pesan": "Minta APK ke koordinator." })
        );
    }
    let lama = Kirim {
        versi: Some("0.9.0"),
        ..ambil("/v1/ok", "akun-a")
    };
    let (status, _, isi) = kirim(&app, lama).await;
    assert_eq!(
        (status, &isi["error"]["details"]["store_url"]),
        (426, &Value::Null)
    );
    assert_eq!(isi["error"]["message"], "Minta APK ke koordinator.");
}

#[tokio::test]
async fn accounts_behind_one_address_have_their_own_limit() {
    let app = app(5);
    for sisa in ["2", "1", "0"] {
        let (status, headers, _) = kirim(&app, ambil("/v1/ok", "akun-a")).await;
        assert_eq!((status, headers[SISA_HEADER].to_str().unwrap()), (200, sisa));
    }
    let (status, headers, isi) = kirim(&app, ambil("/v1/ok", "akun-a")).await;
    assert_eq!(
        (status, isi["error"]["code"].as_str()),
        (429, Some("TERLALU_BANYAK_PERMINTAAN"))
    );
    assert_eq!(headers["retry-after"], "30");
    assert_eq!(headers[SISA_HEADER], "0");
    // The other account still has its own share; the address itself is used up after five requests.
    let (status, headers, _) = kirim(&app, ambil("/v1/ok", "akun-b")).await;
    assert_eq!((status, headers[SISA_HEADER].to_str().unwrap()), (200, "0"));
    assert_eq!(
        kirim(&app, ambil("/v1/ok", "akun-b")).await.0,
        StatusCode::TOO_MANY_REQUESTS.as_u16()
    );
}

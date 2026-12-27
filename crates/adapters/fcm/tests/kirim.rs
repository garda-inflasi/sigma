#![allow(clippy::expect_used, clippy::unwrap_used)]
//! The sender against a server on this machine that answers like Google.

use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use aws_lc_rs::encoding::AsDer;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use fcm::FcmAdapter;
use notifikasi::application::ports::outbound::{GalatPush, Kiriman, PengirimPush};
use notifikasi::domain::perangkat::TokenPush;
use notifikasi::domain::push::JenisPush;
use serde_json::{Value, json};
use uuid::Uuid;

/// Made anew for every run, so that no private key has to be kept in the repository.
static KUNCI: LazyLock<String> = LazyLock::new(|| {
    let kunci = KeyPair::generate(KeySize::Rsa2048).unwrap();
    let isi = STANDARD.encode(kunci.as_der().unwrap().as_ref());
    format!("-----BEGIN PRIVATE KEY-----\n{isi}\n-----END PRIVATE KEY-----\n")
});

/// Access tokens handed out, and the messages that arrived with their `Authorization`.
type Catatan = (u32, Vec<(String, Value)>);

#[derive(Clone, Default)]
struct Google(Arc<Mutex<Catatan>>);

async fn token(State(g): State<Google>, isi: String) -> Json<Value> {
    assert!(isi.starts_with("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion="));
    let mut g = g.0.lock().unwrap();
    g.0 += 1;
    Json(json!({ "access_token": format!("akses-{}", g.0), "expires_in": 3600 }))
}

async fn kirim(
    State(g): State<Google>,
    Path(proyek): Path<String>,
    headers: HeaderMap,
    Json(isi): Json<Value>,
) -> (StatusCode, [(&'static str, &'static str); 1], Json<Value>) {
    assert_eq!(proyek, "proyek-uji");
    let auth = headers["authorization"].to_str().unwrap().to_owned();
    let galat = |kode: &str| json!({ "error": { "details": [{ "errorCode": kode }] } });
    let (status, jawab) = match isi["message"]["token"].as_str().unwrap() {
        "hilang" => (404, galat("UNREGISTERED")),
        "asing" => (403, galat("SENDER_ID_MISMATCH")),
        "rusak" => (
            400,
            json!({ "error": { "details": [{ "fieldViolations": [{ "field": "message.token" }] }] } }),
        ),
        "isi" => (400, galat("INVALID_ARGUMENT")),
        "sibuk" => (503, json!({})),
        "basi" if auth == "Bearer akses-1" => (401, json!({})),
        _ => (200, json!({ "name": "x" })),
    };
    g.0.lock().unwrap().1.push((auth, isi));
    (
        StatusCode::from_u16(status).unwrap(),
        [("retry-after", "120")],
        Json(jawab),
    )
}

async fn layani() -> (Google, String) {
    let g = Google::default();
    let app = Router::new()
        .route("/token", post(token))
        .route("/v1/projects/{proyek}/messages:send", post(kirim))
        .with_state(g.clone());
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
    (g, url)
}

fn akun() -> String {
    json!({ "project_id": "proyek-uji", "client_email": "uji@example.id", "private_key": *KUNCI }).to_string()
}

async fn satu(fcm: &FcmAdapter, token: &str) -> Result<(), GalatPush> {
    let kiriman = Kiriman {
        token: &TokenPush::parse(token).unwrap(),
        jenis: JenisPush::HargaDitolak,
        id: "42",
        kunci: Uuid::from_u128(7),
        isi: JenisPush::HargaDitolak.isi(1),
    };
    fcm.kirim(&kiriman).await
}

#[tokio::test]
async fn answers_decide_whether_a_phone_is_forgotten_or_tried_again() {
    let (g, url) = layani().await;
    let fcm = FcmAdapter::baru(&akun(), &url, &format!("{url}/token"));
    assert!(fcm.is_aktif());
    satu(&fcm, "baik").await.unwrap();
    for mati in ["hilang", "asing", "rusak"] {
        assert_eq!(satu(&fcm, mati).await, Err(GalatPush::TokenMati), "{mati}");
    }
    assert!(matches!(satu(&fcm, "isi").await, Err(GalatPush::Tetap(_))));
    let sibuk = Err(GalatPush::Sementara {
        sebab: "FCM menjawab HTTP 503".into(),
        tunggu: Some(Duration::from_secs(120)),
    });
    assert_eq!(satu(&fcm, "sibuk").await, sibuk);
    {
        let g = g.0.lock().unwrap();
        assert_eq!(g.0, 1, "one access token for all messages");
        let m = &g.1[0].1["message"];
        assert_eq!(
            m["data"],
            json!({ "type": "HARGA_DITOLAK", "id": "42", "kunci": Uuid::from_u128(7) })
        );
        assert_eq!(
            m["android"]["notification"]["tag"],
            m["apns"]["headers"]["apns-collapse-id"]
        );
    }
    // An access token that was withdrawn is replaced at the next attempt.
    assert!(matches!(
        satu(&fcm, "basi").await,
        Err(GalatPush::Sementara { .. })
    ));
    satu(&fcm, "basi").await.unwrap();
}

#[tokio::test]
async fn a_dead_service_or_a_bad_key_is_an_answer_not_a_panic() {
    let mati = "http://127.0.0.1:1";
    let fcm = FcmAdapter::baru(&akun(), mati, &format!("{mati}/token"));
    let galat = satu(&fcm, "rahasia-hp").await.unwrap_err();
    assert!(matches!(&galat, GalatPush::Sementara { sebab, .. } if !sebab.contains("rahasia-hp")));
    assert!(!format!("{fcm:?}").contains("uji@example.id"));
    for salah in [
        "",
        "  ",
        "bukan json",
        "{}",
        r#"{"project_id":"a/b","client_email":"","private_key":""}"#,
    ] {
        let fcm = FcmAdapter::baru(salah, mati, mati);
        assert!(!fcm.is_aktif(), "{salah}");
        assert!(matches!(satu(&fcm, "x").await, Err(GalatPush::Tetap(_))));
    }
}

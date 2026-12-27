use std::sync::{Arc, Mutex};

use garda_sdk::domain::secret::Secret;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

fn config(base_url: String) -> HttpConfig {
    HttpConfig {
        base_url,
        app_version: "1.2.3".into(),
        platform: "android",
        device_id: Uuid::from_u128(7),
    }
}

/// HTTP/1 server with one reply per connection; returns its address and the last request head it received.
async fn spawn_server(reply: Vec<u8>) -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let received = Arc::new(Mutex::new(String::new()));
    let record = received.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buffer = vec![0; 8192];
            let length = socket.read(&mut buffer).await.unwrap_or(0);
            *record.lock().unwrap() = String::from_utf8_lossy(&buffer[..length]).into_owned();
            let _ = socket.write_all(&reply).await;
        }
    });
    (address, received)
}

fn http_reply(body: &str, headers: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n{headers}connection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn every_request_carries_the_required_headers() {
    let headers = "etag: \"e\"\r\nretry-after: 7\r\ndate: Sun, 27 Dec 2026 01:02:03 GMT\r\n";
    let (base_url, received) = spawn_server(http_reply("{}", headers)).await;
    let transport = HttpTransport::new(&config(base_url)).unwrap();
    let request = ApiRequest {
        query: vec![("tanggal", "a b&c".into())],
        idempotency_key: Some("k-1".into()),
        entry_version: Some(4),
        json: Some(b"{}".to_vec().into()),
        access_token: Some(Secret::new("t")),
        ..ApiRequest::new(HttpMethod::Post, "/v1/x")
    };
    let response = transport.send(&request).await.unwrap();
    assert_eq!(
        (
            response.status,
            response.etag.as_deref(),
            response.retry_after_seconds
        ),
        (200, Some("\"e\""), Some(7))
    );
    assert_eq!(
        response.server_time.unwrap().to_rfc3339(),
        "2026-12-27T01:02:03+00:00"
    );
    let head = received.lock().unwrap().to_ascii_lowercase();
    for required in [
        "post /v1/x?tanggal=a+b%26c http/1.1",
        "x-app-version: 1.2.3",
        "x-platform: android",
        "x-device-id: 00000000-0000-0000-0000-000000000007",
        "accept-language: id",
        "idempotency-key: k-1",
        "if-match: \"4\"",
        "authorization: bearer t",
        "content-type: application/json",
    ] {
        assert!(head.contains(required), "{required} missing in {head}");
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn a_photo_goes_in_the_field_the_contract_names() {
    let (base_url, received) = spawn_server(http_reply("{}", "")).await;
    let transport = HttpTransport::new(&config(base_url)).unwrap();
    let request = ApiRequest {
        idempotency_key: Some("id:foto".into()),
        photo: Some(garda_sdk::application::ports::PhotoUpload {
            bytes: Arc::new(b"JPEG-BYTES".to_vec()),
        }),
        ..ApiRequest::new(HttpMethod::Post, "/v1/lapangan/harga/1/foto")
    };
    transport.send(&request).await.unwrap();
    let head = received.lock().unwrap().to_ascii_lowercase();
    for required in [
        "content-type: multipart/form-data; boundary=",
        "idempotency-key: id:foto",
        "content-length: ",
    ] {
        assert!(head.contains(required), "{required} missing in {head}");
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn oversized_and_truncated_answers_are_typed_errors() {
    let request = ApiRequest {
        max_response_bytes: 1000,
        ..ApiRequest::new(HttpMethod::Get, "/v1/x")
    };
    let lying_length = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n7d0\r\n".to_vec();
    for (reply, expected) in [
        (http_reply(&"x".repeat(1001), ""), ErrorKind::ResponseTooLarge),
        (
            [lying_length, vec![b'x'; 2000]].concat(),
            ErrorKind::ResponseTooLarge,
        ),
        (
            b"HTTP/1.1 200 OK\r\ncontent-length: 500\r\n\r\npartial".to_vec(),
            ErrorKind::Network,
        ),
        (b"not http".to_vec(), ErrorKind::Network),
        (Vec::new(), ErrorKind::Network),
    ] {
        let (base_url, _) = spawn_server(reply).await;
        let transport = HttpTransport::new(&config(base_url)).unwrap();
        assert_eq!(transport.send(&request).await.unwrap_err(), expected);
    }
    let (base_url, _) = spawn_server(http_reply(&"x".repeat(1000), "")).await;
    assert_eq!(
        HttpTransport::new(&config(base_url))
            .unwrap()
            .send(&request)
            .await
            .unwrap()
            .body
            .len(),
        1000
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let (base_url, _) = spawn_server(
        b"HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\n\r\n".to_vec(),
    )
    .await;
    let transport = HttpTransport::new(&config(base_url)).unwrap();
    assert_eq!(
        transport
            .send(&ApiRequest::new(HttpMethod::Get, "/v1/x"))
            .await
            .unwrap()
            .status,
        302
    );
}

/// TLS server with its own CA; returns its address and that CA.
async fn spawn_tls_server() -> (String, reqwest::Certificate) {
    let ca_key = rcgen::KeyPair::generate().unwrap();
    let mut ca = rcgen::CertificateParams::new(vec![]).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let root = ca.self_signed(&ca_key).unwrap();
    let key = rcgen::KeyPair::generate().unwrap();
    let issuer = rcgen::Issuer::new(ca, ca_key);
    let leaf = rcgen::CertificateParams::new(vec!["localhost".into()])
        .unwrap()
        .signed_by(&key, &issuer)
        .unwrap();
    let crypto_provider = Arc::new(crypto_provider());
    let tls = rustls::ServerConfig::builder_with_provider(crypto_provider)
        .with_safe_default_protocol_versions()
        .unwrap();
    let secret = rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into();
    let tls = tls
        .with_no_client_auth()
        .with_single_cert(vec![leaf.der().clone()], secret)
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("https://localhost:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            if let Ok(mut socket) = acceptor.accept(tcp).await {
                let _ = socket.read(&mut [0; 8192]).await;
                let _ = socket.write_all(&http_reply("{}", "")).await;
                let _ = socket.shutdown().await;
            }
        }
    });
    (address, reqwest::Certificate::from_der(root.der()).unwrap())
}

#[tokio::test]
async fn only_the_built_in_authorities_are_trusted() {
    let (base_url, ca) = spawn_tls_server().await;
    let request = ApiRequest::new(HttpMethod::Get, "/v1/x");
    // Control: the server works for a client that trusts this CA.
    let trusting = HttpTransport::with_roots(&config(base_url.clone()), vec![ca]).unwrap();
    assert_eq!(trusting.send(&request).await.unwrap().status, 200);
    let transport = HttpTransport::new(&config(base_url)).unwrap();
    assert_eq!(
        transport.send(&request).await.unwrap_err(),
        ErrorKind::Certificate
    );
}

/// `make app/check` also runs this without debug assertions, where even local addresses are refused.
#[test]
fn plain_http_is_refused() {
    let attempt = |base_url: &str| {
        HttpTransport::new(&config(base_url.into()))
            .map(|_| ())
            .map_err(|error| error.kind)
    };
    for base_url in [
        "http://api-mobile.gardainflasi.id",
        "ftp://a",
        "file:///etc/hosts",
        "",
        "not a url",
    ] {
        assert_eq!(attempt(base_url), Err(ErrorKind::AddressRejected), "{base_url}");
    }
    let local = if cfg!(debug_assertions) {
        Ok(())
    } else {
        Err(ErrorKind::AddressRejected)
    };
    assert_eq!(attempt("http://127.0.0.1:8080"), local);
    assert_eq!(attempt("https://api-mobile.gardainflasi.id"), Ok(()));
}

#[tokio::test]
async fn a_path_cannot_leave_the_api() {
    let transport = HttpTransport::new(&config("https://localhost:1".into())).unwrap();
    for path in [
        "//jahat.id/v1/",
        "/admin",
        "/v1/../admin",
        "/v1/x?y=1",
        "https://jahat.id/v1/",
    ] {
        assert_eq!(
            transport
                .send(&ApiRequest::new(HttpMethod::Get, path))
                .await
                .unwrap_err(),
            ErrorKind::AddressRejected,
            "{path}"
        );
    }
}

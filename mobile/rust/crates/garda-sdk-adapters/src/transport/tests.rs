use std::sync::{Arc, Mutex};

use garda_sdk::domain::rahasia::Rahasia;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

fn konfigurasi(basis: String) -> KonfigurasiHttp {
    KonfigurasiHttp {
        basis,
        versi_aplikasi: "1.2.3".into(),
        platform: "android",
        id_perangkat: Uuid::from_u128(7),
    }
}

/// Peladen HTTP/1 satu balasan per sambungan; mengembalikan alamat dan kepala permintaan yang diterimanya.
async fn peladen(jawaban: Vec<u8>) -> (String, Arc<Mutex<String>>) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = format!("http://{}", l.local_addr().unwrap());
    let diterima = Arc::new(Mutex::new(String::new()));
    let catat = diterima.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let mut b = vec![0; 8192];
            let n = s.read(&mut b).await.unwrap_or(0);
            *catat.lock().unwrap() = String::from_utf8_lossy(&b[..n]).into_owned();
            let _ = s.write_all(&jawaban).await;
        }
    });
    (alamat, diterima)
}

fn balas(isi: &str, kepala: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\ncontent-length: {}\r\n{kepala}connection: close\r\n\r\n{isi}",
        isi.len()
    )
    .into_bytes()
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn every_request_carries_the_required_headers() {
    let kepala = "etag: \"e\"\r\nretry-after: 7\r\ndate: Sun, 27 Dec 2026 01:02:03 GMT\r\n";
    let (basis, diterima) = peladen(balas("{}", kepala)).await;
    let t = HttpTransport::baru(&konfigurasi(basis)).unwrap();
    let p = Permintaan {
        kueri: vec![("tanggal", "a b&c".into())],
        kunci_idempotensi: Some("k-1".into()),
        versi_entri: Some(4),
        json: Some(b"{}".to_vec()),
        akses: Some(Rahasia::baru("t")),
        ..Permintaan::baru(Metode::Post, "/v1/x")
    };
    let b = t.kirim(&p).await.unwrap();
    assert_eq!(
        (b.status, b.etag.as_deref(), b.coba_lagi_detik),
        (200, Some("\"e\""), Some(7))
    );
    assert_eq!(b.waktu_server.unwrap().to_rfc3339(), "2026-12-27T01:02:03+00:00");
    let k = diterima.lock().unwrap().to_ascii_lowercase();
    for harus in [
        "post /v1/x?tanggal=a+b%26c http/1.1",
        "x-app-version: 1.2.3",
        "x-platform: android",
        "x-device-id: 00000000-0000-0000-0000-000000000007",
        "accept-language: id",
        "idempotency-key: k-1",
        "if-match: 4",
        "authorization: bearer t",
        "content-type: application/json",
    ] {
        assert!(k.contains(harus), "{harus} tidak ada di {k}");
    }
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn oversized_and_truncated_answers_are_typed_errors() {
    let p = Permintaan {
        batas_balasan: 1000,
        ..Permintaan::baru(Metode::Get, "/v1/x")
    };
    let bohong = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n7d0\r\n".to_vec();
    for (jawaban, harapan) in [
        (balas(&"x".repeat(1001), ""), Jenis::BalasanTerlaluBesar),
        ([bohong, vec![b'x'; 2000]].concat(), Jenis::BalasanTerlaluBesar),
        (
            b"HTTP/1.1 200 OK\r\ncontent-length: 500\r\n\r\nsepotong".to_vec(),
            Jenis::Jaringan,
        ),
        (b"bukan http".to_vec(), Jenis::Jaringan),
        (Vec::new(), Jenis::Jaringan),
    ] {
        let (basis, _) = peladen(jawaban).await;
        let t = HttpTransport::baru(&konfigurasi(basis)).unwrap();
        assert_eq!(t.kirim(&p).await.unwrap_err(), harapan);
    }
    let (basis, _) = peladen(balas(&"x".repeat(1000), "")).await;
    assert_eq!(
        HttpTransport::baru(&konfigurasi(basis))
            .unwrap()
            .kirim(&p)
            .await
            .unwrap()
            .isi
            .len(),
        1000
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let (basis, _) =
        peladen(b"HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\n\r\n".to_vec())
            .await;
    let t = HttpTransport::baru(&konfigurasi(basis)).unwrap();
    assert_eq!(
        t.kirim(&Permintaan::baru(Metode::Get, "/v1/x"))
            .await
            .unwrap()
            .status,
        302
    );
}

/// Peladen TLS dengan CA buatan sendiri; mengembalikan alamat dan CA-nya.
async fn peladen_tls() -> (String, reqwest::Certificate) {
    let kunci_ca = rcgen::KeyPair::generate().unwrap();
    let mut ca = rcgen::CertificateParams::new(vec![]).unwrap();
    ca.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
    let akar = ca.self_signed(&kunci_ca).unwrap();
    let kunci = rcgen::KeyPair::generate().unwrap();
    let penerbit = rcgen::Issuer::new(ca, kunci_ca);
    let daun = rcgen::CertificateParams::new(vec!["localhost".into()])
        .unwrap()
        .signed_by(&kunci, &penerbit)
        .unwrap();
    let penyedia = Arc::new(penyedia());
    let tls = rustls::ServerConfig::builder_with_provider(penyedia)
        .with_safe_default_protocol_versions()
        .unwrap();
    let rahasia = rustls::pki_types::PrivatePkcs8KeyDer::from(kunci.serialize_der()).into();
    let tls = tls
        .with_no_client_auth()
        .with_single_cert(vec![daun.der().clone()], rahasia)
        .unwrap();
    let terima = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = format!("https://localhost:{}", l.local_addr().unwrap().port());
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            if let Ok(mut s) = terima.accept(s).await {
                let _ = s.read(&mut [0; 8192]).await;
                let _ = s.write_all(&balas("{}", "")).await;
                let _ = s.shutdown().await;
            }
        }
    });
    (alamat, reqwest::Certificate::from_der(akar.der()).unwrap())
}

#[tokio::test]
async fn only_the_built_in_authorities_are_trusted() {
    let (basis, ca) = peladen_tls().await;
    let p = Permintaan::baru(Metode::Get, "/v1/x");
    // Pembanding: peladennya sehat bagi yang memercayai CA itu.
    let percaya = HttpTransport::dengan_akar(&konfigurasi(basis.clone()), vec![ca]).unwrap();
    assert_eq!(percaya.kirim(&p).await.unwrap().status, 200);
    let t = HttpTransport::baru(&konfigurasi(basis)).unwrap();
    assert_eq!(t.kirim(&p).await.unwrap_err(), Jenis::Sertifikat);
}

/// Dijalankan juga dengan `--release` oleh `make app/periksa`: di sana alamat lokal pun ditolak.
#[test]
fn plain_http_is_refused() {
    let coba = |basis: &str| {
        HttpTransport::baru(&konfigurasi(basis.into()))
            .map(|_| ())
            .map_err(|g| g.jenis)
    };
    for basis in [
        "http://api-mobile.gardainflasi.id",
        "ftp://a",
        "file:///etc/hosts",
        "",
        "bukan alamat",
    ] {
        assert_eq!(coba(basis), Err(Jenis::AlamatDitolak), "{basis}");
    }
    let lokal = if cfg!(debug_assertions) {
        Ok(())
    } else {
        Err(Jenis::AlamatDitolak)
    };
    assert_eq!(coba("http://127.0.0.1:8080"), lokal);
    assert_eq!(coba("https://api-mobile.gardainflasi.id"), Ok(()));
}

#[tokio::test]
async fn a_path_cannot_leave_the_api() {
    let t = HttpTransport::baru(&konfigurasi("https://localhost:1".into())).unwrap();
    for path in [
        "//jahat.id/v1/",
        "/admin",
        "/v1/../admin",
        "/v1/x?y=1",
        "https://jahat.id/v1/",
    ] {
        assert_eq!(
            t.kirim(&Permintaan::baru(Metode::Get, path)).await.unwrap_err(),
            Jenis::AlamatDitolak,
            "{path}"
        );
    }
}

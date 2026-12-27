//! D4: penanda rahasia melewati setiap jalan masuk SDK, dan tidak satu pun muncul di log pada tingkat TRACE, termasuk log
//! pustaka di bawahnya.

// Clippy hanya mengenali fungsi #[test], bukan tiruan di berkas ini.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use garda_sdk::application::ports::{BrankasToken, Cache, Metode, PembukaSimpanan, Permintaan};
use garda_sdk::application::usecases::{buka_simpanan::BukaSimpanan, klien::Klien, muat::Muat};
use garda_sdk::domain::galat::Galat;
use garda_sdk::domain::rahasia::Rahasia;
use garda_sdk_adapters::jam::{IdAcak, JamSistem};
use garda_sdk_adapters::simpanan::FolderSimpanan;
use garda_sdk_adapters::transport::{HttpTransport, KonfigurasiHttp};
use garda_sdk_ffi::api::sdk::Sdk;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const TOKEN: &str = "KENARI-token";
const SANDI: &str = "KENARI-sandi";
const KODE: &str = "KENARI-731946";
const EMAIL: &str = "kenari-petugas@contoh.id";
const LINTANG: &str = "5.548290731";
const HARGA: &str = "731946825";
const RAHASIA: [&str; 7] = ["KENARI", "kenari", TOKEN, KODE, EMAIL, LINTANG, HARGA];

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Mengingat nilainya, supaya kunci basis data juga bisa dicari di log.
#[derive(Default)]
struct Brankas(Mutex<HashMap<String, Rahasia>>);

#[async_trait]
impl BrankasToken for Brankas {
    async fn baca(&self, k: &str) -> Result<Option<Rahasia>, Galat> {
        Ok(self.0.lock().unwrap().get(k).cloned())
    }
    async fn tulis(&self, k: &str, n: &Rahasia) -> Result<(), Galat> {
        self.0.lock().unwrap().insert(k.into(), n.clone());
        Ok(())
    }
}

/// Menggemakan isi rahasia di balasan sukses maupun galat, menurut path-nya.
async fn peladen() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let mut b = vec![0; 16384];
            let n = s.read(&mut b).await.unwrap_or(0);
            let minta = String::from_utf8_lossy(&b[..n]).into_owned();
            let data = json!({"harga": HARGA, "lintang": LINTANG, "email": EMAIL, "access_token": TOKEN});
            let (status, isi) = if minta.contains("/v1/app/version") {
                (
                    200,
                    json!({"data": {"force_update": false, "min_version": SANDI, "store_url": null}})
                        .to_string(),
                )
            } else if minta.contains("/v1/galat") {
                let e =
                    json!({"code": "HARGA_KONFLIK", "message": EMAIL, "details": data, "request_id": "r-1"});
                (409, json!({ "error": e }).to_string())
            } else if minta.contains("/v1/rusak") {
                (200, format!("{{\"data\": {data}"))
            } else {
                (200, json!({ "data": data }).to_string())
            };
            let kepala = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                isi.len()
            );
            let _ = s.write_all((kepala + &isi).as_bytes()).await;
        }
    });
    alamat
}

fn permintaan(path: &str) -> Permintaan {
    let isi = json!({"email": EMAIL, "password": SANDI, "code": KODE, "harga": HARGA, "lintang": LINTANG});
    Permintaan {
        akses: Some(Rahasia::baru(TOKEN)),
        kueri: vec![("q", EMAIL.into()), ("lat", LINTANG.into())],
        json: Some(isi.to_string().into_bytes()),
        ..Permintaan::baru(Metode::Post, path)
    }
}

#[tokio::test]
async fn secrets_never_reach_the_log() {
    let log = Log::default();
    let tulis = log.clone();
    // Juga menangkap crate `log`, yang dipakai pustaka HTTP dan TLS.
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || tulis.clone())
        .init();

    let basis = peladen().await;
    let folder = std::env::temp_dir().join(format!("garda-sdk-log-{}", Uuid::new_v4()));
    let teks_folder = folder.to_str().unwrap().to_owned();
    let versi_aplikasi = "1.0.0".to_owned();
    let mut cetak = Vec::new();

    let sdk = Sdk::buka(basis.clone(), teks_folder, versi_aplikasi.clone()).unwrap();
    cetak.push(format!("{sdk:?} {:?}", sdk.cek_versi().await.unwrap()));

    let k = KonfigurasiHttp {
        basis,
        versi_aplikasi,
        platform: "android",
        id_perangkat: Uuid::new_v4(),
    };
    let klien = |k: &KonfigurasiHttp| {
        let http = Arc::new(HttpTransport::baru(k).unwrap());
        Arc::new(Klien::baru(http, Arc::new(JamSistem), Arc::new(IdAcak)))
    };
    let sehat = klien(&k);
    let mati = klien(&KonfigurasiHttp {
        basis: "http://127.0.0.1:1".into(),
        ..k
    });
    for path in ["/v1/baik", "/v1/galat", "/v1/rusak"] {
        cetak.push(format!("{:?}", sehat.minta(&permintaan(path)).await));
    }
    let tak_terbaca = sehat
        .minta(&permintaan("/v1/baik"))
        .await
        .unwrap()
        .baca::<Vec<u8>>();
    cetak.push(format!(
        "{tak_terbaca:?} {:?}",
        mati.minta(&permintaan("/v1/baik")).await
    ));

    let brankas = Brankas::default();
    let pembuka = Arc::new(FolderSimpanan(folder.clone()));
    let buka = BukaSimpanan {
        pembuka: pembuka.clone(),
        id: Arc::new(IdAcak),
    };
    let akun = Uuid::new_v4();
    let s = buka.jalankan(&brankas, akun).await.unwrap();
    let muat = Muat {
        klien: sehat,
        jam: Arc::new(JamSistem),
    };
    let get = || Permintaan {
        metode: Metode::Get,
        ..permintaan("/v1/baik")
    };
    cetak.push(format!(
        "{:?}",
        muat.jalankan::<Value>(&*s, "tugas", get()).await.unwrap()
    ));
    let luring = Muat { klien: mati, ..muat };
    let dari_cache = luring.jalankan::<Value>(&*s, "tugas", get()).await.unwrap();
    assert!(dari_cache.is_dari_cache && dari_cache.isi["harga"] == HARGA);
    cetak.push(format!("{dari_cache:?} {:?}", s.baca_cache("tugas").unwrap()));
    let c = Cache {
        isi: SANDI.into(),
        etag: None,
        waktu_server: chrono::DateTime::UNIX_EPOCH,
    };
    s.tulis_cache("lain", &c).unwrap();
    cetak.push(format!(
        "{:?} {:?}",
        pembuka.buka(akun, &Rahasia::baru(SANDI)).err(),
        Rahasia::baru(SANDI)
    ));
    let _ = std::fs::remove_dir_all(&folder);

    let kunci_db: Vec<String> = brankas
        .0
        .lock()
        .unwrap()
        .values()
        .map(|r| r.buka().to_owned())
        .collect();
    assert_eq!(kunci_db.len(), 1);
    let isi = String::from_utf8_lossy(&log.0.lock().unwrap()).into_owned();
    // Pembanding: lognya memang terisi, dari SDK dan dari pustaka di bawahnya.
    assert!(
        isi.contains("garda_sdk") && isi.contains("/v1/galat") && isi.contains("TRACE"),
        "{isi}"
    );
    let semua = isi + &cetak.join("\n");
    for r in RAHASIA.iter().copied().chain(kunci_db.iter().map(String::as_str)) {
        assert!(!semua.contains(r), "{r} muncul di log:\n{semua}");
    }
}

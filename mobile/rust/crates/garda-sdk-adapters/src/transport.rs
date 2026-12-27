//! HTTPS ke `api-mobile`. Header wajib dipasang di sini, jadi tidak ada permintaan yang bisa lupa membawanya.

use std::error::Error;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use garda_sdk::application::ports::{Balasan, Metode, Permintaan, Tenggat, Transport};
use garda_sdk::domain::galat::{Galat, Jenis};
use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{Client, Method, Response, Url, redirect};
use uuid::Uuid;

const SAMBUNG: Duration = Duration::from_secs(10);
const BIASA: Duration = Duration::from_secs(30);
const FOTO: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct KonfigurasiHttp {
    /// Mis. `https://api-mobile.gardainflasi.id`.
    pub basis: String,
    pub versi_aplikasi: String,
    pub platform: &'static str,
    /// UUID acak per pemasangan.
    pub id_perangkat: Uuid,
}

#[derive(Debug, Clone)]
pub struct HttpTransport {
    klien: Client,
    basis: Url,
}

fn ditolak() -> Galat {
    Galat::lokal(Jenis::AlamatDitolak)
}

/// Di build rilis hanya `https`. Build debug juga menerima server di mesin pengembang.
fn alamat(basis: &str) -> Result<Url, Galat> {
    let url = Url::parse(basis).map_err(|_| ditolak())?;
    let is_lokal =
        cfg!(debug_assertions) && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "10.0.2.2"));
    match url.scheme() {
        "https" => Ok(url),
        "http" if is_lokal => Ok(url),
        _ => Err(ditolak()),
    }
}

#[expect(
    deprecated,
    reason = "belum pascakuantum; penggantinya, aws-lc-rs, belum diuji di Android dan iOS"
)]
fn penyedia() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// Hanya akar Mozilla yang ditanam: CA yang dipasang pengguna atau perusahaan di ponsel tidak pernah dipercaya.
fn akar() -> Result<Vec<reqwest::Certificate>, Galat> {
    let semua = webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter();
    semua
        .map(|c| reqwest::Certificate::from_der(c).map_err(|_| ditolak()))
        .collect()
}

fn kepala(k: &KonfigurasiHttp) -> Result<HeaderMap, Galat> {
    let nilai = |v: &str| HeaderValue::from_str(v).map_err(|_| ditolak());
    Ok(HeaderMap::from_iter([
        (
            header::HeaderName::from_static("x-app-version"),
            nilai(&k.versi_aplikasi)?,
        ),
        (
            header::HeaderName::from_static("x-platform"),
            HeaderValue::from_static(k.platform),
        ),
        (
            header::HeaderName::from_static("x-device-id"),
            nilai(&k.id_perangkat.to_string())?,
        ),
        (header::ACCEPT_LANGUAGE, HeaderValue::from_static("id")),
        (header::ACCEPT, HeaderValue::from_static("application/json")),
    ]))
}

impl HttpTransport {
    pub fn baru(k: &KonfigurasiHttp) -> Result<Self, Galat> {
        Self::dengan_akar(k, akar()?)
    }

    fn dengan_akar(k: &KonfigurasiHttp, akar: Vec<reqwest::Certificate>) -> Result<Self, Galat> {
        let basis = alamat(&k.basis)?;
        // Gagal hanya bila penyedia sudah terpasang, dan itu yang diinginkan.
        let _ = penyedia().install_default();
        let klien = Client::builder()
            .tls_certs_only(akar)
            .https_only(basis.scheme() == "https")
            // Token tidak boleh mengikuti pengalihan ke alamat lain.
            .redirect(redirect::Policy::none())
            .default_headers(kepala(k)?)
            .connect_timeout(SAMBUNG)
            .build()
            .map_err(|_| ditolak())?;
        Ok(Self { klien, basis })
    }

    fn susun(&self, p: &Permintaan) -> Result<reqwest::RequestBuilder, Jenis> {
        let metode = match p.metode {
            Metode::Get => Method::GET,
            Metode::Post => Method::POST,
            Metode::Patch => Method::PATCH,
            Metode::Delete => Method::DELETE,
        };
        if !p.path.starts_with("/v1/") || p.path.contains(['?', '#', '\\']) || p.path.contains("..") {
            return Err(Jenis::AlamatDitolak);
        }
        let mut url = self.basis.clone();
        url.set_path(&p.path);
        let tenggat = match p.tenggat {
            Tenggat::Biasa => BIASA,
            Tenggat::Foto => FOTO,
        };
        let mut r = self.klien.request(metode, url).timeout(tenggat);
        if !p.kueri.is_empty() {
            r = r.query(&p.kueri);
        }
        if let Some(t) = &p.akses {
            // Ditandai rahasia oleh reqwest, jadi tidak tercetak pustaka di bawahnya.
            r = r.bearer_auth(t.buka());
        }
        if let Some(k) = &p.kunci_idempotensi {
            r = r.header("idempotency-key", k);
        }
        if let Some(e) = &p.etag {
            r = r.header(header::IF_NONE_MATCH, e);
        }
        if let Some(v) = p.versi_entri {
            r = r.header(header::IF_MATCH, v.to_string());
        }
        if let Some(j) = &p.json {
            r = r.header(header::CONTENT_TYPE, "application/json").body(j.clone());
        }
        Ok(r)
    }
}

fn is_sertifikat(e: &(dyn Error + 'static)) -> bool {
    if let Some(t) = e.downcast_ref::<rustls::Error>() {
        return matches!(
            t,
            rustls::Error::InvalidCertificate(_) | rustls::Error::NoCertificatesPresented
        );
    }
    // io::Error menyembunyikan galat di dalamnya dari `source()`.
    let dalam = e
        .downcast_ref::<std::io::Error>()
        .and_then(std::io::Error::get_ref);
    dalam.is_some_and(|d| is_sertifikat(d)) || e.source().is_some_and(is_sertifikat)
}

fn jenis(e: &reqwest::Error) -> Jenis {
    if is_sertifikat(e) {
        Jenis::Sertifikat
    } else if e.is_timeout() {
        Jenis::WaktuHabis
    } else if e.is_builder() {
        Jenis::AlamatDitolak
    } else {
        Jenis::Jaringan
    }
}

/// Dibaca sepotong demi sepotong, supaya balasan raksasa berhenti di batasnya dan bukan di memori ponsel.
async fn baca_isi(mut r: Response, batas: usize) -> Result<Vec<u8>, Jenis> {
    let mut isi = Vec::new();
    while let Some(potong) = r.chunk().await.map_err(|e| jenis(&e))? {
        if isi.len() + potong.len() > batas {
            return Err(Jenis::BalasanTerlaluBesar);
        }
        isi.extend_from_slice(&potong);
    }
    Ok(isi)
}

#[async_trait]
impl Transport for HttpTransport {
    async fn kirim(&self, p: &Permintaan) -> Result<Balasan, Jenis> {
        let r = self.susun(p)?.send().await.map_err(|e| jenis(&e))?;
        let teks = |n: header::HeaderName| {
            r.headers()
                .get(n)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let waktu = teks(header::DATE).and_then(|d| DateTime::parse_from_rfc2822(&d).ok());
        Ok(Balasan {
            status: r.status().as_u16(),
            etag: teks(header::ETAG),
            waktu_server: waktu.map(|w| w.with_timezone(&Utc)),
            coba_lagi_detik: teks(header::RETRY_AFTER).and_then(|d| d.trim().parse().ok()),
            isi: baca_isi(r, p.batas_balasan).await?,
        })
    }
}

#[cfg(test)]
mod tests;

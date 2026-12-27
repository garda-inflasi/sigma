//! Version of the installed application: `GET /v1/app/version` and the gate that answers `426` to older ones.

use std::fmt;
use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::ExtensionRejection;
use axum::response::Response;
use http_core::{ApiError, ProblemCode};
use kernel::validate_safe_url;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

use crate::balasan::{Data, IdPermintaan, jawab};
use crate::ekstrak::Kueri;
use crate::klien::KlienApp;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Android,
    Ios,
}

impl Platform {
    pub fn parse(teks: &str) -> Option<Self> {
        match teks {
            "android" => Some(Self::Android),
            "ios" => Some(Self::Ios),
            _ => None,
        }
    }

    pub fn nama(self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
        }
    }
}

/// `major.minor.patch`, compared by number: `1.10.0` is newer than `1.9.0`. A build number (`+45`) is ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersiApp([u32; 3]);

impl VersiApp {
    pub fn parse(teks: &str) -> Option<Self> {
        let inti = teks.split_once('+').map_or(teks, |(v, _)| v);
        let mut hasil = [0; 3];
        let mut bagian = inti.split('.');
        for (i, slot) in hasil.iter_mut().enumerate() {
            match bagian.next() {
                Some(b) if !b.is_empty() && b.bytes().all(|c| c.is_ascii_digit()) => {
                    *slot = b.parse().ok()?
                }
                None if i > 0 => break,
                _ => return None,
            }
        }
        bagian.next().is_none().then_some(Self(hasil))
    }
}

impl fmt::Display for VersiApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

/// What one platform may run. Without a minimum nothing is blocked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersiPlatform {
    minimum: Option<VersiApp>,
    terbaru: Option<VersiApp>,
    store_url: Option<String>,
    pesan: Option<String>,
}

impl VersiPlatform {
    /// Values as written in the configuration; blank ones count as not given.
    pub fn baru(
        minimum: Option<&str>,
        terbaru: Option<&str>,
        store_url: Option<&str>,
        pesan: Option<&str>,
    ) -> Result<Self, String> {
        let isi = |v: Option<&str>| v.map(str::trim).filter(|v| !v.is_empty()).map(ToOwned::to_owned);
        let versi = |nama: &str, v: Option<&str>| {
            isi(v)
                .map(|v| VersiApp::parse(&v).ok_or_else(|| format!("{nama} bukan versi (contoh 1.4.0): {v}")))
                .transpose()
        };
        let (minimum, terbaru) = (versi("versi minimum", minimum)?, versi("versi terbaru", terbaru)?);
        if let (Some(m), Some(t)) = (minimum, terbaru)
            && m > t
        {
            return Err(format!("versi minimum {m} lebih baru daripada versi terbaru {t}"));
        }
        let store_url = isi(store_url)
            .map(|u| validate_safe_url("tautan store", &u, true).map_err(|e| e.to_string()))
            .transpose()?;
        Ok(Self {
            minimum,
            terbaru,
            store_url,
            pesan: isi(pesan),
        })
    }

    /// Someone below the minimum is blocked and gets no link; the message has to say where the new version is.
    pub fn memblokir_tanpa_tautan(&self) -> bool {
        self.minimum.is_some() && self.store_url.is_none()
    }

    fn wajib_perbarui(&self, terpasang: Option<VersiApp>) -> bool {
        matches!((self.minimum, terpasang), (Some(m), Some(v)) if v < m)
    }
}

#[derive(Debug, Clone, Default)]
pub struct KebijakanVersi {
    pub android: VersiPlatform,
    pub ios: VersiPlatform,
}

impl KebijakanVersi {
    fn untuk(&self, platform: Platform) -> &VersiPlatform {
        match platform {
            Platform::Android => &self.android,
            Platform::Ios => &self.ios,
        }
    }

    /// `426` when the installed version is below the minimum of its platform.
    pub fn periksa(&self, klien: &KlienApp) -> Result<(), Box<ApiError>> {
        let v = self.untuk(klien.platform);
        if !v.wajib_perbarui(Some(klien.versi)) {
            return Ok(());
        }
        let pesan = v
            .pesan
            .as_deref()
            .unwrap_or("Versi aplikasi ini sudah tidak didukung. Perbarui aplikasi.");
        Err(Box::new(
            ApiError::new(ProblemCode::UpgradeRequired, pesan).dengan_rincian(json!({
                "min_version": v.minimum.map(|m| m.to_string()),
                "store_url": v.store_url,
            })),
        ))
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct VersiQuery {
    /// Tanpa ini dipakai header `X-Platform`.
    platform: Option<Platform>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VersiDto {
    /// `null`: tidak ada versi yang diblokir.
    #[schema(example = "1.4.0")]
    pub min_version: Option<String>,
    /// Bila lebih baru daripada yang terpasang dan `force_update` salah: tawarkan pembaruan, jangan memblokir.
    #[schema(example = "1.6.2")]
    pub latest_version: Option<String>,
    /// Benar bila `X-App-Version` di bawah `min_version`.
    pub force_update: bool,
    /// Halaman unduh atau toko; `null` selama aplikasi dibagikan langsung. Tombol "Perbarui" disembunyikan bila `null`.
    pub store_url: Option<String>,
    /// Pesan pengelola, mis. di mana versi baru bisa diambil.
    pub pesan: Option<String>,
}

/// Versi minimum dan terbaru aplikasi
///
/// Tetap menjawab untuk aplikasi yang diblokir. Aplikasi yang mendapat 426 tidak boleh menghapus antrean luringnya.
#[utoipa::path(get, path = "/v1/app/version", tag = "Aplikasi", params(VersiQuery),
    responses((status = 200, body = Data<VersiDto>)))]
pub async fn versi_app(
    IdPermintaan(id): IdPermintaan,
    klien: Result<Extension<KlienApp>, ExtensionRejection>,
    Extension(kebijakan): Extension<Arc<KebijakanVersi>>,
    Kueri(q): Kueri<VersiQuery>,
) -> Result<Response, ApiError> {
    let klien = klien.ok().map(|Extension(k)| k);
    let platform = q.platform.or(klien.as_ref().map(|k| k.platform)).ok_or_else(|| {
        ApiError::new(ProblemCode::ValidationFailed, "platform harus android atau ios")
            .dengan_rincian(json!({ "field": "platform" }))
    })?;
    let v = kebijakan.untuk(platform);
    // The header describes the device, so it says nothing about the other platform.
    let terpasang = klien.filter(|k| k.platform == platform).map(|k| k.versi);
    let isi = VersiDto {
        min_version: v.minimum.map(|m| m.to_string()),
        latest_version: v.terbaru.map(|m| m.to_string()),
        force_update: v.wajib_perbarui(terpasang),
        store_url: v.store_url.clone(),
        pesan: v.pesan.clone(),
    };
    Ok(jawab(&id, isi))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(teks: &str) -> VersiApp {
        VersiApp::parse(teks).unwrap()
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(v("1.10.0") > v("1.9.0"));
        assert!(v("2") > v("1.99.99"));
        assert_eq!(v("1.4"), v("1.4.0+45"));
        for buruk in ["", "a", "1.", "1.x.0", "1.2.3.4", "-1", "1 .2", "99999999999"] {
            assert_eq!(VersiApp::parse(buruk), None, "{buruk}");
        }
    }

    #[test]
    fn wrong_configuration_is_refused() {
        let url = Some("https://play.google.com/store/apps/details?id=x");
        assert!(VersiPlatform::baru(Some("1.4.0"), Some("1.6.0"), url, None).is_ok());
        assert_eq!(
            VersiPlatform::baru(None, Some(" "), None, Some("")).unwrap(),
            VersiPlatform::default()
        );
        for (min, baru, url) in [
            (Some("satu"), None, url),
            (Some("2.0.0"), Some("1.9.0"), url),
            (Some("1.0.0"), None, Some("http://contoh.id")),
        ] {
            assert!(
                VersiPlatform::baru(min, baru, url, None).is_err(),
                "{min:?} {baru:?} {url:?}"
            );
        }
    }

    #[test]
    fn a_minimum_without_a_store_link_is_allowed_and_known() {
        for url in [None, Some(""), Some("  ")] {
            let v = VersiPlatform::baru(Some("1.0.0"), None, url, None).unwrap();
            assert_eq!(v.store_url, None);
            assert!(v.memblokir_tanpa_tautan() && v.wajib_perbarui(VersiApp::parse("0.9.9")));
        }
        let unduh =
            VersiPlatform::baru(Some("1.0.0"), None, Some("https://unduh.contoh.id/app"), None).unwrap();
        assert!(!unduh.memblokir_tanpa_tautan() && !VersiPlatform::default().memblokir_tanpa_tautan());
    }
}

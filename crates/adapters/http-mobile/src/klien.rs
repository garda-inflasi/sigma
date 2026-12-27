//! Headers with which the application describes itself.

use http::HeaderMap;
use http_core::{ApiError, ProblemCode};
use serde_json::json;
use uuid::Uuid;

use crate::versi::{Platform, VersiApp};

/// The device id is written by the client and easy to forge: use it for display and push tokens, never for rights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KlienApp {
    pub versi: VersiApp,
    pub platform: Platform,
    pub perangkat: Option<Uuid>,
    pub bahasa: Option<String>,
}

fn teks<'a>(h: &'a HeaderMap, nama: &str) -> Option<&'a str> {
    h.get(nama)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|v| !v.is_empty())
}

fn salah(nama: &str, pesan: &str) -> Box<ApiError> {
    Box::new(
        ApiError::new(ProblemCode::ValidationFailed, format!("header {nama} {pesan}"))
            .dengan_kode("HEADER_WAJIB")
            .dengan_rincian(json!({ "header": nama })),
    )
}

impl KlienApp {
    pub fn dari_header(h: &HeaderMap) -> Result<Self, Box<ApiError>> {
        let versi = teks(h, "x-app-version")
            .and_then(VersiApp::parse)
            .ok_or_else(|| salah("X-App-Version", "wajib berisi versi aplikasi, mis. 1.4.0"))?;
        let platform = teks(h, "x-platform")
            .and_then(Platform::parse)
            .ok_or_else(|| salah("X-Platform", "wajib berisi android atau ios"))?;
        let perangkat = match h.get("x-device-id") {
            None => None,
            Some(_) => Some(
                teks(h, "x-device-id")
                    .and_then(|v| Uuid::parse_str(v).ok())
                    .ok_or_else(|| salah("X-Device-Id", "harus UUID"))?,
            ),
        };
        let bahasa = teks(h, "accept-language").map(|v| v.chars().take(35).collect());
        Ok(Self {
            versi,
            platform,
            perangkat,
            bahasa,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(isi: &[(&'static str, &'static str)]) -> HeaderMap {
        isi.iter()
            .map(|(k, v)| {
                (
                    http::HeaderName::from_static(k),
                    http::HeaderValue::from_static(v),
                )
            })
            .collect()
    }

    #[test]
    fn version_and_platform_are_required_and_the_device_id_is_a_uuid() {
        let dasar = [("x-app-version", "1.4.0"), ("x-platform", "ios")];
        let k = KlienApp::dari_header(&header(&dasar)).unwrap();
        assert_eq!((k.platform, k.perangkat), (Platform::Ios, None));
        let id = "0190a5b2-7c1e-7000-8000-000000000001";
        let lengkap = [
            dasar[0],
            dasar[1],
            ("x-device-id", id),
            ("accept-language", "id-ID"),
        ];
        let k = KlienApp::dari_header(&header(&lengkap)).unwrap();
        assert_eq!(
            (k.perangkat.map(|p| p.to_string()), k.bahasa),
            (Some(id.into()), Some("id-ID".into()))
        );
        for buruk in [
            &dasar[..1],
            &dasar[1..],
            &[("x-app-version", "1.4.0"), ("x-platform", "web")],
            &[dasar[0], dasar[1], ("x-device-id", "hp-saya")],
        ] {
            let e = KlienApp::dari_header(&header(buruk)).unwrap_err();
            assert_eq!(e.kode.as_deref(), Some("HEADER_WAJIB"), "{buruk:?}");
        }
    }
}

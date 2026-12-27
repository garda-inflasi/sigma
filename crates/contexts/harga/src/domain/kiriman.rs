//! A price as an officer sends it, checked field by field.

use chrono::{DateTime, SubsecRound, TimeDelta, Utc};
use kernel::{ValidationError, validate_aceh_coords};
use thiserror::Error;

const HARGA_MAKS: i64 = 100_000_000;
const AKURASI_MAKS_M: f64 = 100_000.0;
/// Clocks of phones differ a little from the server.
const TOLERANSI_JAM_MENIT: i64 = 5;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GalatKiriman {
    #[error("{}", .0.violation)]
    Isian(#[from] ValidationError),
    #[error("koordinat berada di luar wilayah Aceh yang valid")]
    KoordinatDiLuarAceh,
    #[error("waktu pencatatan di masa depan")]
    WaktuMasaDepan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HargaRupiah(i32);

impl HargaRupiah {
    pub fn parse(nilai: i64) -> Result<Self, ValidationError> {
        i32::try_from(nilai)
            .ok()
            .filter(|_| (1..=HARGA_MAKS).contains(&nilai))
            .map(Self)
            .ok_or_else(|| ValidationError::new("harga", "nilai harga harus antara 1 dan 100.000.000 rupiah"))
    }

    pub fn nilai(self) -> i32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipeHarga {
    Produsen,
    Konsumen,
}

impl TipeHarga {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Produsen => "PRODUSEN",
            Self::Konsumen => "KONSUMEN",
        }
    }

    pub fn parse(teks: &str) -> Result<Self, ValidationError> {
        match teks {
            "PRODUSEN" => Ok(Self::Produsen),
            "KONSUMEN" => Ok(Self::Konsumen),
            _ => Err(ValidationError::new(
                "tipe",
                "tipe harga harus PRODUSEN atau KONSUMEN",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kualitas {
    Premium,
    Medium,
    Asalan,
}

impl Kualitas {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Premium => "PREMIUM",
            Self::Medium => "MEDIUM",
            Self::Asalan => "ASALAN",
        }
    }

    pub fn parse(teks: Option<&str>) -> Result<Self, ValidationError> {
        match teks {
            None | Some("MEDIUM") => Ok(Self::Medium),
            Some("PREMIUM") => Ok(Self::Premium),
            Some("ASALAN") => Ok(Self::Asalan),
            Some(_) => Err(ValidationError::new(
                "kualitas",
                "kualitas harus PREMIUM, MEDIUM, atau ASALAN",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SumberLokasi {
    Gps,
    Jaringan,
    /// A location the phone was told to pretend.
    Simulasi,
}

impl SumberLokasi {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Gps => "GPS",
            Self::Jaringan => "JARINGAN",
            Self::Simulasi => "SIMULASI",
        }
    }

    pub fn parse(teks: &str) -> Result<Self, ValidationError> {
        match teks {
            "GPS" => Ok(Self::Gps),
            "JARINGAN" => Ok(Self::Jaringan),
            "SIMULASI" => Ok(Self::Simulasi),
            _ => Err(ValidationError::new(
                "sumber_lokasi",
                "sumber_lokasi harus gps, jaringan, atau simulasi",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lokasi {
    pub lat: f64,
    pub lng: f64,
    pub akurasi_m: Option<f64>,
    pub sumber: Option<SumberLokasi>,
}

/// Fields as they came in, not checked yet.
#[derive(Debug, Clone, Default)]
pub struct KirimanMentah {
    pub komoditas_kode: String,
    pub pasar_id: String,
    pub tipe: String,
    pub harga: i64,
    pub kualitas: Option<String>,
    pub kode_pedagang: Option<String>,
    pub catatan: Option<String>,
    pub dicatat_pada: Option<DateTime<Utc>>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub akurasi_m: Option<f64>,
    pub sumber_lokasi: Option<String>,
    pub foto_menyusul: bool,
}

/// What makes two sends the same entry.
#[derive(Debug, Clone, PartialEq)]
pub struct IsiKiriman {
    pub komoditas_kode: String,
    pub pasar_id: String,
    pub tipe: TipeHarga,
    pub harga: HargaRupiah,
    pub dicatat_pada: DateTime<Utc>,
    pub lokasi: Option<Lokasi>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Kiriman {
    pub isi: IsiKiriman,
    pub kualitas: Kualitas,
    pub kode_pedagang: Option<String>,
    pub catatan: Option<String>,
    pub foto_menyusul: bool,
}

fn lokasi(m: &KirimanMentah) -> Result<Option<Lokasi>, GalatKiriman> {
    let (lat, lng) = match (m.lat, m.lng) {
        (Some(lat), Some(lng)) => (lat, lng),
        (None, None) => return Ok(None),
        _ => return Err(ValidationError::new("lat", "lat dan lng harus diisi bersamaan").into()),
    };
    validate_aceh_coords(lat, lng).map_err(|_| GalatKiriman::KoordinatDiLuarAceh)?;
    if m.akurasi_m.is_some_and(|a| !(0.0..=AKURASI_MAKS_M).contains(&a)) {
        return Err(ValidationError::new("akurasi_m", "akurasi_m harus antara 0 dan 100.000 meter").into());
    }
    let sumber = m.sumber_lokasi.as_deref().map(SumberLokasi::parse).transpose()?;
    Ok(Some(Lokasi {
        lat,
        lng,
        akurasi_m: m.akurasi_m,
        sumber,
    }))
}

impl Kiriman {
    pub fn parse(m: KirimanMentah, sekarang: DateTime<Utc>) -> Result<Self, GalatKiriman> {
        let harga = HargaRupiah::parse(m.harga)?;
        let tipe = TipeHarga::parse(&m.tipe)?;
        let kualitas = Kualitas::parse(m.kualitas.as_deref())?;
        let lokasi = lokasi(&m)?;
        // PostgreSQL keeps microseconds; a send that is repeated must compare equal with what was stored.
        let dicatat_pada = m.dicatat_pada.unwrap_or(sekarang).trunc_subsecs(6);
        if dicatat_pada > sekarang + TimeDelta::minutes(TOLERANSI_JAM_MENIT) {
            return Err(GalatKiriman::WaktuMasaDepan);
        }
        Ok(Self {
            isi: IsiKiriman {
                komoditas_kode: m.komoditas_kode,
                pasar_id: m.pasar_id,
                tipe,
                harga,
                dicatat_pada,
                lokasi,
            },
            kualitas,
            kode_pedagang: m.kode_pedagang,
            catatan: m.catatan,
            foto_menyusul: m.foto_menyusul,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mentah() -> KirimanMentah {
        KirimanMentah {
            tipe: "KONSUMEN".into(),
            harga: 1,
            ..KirimanMentah::default()
        }
    }

    #[test]
    fn price_bounds_are_inclusive() {
        for (nilai, sah) in [
            (0, false),
            (1, true),
            (100_000_000, true),
            (100_000_001, false),
            (i64::MAX, false),
        ] {
            assert_eq!(HargaRupiah::parse(nilai).is_ok(), sah, "{nilai}");
        }
    }

    #[test]
    fn five_minutes_ahead_is_the_limit() {
        let kini = Utc::now().trunc_subsecs(6);
        let pada = |d| {
            Kiriman::parse(
                KirimanMentah {
                    dicatat_pada: Some(kini + d),
                    ..mentah()
                },
                kini,
            )
        };
        assert!(pada(TimeDelta::minutes(5)).is_ok());
        assert_eq!(pada(TimeDelta::seconds(301)), Err(GalatKiriman::WaktuMasaDepan));
    }

    #[test]
    fn a_location_is_complete_and_in_aceh() {
        let kini = Utc::now();
        let di = |lat, lng| Kiriman::parse(KirimanMentah { lat, lng, ..mentah() }, kini);
        assert!(di(Some(5.55), Some(95.32)).is_ok_and(|k| k.isi.lokasi.is_some()));
        assert!(matches!(di(Some(5.55), None), Err(GalatKiriman::Isian(_))));
        assert_eq!(
            di(Some(-6.2), Some(106.8)),
            Err(GalatKiriman::KoordinatDiLuarAceh)
        );
        assert_eq!(
            di(Some(f64::NAN), Some(95.32)),
            Err(GalatKiriman::KoordinatDiLuarAceh)
        );
    }
}

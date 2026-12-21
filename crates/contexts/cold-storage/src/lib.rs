//! Cold storage rules: movements of stock lots and who may make them, and how warm air raises the risk of loss.

use kernel::KernelError;
use serde::{Deserialize, Serialize};

pub const IZIN_KELOLA: &str = "coldstorage.kelola";
pub const IZIN_LOGISTIK: &str = "logistik.kelola";
/// Allowed distance from the target temperature when a facility has no limits of its own.
pub const TOLERANSI_SUHU_C: f64 = 2.0;
/// Lots above this risk of loss count as high risk.
pub const AMBANG_RISIKO_TINGGI: f64 = 0.6;
/// Risk of a lot that just came in.
pub const RISIKO_AWAL: f64 = 0.05;
/// Volumes closer than this are equal.
pub const EPSILON_TON: f64 = 1e-6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum JenisTransaksi {
    Masuk,
    Keluar,
    Pindah,
}

impl JenisTransaksi {
    pub fn kode(self) -> &'static str {
        match self {
            Self::Masuk => "MASUK",
            Self::Keluar => "KELUAR",
            Self::Pindah => "PINDAH",
        }
    }

    /// Logistics staff may only move lots between facilities.
    pub fn diizinkan(self, punya: impl Fn(&str) -> bool) -> bool {
        punya(IZIN_KELOLA) || (self == Self::Pindah && punya(IZIN_LOGISTIK))
    }
}

/// How much of a lot leaves it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Volume {
    Semua,
    Ton(f64),
}

/// Volume that moves and what stays in the lot; nothing stays when practically all of it is taken.
pub fn volume_bergerak(tersedia: f64, diminta: Volume) -> Result<(f64, f64), KernelError> {
    match diminta {
        Volume::Ton(ton) if (ton - tersedia).abs() > EPSILON_TON => {
            if ton > tersedia {
                return Err(KernelError::Conflict("Volume melebihi stok lot".into()));
            }
            let ton = bulat3(ton);
            Ok((ton, bulat3(tersedia - ton)))
        }
        _ => Ok((tersedia, 0.0)),
    }
}

pub fn bulat3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Degrees outside the limits; 0 within them.
pub fn deviasi_suhu(suhu: f64, batas_min: f64, batas_maks: f64) -> f64 {
    (batas_min - suhu).max(suhu - batas_maks).max(0.0)
}

/// What a deviation adds to the risk of every lot in the facility: 0.05 per degree, 0.45 at most.
pub fn kenaikan_risiko(deviasi: f64) -> f64 {
    ((deviasi * 0.05).clamp(0.0, 0.45) * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lot_gives_no_more_than_it_has() {
        assert_eq!(volume_bergerak(10.0, Volume::Ton(2.5)).unwrap(), (2.5, 7.5));
        assert_eq!(volume_bergerak(10.0, Volume::Ton(10.000_000_1)).unwrap(), (10.0, 0.0));
        assert_eq!(volume_bergerak(3.3, Volume::Semua).unwrap(), (3.3, 0.0));
        assert!(volume_bergerak(10.0, Volume::Ton(10.1)).is_err());
    }

    #[test]
    fn logistics_staff_only_move_lots() {
        let logistik = |i: &str| i == IZIN_LOGISTIK;
        assert!(JenisTransaksi::Pindah.diizinkan(logistik));
        assert!(!JenisTransaksi::Keluar.diizinkan(logistik) && !JenisTransaksi::Masuk.diizinkan(logistik));
        assert!(JenisTransaksi::Keluar.diizinkan(|i| i == IZIN_KELOLA));
    }

    #[test]
    fn warm_air_raises_the_risk_up_to_a_limit() {
        assert_eq!(deviasi_suhu(4.0, 2.0, 6.0), 0.0);
        assert_eq!((deviasi_suhu(9.0, 2.0, 6.0), deviasi_suhu(-1.0, 2.0, 6.0)), (3.0, 3.0));
        assert_eq!((kenaikan_risiko(0.0), kenaikan_risiko(3.0), kenaikan_risiko(40.0)), (0.0, 0.15, 0.45));
    }
}

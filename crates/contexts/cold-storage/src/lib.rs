//! Pure cold-storage bounded context: anti-negative-stock ledger checks, per-transaction
//! RBAC (`logistik.kelola` restricted to `PindahStok`), and temperature risk evaluation.

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const PERM_COLDSTORAGE_MANAGE: &str = "coldstorage.kelola";
pub const PERM_LOGISTIK_MANAGE: &str = "logistik.kelola";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JenisTransaksiStok {
    Masuk,
    Keluar,
    PindahStok,
    Penyesuaian,
}

impl JenisTransaksiStok {
    /// Enforce split permission matrix:
    /// - `pindah_stok`: `coldstorage.kelola` OR `logistik.kelola`
    /// - all other movements: strictly `coldstorage.kelola`
    pub fn ensure_authorized(self, has_coldstorage: bool, has_logistik: bool) -> Result<(), KernelError> {
        let ok = match self {
            Self::PindahStok => has_coldstorage || has_logistik,
            Self::Masuk | Self::Keluar | Self::Penyesuaian => has_coldstorage,
        };
        if ok {
            Ok(())
        } else {
            Err(KernelError::Forbidden(format!(
                "izin tidak memadai untuk transaksi stok '{self:?}'"
            )))
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LotStok {
    pub id: Uuid,
    pub fasilitas_id: Uuid,
    pub komoditas_kode: String,
    pub saldo_kg: i64,
    pub kapasitas_maks_kg: i64,
}

impl LotStok {
    pub fn apply_delta(&mut self, delta_kg: i64) -> Result<(), KernelError> {
        let next = self
            .saldo_kg
            .checked_add(delta_kg)
            .ok_or_else(|| KernelError::Conflict("perhitungan stok overflow".into()))?;
        if next < 0 {
            return Err(KernelError::Conflict(
                "transaksi ditolak: saldo stok tidak boleh negatif".into(),
            ));
        }
        if next > self.kapasitas_maks_kg {
            return Err(KernelError::Conflict(
                "transaksi ditolak: kapasitas fasilitas terlampaui".into(),
            ));
        }
        self.saldo_kg = next;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RisikoSuhu {
    Aman,
    Waspada,
    Bahaya,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TelemetriSuhu {
    pub fasilitas_id: Uuid,
    pub suhu_c: f64,
    pub waktu: DateTime<Utc>,
}

pub fn evaluate_temp_risk(suhu_c: f64, min_c: f64, max_c: f64) -> RisikoSuhu {
    if !suhu_c.is_finite() {
        return RisikoSuhu::Bahaya;
    }
    if suhu_c < min_c || suhu_c > max_c {
        let dev = (suhu_c - max_c).max(min_c - suhu_c);
        if dev >= 2.0 {
            RisikoSuhu::Bahaya
        } else {
            RisikoSuhu::Waspada
        }
    } else {
        RisikoSuhu::Aman
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_guards_prevent_negative_and_overflow_and_split_permissions() {
        let mut lot = LotStok {
            id: Uuid::new_v4(),
            fasilitas_id: Uuid::new_v4(),
            komoditas_kode: "CBR-01".into(),
            saldo_kg: 100,
            kapasitas_maks_kg: 500,
        };
        assert!(lot.apply_delta(-101).is_err());
        assert!(lot.apply_delta(401).is_err());
        lot.apply_delta(-40).unwrap();
        assert_eq!(lot.saldo_kg, 60);

        // `logistik.kelola` alone may ONLY perform `PindahStok`.
        assert!(JenisTransaksiStok::PindahStok.ensure_authorized(false, true).is_ok());
        assert!(JenisTransaksiStok::Keluar.ensure_authorized(false, true).is_err());
        assert!(JenisTransaksiStok::Masuk.ensure_authorized(false, true).is_err());
        assert!(JenisTransaksiStok::Keluar.ensure_authorized(true, false).is_ok());

        assert_eq!(evaluate_temp_risk(4.0, 2.0, 6.0), RisikoSuhu::Aman);
        assert_eq!(evaluate_temp_risk(7.0, 2.0, 6.0), RisikoSuhu::Waspada);
        assert_eq!(evaluate_temp_risk(9.5, 2.0, 6.0), RisikoSuhu::Bahaya);
    }
}

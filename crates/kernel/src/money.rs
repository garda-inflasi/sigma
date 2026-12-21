//! Safe integer Rupiah value object (zero `f64` for money/price calculations).

use serde::{Deserialize, Serialize};

use crate::KernelError;

/// Maximum sane retail commodity price in IDR (Rp 100.000.000) to reject corrupted upstream rows.
pub const MAX_REASONABLE_PRICE_IDR: i64 = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Rupiah(pub i64);

impl Rupiah {
    pub fn new(amount: i64) -> Result<Self, KernelError> {
        if amount <= 0 {
            return Err(KernelError::Validation("harga harus lebih dari 0".into()));
        }
        if amount > MAX_REASONABLE_PRICE_IDR {
            return Err(KernelError::Validation(format!(
                "harga {amount} melebihi batas wajar Rp {MAX_REASONABLE_PRICE_IDR}"
            )));
        }
        Ok(Self(amount))
    }

    pub fn value(self) -> i64 {
        self.0
    }

    pub fn checked_add(self, rhs: Self) -> Option<Self> {
        self.0.checked_add(rhs.0).map(Self)
    }

    pub fn checked_sub(self, rhs: Self) -> Option<Self> {
        self.0.checked_sub(rhs.0).map(Self)
    }

    /// Parse Indonesian price strings such as `"13.200"`, `"Rp 55.000"`, or integer strings.
    /// Rejects `""`, `"-"`, non-numeric garbage, zero/negative, or values > `MAX_REASONABLE_PRICE_IDR`.
    pub fn parse_idr_str(raw: &str) -> Result<Self, KernelError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "-" {
            return Err(KernelError::Validation("nilai harga kosong".into()));
        }
        let cleaned: String = trimmed
            .trim_start_matches("Rp")
            .trim_start_matches("rp")
            .trim()
            .chars()
            .filter(|c| *c != '.' && *c != ',' && !c.is_whitespace())
            .collect();
        if cleaned.is_empty() || !cleaned.chars().all(|c| c.is_ascii_digit()) {
            return Err(KernelError::Validation(format!(
                "format harga tidak valid: '{raw}'"
            )));
        }
        let val = cleaned
            .parse::<i64>()
            .map_err(|_| KernelError::Validation(format!("angka harga overflow: '{raw}'")))?;
        Self::new(val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_indonesian_prices_and_rejects_garbage_or_outliers() {
        assert_eq!(Rupiah::parse_idr_str("13.200").unwrap().value(), 13_200);
        assert_eq!(Rupiah::parse_idr_str("Rp 55.000").unwrap().value(), 55_000);
        assert!(Rupiah::parse_idr_str("-").is_err());
        assert!(Rupiah::parse_idr_str("").is_err());
        assert!(Rupiah::parse_idr_str("abc").is_err());
        assert!(Rupiah::parse_idr_str("999.999.999").is_err());
        assert!(Rupiah::new(0).is_err());
        assert!(Rupiah::new(-100).is_err());
    }
}

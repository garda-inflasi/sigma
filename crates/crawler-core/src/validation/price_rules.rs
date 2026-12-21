//! Domain data-quality rules for food prices before Parquet persistence.

use crate::validation::normalizers::normalize_price_unit;

pub const MAX_PRICE_IDR: f64 = 10_000_000.0;
pub const MIN_RATIO_VS_REF: f64 = 0.2;
pub const MAX_RATIO_VS_REF: f64 = 5.0;

pub const REASON_NON_POSITIVE: &str = "harga_non_positif";
pub const REASON_OUT_OF_BOUNDS: &str = "harga_di_luar_batas";
pub const REASON_UNIT_MISMATCH: &str = "satuan_keliru";
pub const REASON_NOT_NUMERIC: &str = "harga_bukan_angka";

/// Return a canonical rejection reason key, or `None` when the price passes quality gates.
pub fn validate_price(
    value: f64,
    reference_price: f64,
    entry_unit: &str,
    expected_unit: &str,
) -> Option<&'static str> {
    if !value.is_finite() || value <= 0.0 {
        return Some(REASON_NON_POSITIVE);
    }
    if value > MAX_PRICE_IDR {
        return Some(REASON_OUT_OF_BOUNDS);
    }
    if !entry_unit.is_empty()
        && !expected_unit.is_empty()
        && normalize_price_unit(entry_unit) != normalize_price_unit(expected_unit)
    {
        return Some(REASON_UNIT_MISMATCH);
    }
    if reference_price > 0.0
        && !(reference_price * MIN_RATIO_VS_REF..=reference_price * MAX_RATIO_VS_REF)
            .contains(&value)
    {
        return Some(REASON_UNIT_MISMATCH);
    }
    None
}

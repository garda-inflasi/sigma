//! Pure data-quality validation rules, normalizers, and carry-forward logic.

pub mod carry_forward;
pub mod macro_rules;
pub mod normalizers;
pub mod price_rules;
pub mod weather_rules;

pub use carry_forward::{CarryForwardCandidate, build_carry_forward_points};
pub use macro_rules::{is_valid_macro_value, validate_macro_period};
pub use normalizers::{normalize_price_unit, parse_decimal};
pub use price_rules::{
    MAX_PRICE_IDR, REASON_NON_POSITIVE, REASON_NOT_NUMERIC, REASON_OUT_OF_BOUNDS,
    REASON_UNIT_MISMATCH, validate_price,
};
pub use weather_rules::{REASON_INCOMPLETE_DAY, is_valid_weather_value, weather_reject_reason};

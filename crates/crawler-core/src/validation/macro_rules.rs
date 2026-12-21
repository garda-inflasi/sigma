//! Validation gates for BPS macroeconomic indicators and period alignment.

use chrono::{Datelike, NaiveDate};

pub const REASON_FUTURE_PERIOD: &str = "periode_masa_depan";
pub const REASON_MACRO_INVALID: &str = "nilai_makro_tidak_sah";

pub fn is_valid_macro_value(value: f64) -> bool {
    value.is_finite()
}

pub fn validate_macro_period(
    period: NaiveDate,
    reference_today: Option<NaiveDate>,
) -> Option<&'static str> {
    if let Some(today) = reference_today
        && period.year() > today.year() + 1
    {
        return Some(REASON_FUTURE_PERIOD);
    }
    None
}

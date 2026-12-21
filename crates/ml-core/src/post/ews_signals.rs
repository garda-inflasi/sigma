//! Forecast-driven EWS signal builder.

use crate::domain::explain::EwsSignal;

pub fn build_price_spike_signal(
    commodity_code: &str,
    regency_code: &str,
    change_pct: f64,
    threshold_pct: f64,
) -> Option<EwsSignal> {
    if !change_pct.is_finite() || change_pct < threshold_pct {
        return None;
    }
    let severity = if change_pct >= threshold_pct * 2.0 {
        "KRITIS"
    } else {
        "WASPADA"
    };
    Some(EwsSignal {
        commodity_code: commodity_code.to_string(),
        regency_code: regency_code.to_string(),
        severity: severity.into(),
        reason: format!("proyeksi kenaikan {change_pct:.2}% >= ambang {threshold_pct:.2}%"),
    })
}

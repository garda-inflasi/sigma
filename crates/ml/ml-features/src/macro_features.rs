//! Macro indicator `asof_release` joiner preventing publication-date leakage.

use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::release_lag_days;

#[derive(Debug, Clone, PartialEq)]
pub struct MacroPoint {
    pub domain: String,
    pub indicator: String,
    pub frequency: String,
    pub period_end: NaiveDate,
    pub release_date: Option<NaiveDate>,
    pub value: f64,
}

impl MacroPoint {
    /// Effective date when this macro observation became publicly known.
    pub fn effective_release_date(&self) -> NaiveDate {
        if let Some(d) = self.release_date {
            return d;
        }
        let lag = release_lag_days(&self.frequency).unwrap_or(35);
        self.period_end + TimeDelta::days(i64::from(lag))
    }
}

/// Canonical slug matching Python `_slugify` so XAI factor grouping stays stable.
pub fn slugify(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_us = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Perform leakage-free backward as-of lookup against effective release dates.
pub fn asof_release(dates: &[NaiveDate], points: &[MacroPoint]) -> Vec<Option<f64>> {
    let mut sorted: Vec<(NaiveDate, f64)> = points
        .iter()
        .map(|p| (p.effective_release_date(), p.value))
        .collect();
    sorted.sort_by_key(|(d, _)| *d);

    dates
        .iter()
        .map(|&day| {
            let idx = sorted.partition_point(|(rel, _)| *rel <= day);
            if idx == 0 {
                None
            } else {
                Some(sorted[idx - 1].1)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asof_release_respects_conservative_monthly_lag() {
        let p = MacroPoint {
            domain: "INFLASI".into(),
            indicator: "inflasi_yoy".into(),
            frequency: "BULANAN".into(),
            period_end: NaiveDate::from_ymd_opt(2026, 4, 30).unwrap(),
            release_date: None, // -> +35 days = 2026-06-04
            value: 3.12,
        };
        let vals = asof_release(
            &[
                NaiveDate::from_ymd_opt(2026, 6, 3).unwrap(),
                NaiveDate::from_ymd_opt(2026, 6, 4).unwrap(),
            ],
            &[p],
        );
        assert_eq!(vals, vec![None, Some(3.12)]);
    }
}

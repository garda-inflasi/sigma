//! Calendar features (day-of-week & days-to-Idulfitri proximity signal).

use chrono::{Datelike, NaiveDate};

/// Approximate distance in days to the next reference Idulfitri date window.
pub fn days_to_next_idulfitri(date: NaiveDate) -> i64 {
    let refs: [(i32, u32, u32); 4] = [
        (2025, 3, 31),
        (2026, 3, 20),
        (2027, 3, 10),
        (2028, 2, 27),
    ];
    refs.iter()
        .filter_map(|&(y, m, d)| NaiveDate::from_ymd_opt(y, m, d))
        .map(|ref_date| (ref_date - date).num_days())
        .filter(|&diff| diff >= -7)
        .min()
        .unwrap_or(180)
}

pub fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun)
}

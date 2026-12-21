//! Contract time utilities: UTC hourly cycle IDs and Asia/Jakarta (WIB, UTC+7) business dates.
//!
//! Mirrors `apps/ml/src/garda_ml/data/time_utils.py` verbatim.

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeDelta, Timelike, Utc};

/// Asia/Jakarta fixed offset (`UTC+07:00`).
pub const WIB_OFFSET_SECONDS: i32 = 7 * 3600;

pub fn wib_offset() -> FixedOffset {
    FixedOffset::east_opt(WIB_OFFSET_SECONDS).expect("UTC+7 offset valid")
}

/// Truncate a UTC timestamp to the start of its hour.
pub fn hour_floor_utc(value: DateTime<Utc>) -> DateTime<Utc> {
    value
        .with_minute(0)
        .and_then(|t| t.with_second(0))
        .and_then(|t| t.with_nanosecond(0))
        .expect("hour floor valid")
}

/// Format canonical `C{YYYYMMDD}T{HH}Z` cycle identifier (idempotent per UTC hour).
pub fn build_cycle_id(cycle_timestamp: DateTime<Utc>) -> String {
    hour_floor_utc(cycle_timestamp).format("C%Y%m%dT%HZ").to_string()
}

/// Convert a UTC timestamp to its Asia/Jakarta calendar date.
pub fn to_wib_date(value: DateTime<Utc>) -> NaiveDate {
    value.with_timezone(&wib_offset()).date_naive()
}

/// Format a timestamp as `YYYY-MM-DD` in WIB (used for `crawl_date` and Hive `dt=` partitions).
pub fn wib_date_str(value: DateTime<Utc>) -> String {
    to_wib_date(value).format("%Y-%m-%d").to_string()
}

/// Represent a WIB business calendar date as midnight UTC.
pub fn to_midnight_utc(day: NaiveDate) -> DateTime<Utc> {
    day.and_time(NaiveTime::MIN).and_utc()
}

/// Return positive seconds until the next scheduled hourly cycle trigger.
pub fn seconds_until_next_cycle(now: DateTime<Utc>, offset_minutes: i64) -> f64 {
    let mut target = hour_floor_utc(now) + TimeDelta::minutes(offset_minutes);
    if target <= now {
        target += TimeDelta::hours(1);
    }
    (target - now).num_milliseconds() as f64 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn cycle_id_and_wib_date_match_python_contract() {
        let ts = Utc.with_ymd_and_hms(2026, 6, 30, 18, 42, 15).unwrap();
        assert_eq!(build_cycle_id(ts), "C20260630T18Z");
        // 18:42 UTC == 01:42 WIB next day (2026-07-01)
        assert_eq!(to_wib_date(ts), NaiveDate::from_ymd_opt(2026, 7, 1).unwrap());
        assert_eq!(wib_date_str(ts), "2026-07-01");
        assert_eq!(
            to_midnight_utc(NaiveDate::from_ymd_opt(2026, 7, 1).unwrap()),
            Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).unwrap()
        );
    }

    #[test]
    fn next_cycle_wraps_to_following_hour_when_past_offset() {
        let before = Utc.with_ymd_and_hms(2026, 6, 30, 10, 2, 0).unwrap();
        assert!((seconds_until_next_cycle(before, 5) - 180.0).abs() < 1e-6);

        let after = Utc.with_ymd_and_hms(2026, 6, 30, 10, 5, 0).unwrap();
        assert!((seconds_until_next_cycle(after, 5) - 3600.0).abs() < 1e-6);
    }
}

//! Pure dashboard bounded context (operasional + eksekutif):
//! - KPI cards from daily facts (`kpi`)
//! - filter of the operational endpoints (`saringan`)
//! - WIB (`Asia/Jakarta`, UTC+7) day & cache-key builder including `epoch`
//! - executive summary aggregator (`eksekutif`)

pub mod eksekutif;
pub mod kpi;
pub mod saringan;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};

pub use eksekutif::{EksekutifFilter, EksekutifRepo, RingkasanEksekutif};

pub const WIB_OFFSET_SECS: i32 = 7 * 3600;
pub const DASHBOARD_CACHE_TTL_SECS: u64 = 20;

/// Current calendar date in WIB (`Asia/Jakarta`, UTC+7).
pub fn today_wib(now_utc: DateTime<Utc>) -> NaiveDate {
    let wib = FixedOffset::east_opt(WIB_OFFSET_SECS).expect("valid UTC+7 offset");
    now_utc.with_timezone(&wib).date_naive()
}

/// Build deterministic distributed Redis cache key encoding `epoch`, scope/filter, and WIB date.
pub fn build_cache_key(
    endpoint: &str,
    epoch: u64,
    scope_key: &str,
    filter_key: &str,
    wib_date: NaiveDate,
) -> String {
    format!("apiv2:dash:{endpoint}:e{epoch}:{wib_date}:{scope_key}:{filter_key}")
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn cache_key_follows_the_epoch_and_the_wib_day() {
        // 2026-12-20 18:00 UTC == 2026-12-21 01:00 WIB
        let utc_late = Utc.with_ymd_and_hms(2026, 12, 20, 18, 0, 0).unwrap();
        let d = today_wib(utc_late);
        assert_eq!(d, NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());

        let k1 = build_cache_key("kpi", 3, "1171", "all", d);
        let k2 = build_cache_key("kpi", 4, "1171", "all", d);
        assert_ne!(k1, k2);
        assert!(k1.contains("2026-12-21"));
    }
}

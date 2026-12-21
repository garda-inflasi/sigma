//! Pure dashboard bounded context (operasional + eksekutif):
//! - fact-based KPI aggregation (`sum(pembilang) / sum(penyebut)`, never avg-of-percentages)
//! - WIB (`Asia/Jakarta`, UTC+7) 7-day window & cache-key builder including `epoch`
//! - two-endpoint scope check for stock movements & logistics routes (`either endpoint in scope`)
//! - executive summary aggregator (`eksekutif`)

pub mod eksekutif;

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

pub use eksekutif::{EksekutifFilter, EksekutifRepo, RingkasanEksekutif};

pub const WIB_OFFSET_SECS: i32 = 7 * 3600;
pub const DASHBOARD_CACHE_TTL_SECS: u64 = 20;

/// Current calendar date in WIB (`Asia/Jakarta`, UTC+7).
pub fn today_wib(now_utc: DateTime<Utc>) -> NaiveDate {
    let wib = FixedOffset::east_opt(WIB_OFFSET_SECS).expect("valid UTC+7 offset");
    now_utc.with_timezone(&wib).date_naive()
}

/// One fact row from `mv_kpi_operasional` (numerator & denominator stored separately).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KpiFact {
    pub pembilang: u64,
    pub penyebut: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KpiAggregated {
    pub pembilang: u64,
    pub penyebut: u64,
    pub persen: f64,
}

/// Aggregate KPI facts safely using `sum(pembilang) / sum(penyebut) * 100`.
/// Never averages individual percentages; safe against division by zero.
pub fn aggregate_kpi(facts: &[KpiFact]) -> KpiAggregated {
    let (num, den) = facts.iter().fold((0u64, 0u64), |(n, d), f| {
        (n.saturating_add(f.pembilang), d.saturating_add(f.penyebut))
    });
    let persen = if den == 0 {
        0.0
    } else {
        ((num as f64 / den as f64) * 10000.0).round() / 100.0
    };
    KpiAggregated {
        pembilang: num,
        penyebut: den,
        persen,
    }
}

/// Scope check for rows with two region endpoints (stock transfers / logistics routes):
/// visible if **either** origin or destination falls in the caller's allowed regions.
pub fn route_in_scope(
    semua_wilayah: bool,
    allowed_regions: &[String],
    asal: &str,
    tujuan: &str,
) -> bool {
    semua_wilayah
        || allowed_regions
            .iter()
            .any(|w| w == asal || w == tujuan)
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

/// Marker documenting endpoints that MUST run inside `REPEATABLE READ READ ONLY`.
pub fn requires_repeatable_read(endpoint: &str) -> bool {
    matches!(endpoint, "stok" | "logistik")
}

pub trait DashboardReadRepo: Send + Sync {
    fn kpi_facts(&self) -> Result<Vec<KpiFact>, KernelError>;
}

pub trait DashboardCache: Send + Sync {
    fn get_raw(&self, key: &str) -> Option<Vec<u8>>;
    fn set_raw(&self, key: &str, payload: Vec<u8>, ttl_secs: u64);
    fn current_epoch(&self) -> u64;
}

pub trait RefresherPort: Send + Sync {
    fn bump_epoch_and_refresh(&self, reason: &str) -> u64;
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;

    #[test]
    fn kpi_aggregation_uses_sum_ratio_not_average_of_percentages() {
        // 1/10 (10%) and 90/90 (100%) -> avg-of-pct = 55%, TRUE ratio = 91/100 = 91.0%!
        let agg = aggregate_kpi(&[
            KpiFact { pembilang: 1, penyebut: 10 },
            KpiFact { pembilang: 90, penyebut: 90 },
        ]);
        assert_eq!(agg.pembilang, 91);
        assert_eq!(agg.penyebut, 100);
        assert!((agg.persen - 91.0).abs() < f64::EPSILON);
        assert_eq!(aggregate_kpi(&[]).persen, 0.0);
    }

    #[test]
    fn wib_date_cache_key_two_endpoint_scope_and_isolation_checks() {
        // 2026-12-20 18:00 UTC == 2026-12-21 01:00 WIB
        let utc_late = Utc.with_ymd_and_hms(2026, 12, 20, 18, 0, 0).unwrap();
        let d = today_wib(utc_late);
        assert_eq!(d, NaiveDate::from_ymd_opt(2026, 12, 21).unwrap());

        let k1 = build_cache_key("kpi", 3, "1171", "all", d);
        let k2 = build_cache_key("kpi", 4, "1171", "all", d);
        assert_ne!(k1, k2);
        assert!(k1.contains("2026-12-21"));

        let allowed = vec!["1171".to_string()];
        assert!(route_in_scope(false, &allowed, "1171", "1174"));
        assert!(route_in_scope(false, &allowed, "1174", "1171"));
        assert!(!route_in_scope(false, &allowed, "1101", "1102"));

        assert!(requires_repeatable_read("stok"));
        assert!(requires_repeatable_read("logistik"));
        assert!(!requires_repeatable_read("kpi"));
    }
}

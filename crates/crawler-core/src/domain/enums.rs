//! Domain enums and canonical contract constants matching `public.crawl_runs` & `apps/ml`.

use serde::{Deserialize, Serialize};

/// Prefix recognized by retry-failed filters and UI diagnostics to skip intentional guards.
pub const SKIPPED_MESSAGE_PREFIX: &str = "DILEWATI: ";

/// Availability state of a crawled series or dataset run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceStatus {
    Fresh,
    StaleCarriedForward,
    Error,
    Skipped,
}

impl SourceStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "FRESH",
            Self::StaleCarriedForward => "STALE_CARRIED_FORWARD",
            Self::Error => "ERROR",
            Self::Skipped => "SKIPPED",
        }
    }

    /// Map status to the exact `public.crawl_runs.status` CHECK constraint values.
    pub const fn as_pg_crawl_run_status(self) -> &'static str {
        match self {
            Self::Fresh => "FRESH",
            Self::StaleCarriedForward => "STALE_CARRIED_FORWARD",
            Self::Error | Self::Skipped => "ERROR",
        }
    }
}

/// Execution trigger recorded in `public.crawl_runs.pemicu`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TriggerType {
    #[serde(rename = "JADWAL")]
    Scheduled,
    #[serde(rename = "MANUAL")]
    Manual,
    #[serde(rename = "BACKFILL")]
    Backfill,
}

impl TriggerType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "JADWAL",
            Self::Manual => "MANUAL",
            Self::Backfill => "BACKFILL",
        }
    }
}

/// Time-series observation cadence stored in raw Parquet rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Frequency {
    #[serde(rename = "HARIAN")]
    Daily,
    #[serde(rename = "BULANAN")]
    Monthly,
    #[serde(rename = "TRIWULAN")]
    Quarterly,
    #[serde(rename = "TAHUNAN")]
    Annual,
}

impl Frequency {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "HARIAN",
            Self::Monthly => "BULANAN",
            Self::Quarterly => "TRIWULAN",
            Self::Annual => "TAHUNAN",
        }
    }
}

/// Canonical validation hierarchy for internal field entries (higher takes precedence).
pub fn validation_status_weight(status: &str) -> u8 {
    match status {
        "DIAJUKAN" => 1,
        "DIVALIDASI" => 2,
        "DIPUBLIKASI" => 3,
        _ => 0,
    }
}

/// Canonical source execution ordering used by scheduler & retry-failed.
pub const DAILY_SOURCE_ORDER: &[&str] = &[
    "PIHPS",
    "BMKG",
    "OPEN_METEO",
    "BPS_TABLES",
    "DJPK",
    "SP2KP",
    "BAPANAS",
];

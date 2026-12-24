//! Domain enums and canonical contract constants matching `public.crawl_runs` & `apps/ml`.

use serde::{Deserialize, Serialize};

/// Prefix recognized by retry-failed filters and UI diagnostics to skip intentional guards.
pub const SKIPPED_MESSAGE_PREFIX: &str = "DILEWATI: ";

/// Code in the message of a dataset whose endpoint asks for a CAPTCHA. It is reported, never solved.
pub const BLOCKED_CAPTCHA: &str = "BLOCKED_CAPTCHA";

/// Availability state of a crawled series or dataset run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SourceStatus {
    Fresh,
    StaleCarriedForward,
    Error,
    /// Intentionally not fetched (robots.txt, anti-bot challenge, missing API key).
    Skipped,
    /// Fetched, but the upstream payload is identical to one already stored.
    SkippedDuplicate,
}

impl SourceStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "FRESH",
            Self::StaleCarriedForward => "STALE_CARRIED_FORWARD",
            Self::Error => "ERROR",
            Self::Skipped => "SKIPPED",
            Self::SkippedDuplicate => "SKIPPED_DUPLICATE",
        }
    }

    /// Map status to the exact `public.crawl_runs.status` CHECK constraint values (migration 000138).
    pub const fn as_pg_crawl_run_status(self) -> &'static str {
        self.as_str()
    }

    /// Short label for progress logs; a deliberate skip must never read as an error.
    pub const fn log_label(self) -> &'static str {
        match self {
            Self::Skipped => "SKIP",
            other => other.as_str(),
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
    "BPS",
    "BPS_TABLES",
    "DJPK",
    "SP2KP",
    "BAPANAS",
];

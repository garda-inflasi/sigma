//! All 9 data source adapters & registry (`PIHPS`, `BMKG`, `OPEN_METEO`, `BPS`, `BPS_TABLES`,
//! `DJPK`, `BAPANAS`, `SP2KP`, `LAPANGAN` field sync).

pub mod bapanas;
pub mod bmkg;
pub mod bps;
pub mod bps_html_table;
pub mod bps_tables;
pub mod djpk;
pub mod field_entries;
pub mod open_meteo;
pub mod pihps;
pub mod registry;
pub mod sp2kp;

pub use registry::{DEFAULT_ACTIVE_SOURCES, active_sources, create_adapter, first_published_day, supports_backfill};

use chrono::NaiveDate;

/// Split `[start, end]` inclusive into bounded chunks of at most `max_days` days.
pub fn split_date_chunks(
    start: NaiveDate,
    end: NaiveDate,
    max_days: i64,
) -> Vec<(NaiveDate, NaiveDate)> {
    let mut chunks = Vec::new();
    let step = max_days.max(1);
    let mut cursor = start;
    while cursor <= end {
        let candidate = cursor + chrono::Duration::days(step - 1);
        let chunk_end = candidate.min(end);
        chunks.push((cursor, chunk_end));
        if chunk_end == end {
            break;
        }
        cursor = chunk_end + chrono::Duration::days(1);
    }
    chunks
}

/// Simple URL-safe query string builder for metadata `source_url` logging.
pub fn format_query_url(base: &str, params: &[(&str, String)]) -> String {
    if params.is_empty() {
        return base.to_string();
    }
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in params {
        serializer.append_pair(k, v);
    }
    format!("{base}?{}", serializer.finish())
}

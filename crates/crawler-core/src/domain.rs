//! Pure domain types, enums, error hierarchy, and outbound/adapter ports.

pub mod entities;
pub mod enums;
pub mod errors;
pub mod ports;

pub use entities::{
    CrawlRunRecord, DataPoint, DatasetDefinition, FetchOutcome, FieldEntryRow, FieldSyncOutcome,
    ParquetWriteResult, RawCapture, RunSummary, TimeSeriesSpec,
};
pub use enums::{
    BLOCKED_CAPTCHA, DAILY_SOURCE_ORDER, Frequency, SKIPPED_MESSAGE_PREFIX, SourceStatus, TriggerType,
    validation_status_weight,
};
pub use errors::CrawlerError;
pub use ports::{HttpSession, HttpTransport, SourceAdapter};

//! Pure cross-context kernel contracts (zero HTTP, SQL, Redis, or object-store dependencies).

pub mod audit;
pub mod auth;
pub mod cache;
pub mod clock;
pub mod error;
pub mod id;
pub mod identity;
pub mod inflasi;
pub mod lock;
pub mod money;
pub mod pagination;
pub mod pii;
pub mod repo;
pub mod secret;
pub mod storage_env;
pub mod validation;
pub mod waktu;

pub use audit::{AuditAppender, AuditEvent};
pub use auth::{ImpersonatedBy, ImpersonationClaim, Principal, TokenClaims};
pub use cache::{CacheEpochPort, DASHBOARD_EPOCH_KEY, NoopCacheEpoch, SPASIAL_EPOCH_KEY};
pub use clock::{Clock, FixedClock, SystemClock};
pub use error::{KernelError, ValidationError};
pub use id::{Id, JenisId, NilaiId};
pub use identity::{ActorContext, CakupanPeran};
pub use lock::{
    CANONICAL_JOB_LOCK_PREFIX, LockKey, canonical_job_lock_string, is_job_owned_by,
    job_owner_env_key, validate_pool_budget,
};
pub use money::{MAX_REASONABLE_PRICE_IDR, Rupiah};
pub use pagination::{Page, Pagination, decode_cursor, encode_cursor};
pub use pii::{mask_email, mask_ip_partial, mask_nik, mask_phone, mask_token_hint};
pub use repo::RepoError;
pub use secret::SecretString;
pub use storage_env::{DeployEnv, S3Env, split_bucket};
pub use validation::{
    MAX_BULK_ITEMS, MAX_CSV_IMPORT_BYTES, MAX_CSV_IMPORT_ROWS, has_csv_formula_prefix, is_safe_request_id,
    is_unsafe_unicode_format_char, normalize_multiline, normalize_single_line, parse_decimal_text,
    reject_markup_or_script, reject_unsafe_chars, sanitize_csv_cell, validate_aceh_coords,
    validate_bounded_int, validate_code, validate_date_range, validate_email, validate_enum,
    validate_iso_date, validate_komoditas_kode, validate_month, validate_name, validate_org,
    validate_phone_e164, validate_positive_f64, validate_price_idr, validate_safe_url, validate_uuid,
    validate_wilayah_kode,
};

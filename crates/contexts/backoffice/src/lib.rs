//! Pure backoffice bounded context: RBAC catalog, last-holder invariant, CSV safety, and
//! `garda-audit-v1` chained SHA-256 verification (byte-for-byte compatible with Go).

pub mod audit;
pub mod perubahan;
pub mod pii_csv;
pub mod rbac;

pub use audit::{
    AUDIT_CHAIN_VERSION, AuditIssue, AuditIssueKind, AuditLogRow, AuditVerifier,
    MAX_ISSUES_RECORDED, SegmenArsip, compute_hash,
};
pub use pii_csv::sanitize_csv_cell;
pub use rbac::{
    ALL_PERMISSIONS, CatalogMismatch, DirectPermission, MANAGE_USERS_PERMISSION,
    ensure_not_last_user_manager, verify_catalog,
};

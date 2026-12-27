//! Accounts, sign-in and sessions. Pure: no HTTP, SQL, Redis or cryptography.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod application;
pub mod domain;
pub mod impersonation;
pub mod policy;

pub use impersonation::{
    DEFAULT_MAX_IMPERSONATION_SECS, DenyImpersonationGuard, ImpersonationGuard, ImpersonationPolicy,
    ImpersonationSession, validate_start_impersonation,
};
pub use policy::{
    MAX_BCRYPT_BYTES, MFA_ALLOWLIST_PATHS, PASSWORD_CHANGE_ALLOWLIST_PATHS, is_allowed_during_mfa_setup,
    is_allowed_during_password_change, is_forbidden_during_impersonation, validate_password_policy,
};

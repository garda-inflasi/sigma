//! Pure identity & authentication bounded context (zero HTTP, SQL, Redis, or crypto I/O).

pub mod domain;
pub mod impersonation;
pub mod policy;
pub mod ports;
pub mod session;

pub use domain::{
    AuthOutcome, LoginLockoutState, RefreshTokenRecord, SessionRecord, UserAccount,
};
pub use impersonation::{
    DEFAULT_MAX_IMPERSONATION_SECS, DenyImpersonationGuard, ImpersonationGuard,
    ImpersonationPolicy, ImpersonationSession, validate_start_impersonation,
};
pub use policy::{
    MAX_BCRYPT_BYTES, MAX_LOGIN_FAILURES, LOCKOUT_DURATION_SECS, MFA_ALLOWLIST_PATHS,
    PASSWORD_CHANGE_ALLOWLIST_PATHS, is_allowed_during_mfa_setup, is_forbidden_during_impersonation,
    is_allowed_during_password_change, normalize_phone_e164, validate_password_policy,
};
pub use ports::{
    AuthRepo, EmailSender, GeoIpLookup, OidcClient, PasswordHasher, RevocationStore, SecretCipher,
    SessionRepo, TokenIssuer, TotpVerifier,
};
pub use session::{RefreshRotationOutcome, rotate_refresh_token};

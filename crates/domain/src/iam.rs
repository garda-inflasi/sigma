//! IAM bounded context (#01 Auth/SSO, #02 Pengguna/RBAC, #03 Audit, #19 Profil, #20 Impersonasi).
//! STRICT ISOLATION: zero `axum`, zero `sqlx`, zero `redis`.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::auth::{normalize_email, validate_password_strength};
pub use domain::impersonation::{DenyImpersonationGuard, ImpersonationDecision, ImpersonationGuard};
pub use domain::profile::validate_e164_phone;
pub use domain::rbac::{CakupanPeran, LAST_HOLDER_PERM, ensure_last_holder_guard};
pub use ports::{
    AuditQueryRepo, AuthRepo, EmailSender, GeoIpLookup, OidcClient, PasswordHasher,
    RevocationStore, SecretCipher, SessionRepo, TokenIssuer, TotpVerifier,
};
pub use service::audit::AuditService;
pub use service::auth::AuthService;
pub use service::impersonation::ImpersonationService;
pub use service::profile::ProfileService;
pub use service::rbac::RbacService;

//! Impersonation policy, anti-chaining guard, and fail-closed `ImpersonationGuard` trait
//! matching Go `apps/api/pkg/token/impersonation.go`.

use chrono::{DateTime, Utc};
use kernel::{ImpersonationClaim, KernelError, TokenClaims};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_MAX_IMPERSONATION_SECS: u64 = 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpersonationPolicy {
    pub aktif: bool,
    pub max_ttl_secs: u64,
    pub wajib_alasan: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpersonationSession {
    pub id: Uuid,
    pub actor_id: Uuid,
    pub target_id: Uuid,
    pub alasan: String,
    pub expires_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
}

impl ImpersonationSession {
    pub fn is_active(&self, now: DateTime<Utc>) -> bool {
        self.ended_at.is_none() && self.expires_at > now
    }
}

/// Prevent chained impersonation (`imp != None` MUST be rejected with 403),
/// disabled policy, empty justification, and TTL exceeding policy max.
pub fn validate_start_impersonation(
    caller_claims: &TokenClaims,
    policy: &ImpersonationPolicy,
    reason: &str,
    requested_ttl_secs: u64,
) -> Result<(), KernelError> {
    if caller_claims.imp.is_some() {
        return Err(KernelError::Forbidden(
            "impersonasi berantai dilarang: akhiri sesi impersonasi saat ini terlebih dahulu".into(),
        ));
    }
    if !policy.aktif {
        return Err(KernelError::Forbidden(
            "kebijakan impersonasi sedang dinonaktifkan".into(),
        ));
    }
    if policy.wajib_alasan && reason.trim().is_empty() {
        return Err(KernelError::Validation("alasan impersonasi wajib diisi".into()));
    }
    if requested_ttl_secs == 0 || requested_ttl_secs > policy.max_ttl_secs {
        return Err(KernelError::Validation(format!(
            "durasi impersonasi harus 1..={} detik",
            policy.max_ttl_secs
        )));
    }
    Ok(())
}

/// Fail-closed guard for L7 auth middleware: if no guard is wired, any token carrying `imp`
/// MUST be rejected (`401 Unauthorized`).
pub trait ImpersonationGuard: Send + Sync {
    fn validate_claim(&self, imp: &ImpersonationClaim, now: DateTime<Utc>) -> Result<(), KernelError>;
}

#[derive(Debug, Default)]
pub struct DenyImpersonationGuard;

impl ImpersonationGuard for DenyImpersonationGuard {
    fn validate_claim(
        &self,
        _imp: &ImpersonationClaim,
        _now: DateTime<Utc>,
    ) -> Result<(), KernelError> {
        Err(KernelError::Unauthorized(
            "token impersonasi ditolak: ImpersonationGuard tidak aktif (fail-closed)".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::ImpersonatedBy;

    fn base_claims(imp: Option<ImpersonationClaim>) -> TokenClaims {
        TokenClaims {
            user_id: "u-actor".into(),
            role: "ADMIN_SISTEM".into(),
            permissions: vec!["impersonasi.kelola".into()],
            wajib_ganti_password: false,
            wajib_setup_mfa: false,
            sid: Some("s-1".into()),
            metode_login: None,
            name: None,
            email: None,
            org: None,
            kab: None,
            imp,
            iss: "garda-auth".into(),
            aud: vec!["garda-api".into()],
            exp: Utc::now().timestamp() + 900,
            iat: None,
            jti: None,
        }
    }

    #[test]
    fn blocks_chained_impersonation_bad_ttl_and_default_denies_imp_claims() {
        let policy = ImpersonationPolicy {
            aktif: true,
            max_ttl_secs: 1800,
            wajib_alasan: true,
        };
        let imp = ImpersonationClaim {
            id: "imp-1".into(),
            by: ImpersonatedBy {
                user_id: "u-root".into(),
                name: "Root Admin".into(),
                email: "root@gardainflasi.id".into(),
                role: "ADMIN_SISTEM".into(),
            },
            started_at: Utc::now().timestamp(),
        };
        assert!(imp.is_valid());
        let bad = ImpersonationClaim {
            id: "  ".into(),
            by: ImpersonatedBy {
                user_id: "u-root".into(),
                name: String::new(),
                email: String::new(),
                role: String::new(),
            },
            started_at: 0,
        };
        assert!(!bad.is_valid());

        assert!(validate_start_impersonation(&base_claims(Some(imp.clone())), &policy, "debug", 300).is_err());
        assert!(validate_start_impersonation(&base_claims(None), &policy, "", 300).is_err());
        assert!(validate_start_impersonation(&base_claims(None), &policy, "debug", 9999).is_err());
        assert!(validate_start_impersonation(&base_claims(None), &policy, "investigasi tiket", 300).is_ok());

        assert!(DenyImpersonationGuard.validate_claim(&imp, Utc::now()).is_err());
    }
}

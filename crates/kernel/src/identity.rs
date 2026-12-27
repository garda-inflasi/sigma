//! Cross-context actor identity & fail-closed row-scope contracts.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use crate::auth::{ImpersonatedBy, ImpersonationClaim, Principal};

/// Request-scoped actor metadata passed explicitly into domain services and transactional audit logs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActorContext {
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub request_id: Option<String>,
    pub client_ip: Option<String>,
    pub impersonation: Option<ImpersonationClaim>,
}

impl ActorContext {
    pub fn from_principal(
        p: &Principal,
        request_id: Option<String>,
        client_ip: Option<String>,
    ) -> Self {
        Self {
            user_id: p.user_id.clone(),
            role: p.role.clone(),
            permissions: p.permissions.clone(),
            request_id,
            client_ip,
            impersonation: p.impersonation.clone(),
        }
    }

    pub fn has_permission(&self, code: &str) -> bool {
        self.permissions.iter().any(|perm| perm == code)
    }
}

/// Fail-closed row-level scope loaded live from PostgreSQL per request.
///
/// Unknown roles or coordinators without `kabupaten_kode` MUST restrict access to `OwnOnly`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CakupanPeran {
    All,
    Kabupaten(String),
    OwnOnly(String),
}

const PERAN_SELURUH_PROVINSI: &[&str] = &[
    "STRATEGIS_FMIPA",
    "STRATEGIS_BI",
    "STRATEGIS_BPS",
    "STRATEGIS_DJPB",
    "MANAJER_PROGRAM",
    "MANAJER_DATA",
    "MANAJER_KEBIJAKAN",
    "MANAJER_PEMBIAYAAN",
    "MANAJER_RISIKO",
    "MANAJER_MUTU",
    "ADMIN_SISTEM",
];

impl CakupanPeran {
    /// Scope of a role. An unknown role, or a coordinator without a regency, sees only their own rows.
    pub fn dari_peran(peran: &str, kabupaten_kode: Option<String>, id: Uuid) -> Self {
        let kabupaten = kabupaten_kode.filter(|k| !k.trim().is_empty());
        match (peran, kabupaten) {
            ("OPS_KOORDINATOR" | "OPS_AGREGATOR", Some(kode)) => Self::Kabupaten(kode),
            (p, _) if PERAN_SELURUH_PROVINSI.contains(&p) => Self::All,
            _ => Self::OwnOnly(id.to_string()),
        }
    }

    pub fn allows_kabupaten(&self, kab: &str) -> bool {
        match self {
            Self::All => true,
            Self::Kabupaten(allowed) => allowed == kab,
            Self::OwnOnly(_) => false,
        }
    }

    pub fn allows_owner(&self, owner_id: &str) -> bool {
        match self {
            Self::All => true,
            Self::Kabupaten(_) => true,
            Self::OwnOnly(uid) => uid == owner_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cakupan_fail_closed_behavior() {
        assert!(CakupanPeran::All.allows_kabupaten("1171"));
        assert!(CakupanPeran::Kabupaten("1171".into()).allows_kabupaten("1171"));
        assert!(!CakupanPeran::Kabupaten("1171".into()).allows_kabupaten("1174"));
        assert!(!CakupanPeran::OwnOnly("u1".into()).allows_kabupaten("1171"));
        assert!(CakupanPeran::OwnOnly("u1".into()).allows_owner("u1"));
        assert!(!CakupanPeran::OwnOnly("u1".into()).allows_owner("u2"));
    }
}

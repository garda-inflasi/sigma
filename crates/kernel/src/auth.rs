//! Authentication principal & JWT claim contracts compatible with Go `pkg/token/token.go`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Original authenticated actor inside an impersonation JWT claim (`imp.by`).
/// Matches Go `apps/api/pkg/token/impersonation.go` `ImpersonatedBy` verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpersonatedBy {
    pub user_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub role: String,
}

/// Impersonation sub-claim (`imp`) matching Go `apps/api/pkg/token/impersonation.go` verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpersonationClaim {
    pub id: String,
    pub by: ImpersonatedBy,
    #[serde(default)]
    pub started_at: i64,
}

impl ImpersonationClaim {
    /// Mirrors Go `ValidImpersonationClaim`: malformed claims must NEVER be treated as non-impersonated.
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty() && !self.by.user_id.trim().is_empty()
    }
}

/// JWT claims matching Go `apps/api/pkg/token/token.go` verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenClaims {
    pub user_id: String,
    pub role: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wajib_ganti_password: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wajib_setup_mfa: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metode_login: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kab: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imp: Option<ImpersonationClaim>,
    pub iss: String,
    pub aud: Vec<String>,
    pub exp: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iat: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jti: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Authenticated principal attached to request extensions after L7 verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub session_id: Option<String>,
    pub password_change_required: bool,
    pub mfa_setup_required: bool,
    pub impersonation: Option<ImpersonationClaim>,
    pub authenticated_at: DateTime<Utc>,
}

impl Principal {
    pub fn has_permission(&self, code: &str) -> bool {
        self.permissions.iter().any(|p| p == code)
    }

    pub fn has_any_permission(&self, codes: &[&str]) -> bool {
        codes.iter().any(|c| self.has_permission(c))
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.role == role
    }
}

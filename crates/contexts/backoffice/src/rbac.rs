//! Canonical RBAC permission catalog matching `packages/contracts/permissions.json` (39 permissions)
//! and separation-of-duties / last-holder invariants.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MANAGE_USERS_PERMISSION: &str = "pengguna.kelola";
pub const AUDIT_READ_PERMISSION: &str = "audit.lihat";

/// Exact 39 permission codes mirrored from `packages/contracts/permissions.json`.
pub const ALL_PERMISSIONS: &[&str] = &[
    "audit.lihat",
    "brief.lihat",
    "brief.setujui",
    "brief.susun",
    "coldstorage.kelola",
    "coldstorage.lihat",
    "dashboard.eksekutif",
    "dashboard.operasional",
    "ews.akui",
    "ews.atur_ambang",
    "ews.eskalasi",
    "ews.lihat",
    "fiskal.lihat",
    "harga.ekspor",
    "harga.input",
    "harga.lihat",
    "harga.publikasi",
    "harga.validasi",
    "impersonasi.kelola",
    "intervensi.kelola",
    "intervensi.lihat",
    "intervensi.setujui",
    "intervensi.setujui_fiskal",
    "kalender.kelola",
    "kalender.lihat",
    "kalender.setujui",
    "kpi.lihat",
    "logistik.kelola",
    "master.ajukan",
    "master.lihat",
    "master.setujui",
    "model.kelola",
    "pengguna.kelola",
    "prediksi.lihat",
    "spasial.lihat",
    "sumber.kelola",
    "sumber.lihat",
    "tugas.kelola",
    "tugas.lihat_sendiri",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogMismatch {
    pub missing_in_target: Vec<String>,
    pub extra_in_target: Vec<String>,
}

impl CatalogMismatch {
    pub fn is_clean(&self) -> bool {
        self.missing_in_target.is_empty() && self.extra_in_target.is_empty()
    }
}

/// Compare code catalog against an external source (`permissions.json` or PostgreSQL `permissions` table).
pub fn verify_catalog<S: AsRef<str>>(external_codes: &[S]) -> Result<(), CatalogMismatch> {
    let expected: BTreeSet<&str> = ALL_PERMISSIONS.iter().copied().collect();
    let actual: BTreeSet<&str> = external_codes.iter().map(|s| s.as_ref()).collect();

    let missing_in_target: Vec<String> = expected
        .difference(&actual)
        .map(|s| (*s).to_string())
        .collect();
    let extra_in_target: Vec<String> = actual
        .difference(&expected)
        .map(|s| (*s).to_string())
        .collect();

    let diff = CatalogMismatch {
        missing_in_target,
        extra_in_target,
    };
    if diff.is_clean() {
        Ok(())
    } else {
        Err(diff)
    }
}

/// Guard ensuring at least one active user retains `pengguna.kelola`.
pub fn ensure_not_last_user_manager(remaining_holders: usize) -> Result<(), KernelError> {
    if remaining_holders == 0 {
        return Err(KernelError::Conflict(
            "tidak dapat menghapus pemegang aktif terakhir izin pengguna.kelola".into(),
        ));
    }
    Ok(())
}

/// Direct permission grant assigned to a specific user with optional expiry and justification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirectPermission {
    pub user_id: Uuid,
    pub permission: String,
    pub reason: String,
    pub granted_by: Uuid,
    pub expires_at: Option<DateTime<Utc>>,
}

impl DirectPermission {
    pub fn is_effective(&self, now: DateTime<Utc>) -> bool {
        self.expires_at.is_none_or(|exp| exp > now)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    #[test]
    fn catalog_matches_all_36_permissions_and_detects_drift() {
        assert_eq!(ALL_PERMISSIONS.len(), 39);
        assert!(verify_catalog(ALL_PERMISSIONS).is_ok());

        let mut drifted: Vec<&str> = ALL_PERMISSIONS[1..].to_vec();
        drifted.push("phantom.izin");
        let err = verify_catalog(&drifted).unwrap_err();
        assert_eq!(err.missing_in_target, vec!["audit.lihat"]);
        assert_eq!(err.extra_in_target, vec!["phantom.izin"]);
    }

    #[test]
    fn last_holder_guard_and_direct_permission_expiry() {
        assert!(ensure_not_last_user_manager(0).is_err());
        assert!(ensure_not_last_user_manager(1).is_ok());

        let now = Utc::now();
        let active = DirectPermission {
            user_id: Uuid::new_v4(),
            permission: "audit.lihat".into(),
            reason: "investigasi".into(),
            granted_by: Uuid::new_v4(),
            expires_at: Some(now + Duration::hours(1)),
        };
        assert!(active.is_effective(now));

        let expired = DirectPermission {
            expires_at: Some(now - Duration::seconds(1)),
            ..active
        };
        assert!(!expired.is_effective(now));
    }
}

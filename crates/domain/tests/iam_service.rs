//! Pure unit tests for `domain::iam` (RBAC last-holder guard, E.164 phone, password policy,
//! fail-closed `DenyImpersonationGuard`).
#![allow(clippy::expect_used)]

use std::sync::Arc;

use domain::iam::{
    DenyImpersonationGuard, ImpersonationService, ProfileService, RbacService, normalize_email,
};
use kernel::KernelError;
use uuid::Uuid;

#[tokio::test]
async fn iam_guards_rbac_profile_and_impersonation_fail_closed() {
    assert_eq!(
        normalize_email("  Admin@GardaInflasi.ID ").expect("ok"),
        "admin@gardainflasi.id"
    );
    assert!(matches!(
        normalize_email("not-an-email"),
        Err(KernelError::Validation(_))
    ));

    let rbac = RbacService;
    assert!(matches!(
        rbac.validate_permission_update(true, 0),
        Err(KernelError::Conflict(_))
    ));
    assert!(rbac.validate_permission_update(true, 1).is_ok());

    let profile = ProfileService;
    assert_eq!(
        profile.validate_phone("+6281234567890").expect("ok"),
        "+6281234567890"
    );
    assert!(matches!(
        profile.validate_phone("08123"),
        Err(KernelError::Validation(_))
    ));
    assert!(profile.validate_new_password("GardaInflasi2026").is_ok());
    assert!(matches!(
        profile.validate_new_password("weak"),
        Err(KernelError::Validation(_))
    ));

    let imp = ImpersonationService::new(Arc::new(DenyImpersonationGuard));
    let err = imp
        .authorize(Uuid::new_v4(), Uuid::new_v4(), Some(Uuid::new_v4()))
        .await;
    assert!(matches!(err, Err(KernelError::Forbidden(_))));
}

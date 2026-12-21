//! Concrete `RbacService` enforcing last-holder guard on `pengguna.kelola`.

use kernel::KernelError;

use super::super::domain::rbac::ensure_last_holder_guard;

#[derive(Debug, Default, Clone, Copy)]
pub struct RbacService;

impl RbacService {
    pub fn validate_permission_update(
        &self,
        removing_pengguna_kelola: bool,
        remaining_other_holders: i64,
    ) -> Result<(), KernelError> {
        ensure_last_holder_guard(removing_pengguna_kelola, remaining_other_holders)
    }
}

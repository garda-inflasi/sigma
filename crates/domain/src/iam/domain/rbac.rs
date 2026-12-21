//! RBAC invariants: fail-closed `CakupanPeran` & last-holder guard for `pengguna.kelola`.

pub use kernel::CakupanPeran;
use kernel::KernelError;

pub const LAST_HOLDER_PERM: &str = "pengguna.kelola";

/// Prevent revoking `pengguna.kelola` from the last active holder in the system.
pub fn ensure_last_holder_guard(
    removing_pengguna_kelola: bool,
    remaining_other_holders: i64,
) -> Result<(), KernelError> {
    if removing_pengguna_kelola && remaining_other_holders <= 0 {
        return Err(KernelError::Conflict(format!(
            "tidak dapat mencabut '{LAST_HOLDER_PERM}' dari pemegang aktif terakhir"
        )));
    }
    Ok(())
}

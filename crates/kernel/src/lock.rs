//! Canonical cross-language advisory lock & job-ownership contracts (Go <-> Rust).
//!
//! Matches Go `apps/api/internal/platform/jobs/jobs.go`:
//! `pg_try_advisory_xact_lock(hashtextextended('garda.job.' || name, 0))`

/// Prefix shared verbatim with Go `apps/api/internal/platform/jobs/jobs.go`.
pub const CANONICAL_JOB_LOCK_PREFIX: &str = "garda.job.";

/// Strongly typed 2×32-bit advisory lock key for PostgreSQL (`(namespace, id)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LockKey {
    pub namespace: i32,
    pub id: i32,
}

impl LockKey {
    pub const fn new(namespace: i32, id: i32) -> Self {
        Self { namespace, id }
    }

    /// Pack `(namespace, id)` into a single signed 64-bit PostgreSQL advisory lock key.
    pub const fn as_i64(self) -> i64 {
        ((self.namespace as i64) << 32) | (self.id as u32 as i64)
    }

    /// Canonical namespace for database schema migrations (`direct connection` required with PgBouncer).
    pub const fn migrate() -> Self {
        Self::new(0x4741_5244, 1)
    }

    /// Deterministic fallback lock key for local tests without PostgreSQL `hashtextextended`.
    /// Production job locking MUST evaluate PostgreSQL `hashtextextended('garda.job.' || name, 0)`.
    pub fn from_job_name_local(name: &str) -> Self {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in canonical_job_lock_string(name).bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        Self::new((h >> 32) as i32, h as i32)
    }
}

/// Canonical string passed to PostgreSQL `hashtextextended($1, 0)` on both Go and Rust.
pub fn canonical_job_lock_string(job_name: &str) -> String {
    format!("{CANONICAL_JOB_LOCK_PREFIX}{job_name}")
}

/// Environment variable name controlling single job ownership (`go` or `rust`).
pub fn job_owner_env_key(job_name: &str) -> String {
    format!("JOB_{}_OWNER", job_name.to_ascii_uppercase())
}

/// Return `true` when `my_owner` (`"go"` or `"rust"`) owns the job according to `JOB_<NAMA>_OWNER`.
/// When unset/empty, returns `true` only if `default_owner` matches `my_owner`.
pub fn is_job_owned_by(
    job_name: &str,
    my_owner: &str,
    default_owner: &str,
    env_value: Option<&str>,
) -> bool {
    let effective = env_value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_owner);
    let _ = job_name;
    effective.eq_ignore_ascii_case(my_owner)
}

/// Validate a service pool size against PostgreSQL `max_connections` (fails if 0 or > 80%).
pub fn validate_pool_budget(service: &str, pool_max: u32, pg_max_connections: u32) -> Result<(), String> {
    if pool_max == 0 {
        return Err(format!("pool max_connections untuk {service} tidak boleh 0"));
    }
    let ceiling = (u64::from(pg_max_connections) * 80) / 100;
    if u64::from(pool_max) > ceiling {
        return Err(format!(
            "pool max_connections untuk {service} ({pool_max}) melebihi 80% batas PostgreSQL ({ceiling} dari {pg_max_connections})"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_lock_string_matches_go_prefix() {
        assert_eq!(canonical_job_lock_string("ews"), "garda.job.ews");
        assert_eq!(
            canonical_job_lock_string("dashboard_refresh"),
            "garda.job.dashboard_refresh"
        );
    }

    #[test]
    fn lock_key_packing_is_roundtrip_safe() {
        let k = LockKey::new(42, -7);
        let packed = k.as_i64();
        assert_eq!((packed >> 32) as i32, 42);
        assert_eq!(packed as i32, -7);
        assert_ne!(
            LockKey::from_job_name_local("ews").as_i64(),
            LockKey::from_job_name_local("siklus_evaluasi").as_i64()
        );
    }

    #[test]
    fn job_owner_filters_exclusively() {
        assert_eq!(job_owner_env_key("siklus_evaluasi"), "JOB_SIKLUS_EVALUASI_OWNER");
        assert!(is_job_owned_by("ews", "rust", "rust", None));
        assert!(!is_job_owned_by("ews", "go", "rust", None));
        assert!(is_job_owned_by("ews", "go", "rust", Some("go")));
        assert!(!is_job_owned_by("ews", "rust", "rust", Some("go")));
    }

    #[test]
    fn pool_budget_rejects_zero_and_over_80_percent() {
        assert!(validate_pool_budget("apiv2", 0, 100).is_err());
        assert!(validate_pool_budget("apiv2", 81, 100).is_err());
        assert!(validate_pool_budget("apiv2", 20, 100).is_ok());
        assert!(validate_pool_budget("coexistence", 62, 100).is_ok());
    }
}

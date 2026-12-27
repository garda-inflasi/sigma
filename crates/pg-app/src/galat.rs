//! The one place that decides whether a database error is an outage or a bug.

use kernel::RepoError;

/// SQLSTATE classes of a server that is unreachable, out of resources or shutting down.
const KELAS_GANGGUAN: &[&str] = &["08", "53"];
/// Statement timeout, serialization failure and deadlock: the same call may succeed when repeated.
const KODE_GANGGUAN: &[&str] = &["57014", "40001", "40P01"];

fn is_kode_gangguan(kode: &str) -> bool {
    KELAS_GANGGUAN.iter().any(|k| kode.starts_with(k))
        || kode.starts_with("57P")
        || KODE_GANGGUAN.contains(&kode)
}

pub fn is_gangguan(e: &sqlx::Error) -> bool {
    match e {
        sqlx::Error::Io(_)
        | sqlx::Error::PoolTimedOut
        | sqlx::Error::PoolClosed
        | sqlx::Error::WorkerCrashed => true,
        sqlx::Error::Database(db) => db.code().is_some_and(|k| is_kode_gangguan(&k)),
        _ => false,
    }
}

/// Log `e` and classify it. The database text stays in the log; `konteks` names the step that failed.
pub fn repo_error(konteks: &'static str, e: &sqlx::Error) -> RepoError {
    tracing::error!(context = konteks, error = %e, "kueri PostgreSQL gagal");
    if is_gangguan(e) {
        RepoError::Unavailable(konteks.into())
    } else {
        RepoError::Internal(konteks.into())
    }
}

/// For `map_err`.
pub(crate) fn di(konteks: &'static str) -> impl FnOnce(sqlx::Error) -> RepoError {
    move |e| repo_error(konteks, &e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outages_and_retryable_states_are_unavailable() {
        for kode in [
            "08006", "08001", "53300", "57P01", "57P03", "57014", "40001", "40P01",
        ] {
            assert!(is_kode_gangguan(kode), "{kode}");
        }
        for kode in ["23505", "23503", "23514", "42P01", "22P02", "57000", "40002"] {
            assert!(!is_kode_gangguan(kode), "{kode}");
        }
        assert!(is_gangguan(&sqlx::Error::PoolTimedOut));
        assert!(is_gangguan(&sqlx::Error::Io(std::io::Error::other("putus"))));
        assert!(!is_gangguan(&sqlx::Error::RowNotFound));
    }
}

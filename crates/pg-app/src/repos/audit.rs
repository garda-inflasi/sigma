//! Reads of the append-only audit log. Writing goes through [`crate::PgAppTx::audit`].

use kernel::RepoError;
use sqlx::PgPool;

use crate::galat::di;

/// Rows of one action on one entity.
pub async fn hitung_audit(pool: &PgPool, aksi: &str, entitas_id: &str) -> Result<i64, RepoError> {
    sqlx::query_scalar!(
        r#"SELECT COUNT(*) AS "jumlah!" FROM audit_log WHERE aksi = $1 AND entitas_id = $2"#,
        aksi,
        entitas_id
    )
    .fetch_one(pool)
    .await
    .map_err(di("audit_hitung"))
}

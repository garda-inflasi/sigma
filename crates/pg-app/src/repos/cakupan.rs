use kernel::{CakupanPeran, RepoError};
use sqlx::PgPool;
use uuid::Uuid;

use crate::galat::di;

/// Scope of an account as it is now, not as it was when the token was issued. An inactive account sees only its own.
pub(super) async fn cakupan(pool: &PgPool, id: Uuid) -> Result<CakupanPeran, RepoError> {
    let akun = sqlx::query!(
        r#"SELECT peran::text AS "peran!", kabupaten_kode FROM pengguna WHERE id = $1 AND status = 'AKTIF'"#,
        id
    )
    .fetch_optional(pool)
    .await
    .map_err(di("cakupan"))?;
    Ok(match akun {
        Some(a) => CakupanPeran::dari_peran(&a.peran, a.kabupaten_kode, id),
        None => CakupanPeran::OwnOnly(id.to_string()),
    })
}

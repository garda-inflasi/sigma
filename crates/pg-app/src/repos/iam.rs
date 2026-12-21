//! IAM repository helpers (#01, #02, #19, #20) — last-holder `pengguna.kelola` check &
//! fail-closed role/permission lookups.

use kernel::KernelError;
use sqlx::PgPool;
use uuid::Uuid;

/// Count active holders of `pengguna.kelola` excluding a specific user UUID.
pub async fn count_other_pengguna_kelola_holders(
    pool: &PgPool,
    exclude_user_id: Uuid,
) -> Result<i64, KernelError> {
    sqlx::query_scalar(
        "SELECT COUNT(DISTINCT p.id)
           FROM public.pengguna p
           LEFT JOIN public.peran_izin pi ON pi.peran = p.peran
           LEFT JOIN public.pengguna_izin_langsung pil ON pil.pengguna_id = p.id
          WHERE p.aktif = true
            AND p.id <> $1
            AND (pi.izin_kode = 'pengguna.kelola'
                 OR (pil.izin_kode = 'pengguna.kelola'
                     AND (pil.berakhir_pada IS NULL OR pil.berakhir_pada > NOW())))",
    )
    .bind(exclude_user_id)
    .fetch_one(pool)
    .await
    .map_err(|e| {
        KernelError::Internal(format!(
            "count_other_pengguna_kelola_holders gagal: {e}"
        ))
    })
}

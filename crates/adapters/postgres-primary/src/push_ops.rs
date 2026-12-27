//! Notifications for phones: the relay fans an event out to the devices that want it, and old rows are cleaned up.

use kernel::KernelError;
use notifikasi::domain::push::JenisPush;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// The session a push token belongs to, as `p`, can still be used.
const SESI_HIDUP: &str = "EXISTS (SELECT 1 FROM refresh_tokens r
     WHERE r.family_id = p.sesi_id AND r.user_id = p.pengguna_id AND r.revoked_at IS NULL AND r.rotated_at IS NULL
       AND r.expires_at > NOW())";

/// Queue one notification per device. An event with `pengguna_id` is for that account; `KODE_ETIK_BARU` is for
/// everybody who sends prices and has not agreed yet.
pub(crate) async fn sebar_push_tx(
    conn: &mut PgConnection,
    event_id: Uuid,
    jenis: JenisPush,
    payload: &Value,
) -> Result<(), KernelError> {
    let salah = |apa: &str| KernelError::Validation(format!("payload {} tanpa {apa}", jenis.nama()));
    let rujukan: Vec<&str> =
        payload["rujukan"].as_array().map(|r| r.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if rujukan.is_empty() {
        return Err(salah("rujukan"));
    }
    let pengguna = payload["pengguna_id"].as_str().and_then(|p| Uuid::parse_str(p).ok());
    if pengguna.is_none() && jenis != JenisPush::KodeEtikBaru {
        return Err(salah("pengguna_id"));
    }
    sqlx::query(&format!(
        "INSERT INTO notifikasi_perangkat (event_id, perangkat_push_id, jenis, rujukan)
         SELECT $1, p.id, $2, $3
           FROM perangkat_push p JOIN pengguna u ON u.id = p.pengguna_id
          WHERE u.status = 'AKTIF' AND {SESI_HIDUP}
            AND (p.topik = '{{}}' OR $2 = ANY(p.topik))
            AND CASE WHEN $4::uuid IS NOT NULL THEN p.pengguna_id = $4 ELSE
                  (EXISTS (SELECT 1 FROM role_permissions rp
                            WHERE rp.role_kunci::text = u.peran::text AND rp.permission_nama = 'harga.input')
                   OR EXISTS (SELECT 1 FROM user_permissions up
                               WHERE up.pengguna_id = u.id AND up.permission_nama = 'harga.input'
                                 AND (up.berlaku_sampai IS NULL OR up.berlaku_sampai > NOW())))
                  AND NOT EXISTS (SELECT 1 FROM persetujuan_kode_etik k WHERE k.user_id = u.id AND k.versi = ANY($3))
                END
         ON CONFLICT (event_id, perangkat_push_id) DO NOTHING"
    ))
    .bind(event_id)
    .bind(jenis.nama())
    .bind(&rujukan)
    .bind(pengguna)
    .execute(conn)
    .await
    .map_err(|e| map_db("sebar_push", e))?;
    Ok(())
}

/// Forget devices whose session is over, and notifications that were settled a month ago.
pub(crate) async fn bersihkan_push_tx(conn: &mut PgConnection, batch: i64) -> Result<(u64, u64), KernelError> {
    let perangkat = sqlx::query(&format!(
        "DELETE FROM perangkat_push WHERE id IN (SELECT p.id FROM perangkat_push p WHERE NOT {SESI_HIDUP} LIMIT $1)"
    ))
    .bind(batch)
    .execute(&mut *conn)
    .await
    .map_err(|e| map_db("bersihkan_perangkat_push", e))?
    .rows_affected();
    let notifikasi = sqlx::query(
        "DELETE FROM notifikasi_perangkat WHERE id IN (
            SELECT id FROM notifikasi_perangkat
             WHERE status <> 'MENUNGGU' AND dibuat_pada < NOW() - INTERVAL '30 days' LIMIT $1)",
    )
    .bind(batch)
    .execute(conn)
    .await
    .map_err(|e| map_db("bersihkan_notifikasi", e))?
    .rows_affected();
    Ok((perangkat, notifikasi))
}

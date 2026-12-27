//! Queries on sessions and rights that both PostgreSQL adapters need: `pg-app` for sign-in, `postgres-primary` for
//! impersonation, administrators and the check of every request.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

/// Row of a new refresh token; only the hash is stored.
#[derive(Debug, Clone, Default)]
pub struct BarisToken<'a> {
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub hash: &'a str,
    pub sesi_mulai: DateTime<Utc>,
    pub dibuat: DateTime<Utc>,
    pub kedaluwarsa: DateTime<Utc>,
    pub impersonasi_id: Option<Uuid>,
    pub klien: &'a str,
    pub ip: Option<&'a str>,
    pub user_agent: Option<&'a str>,
    pub perangkat_id: Option<Uuid>,
    pub perangkat_nama: Option<&'a str>,
    pub platform: Option<&'a str>,
    pub versi_app: Option<&'a str>,
    pub kota: Option<&'a str>,
}

pub async fn simpan_token(conn: &mut PgConnection, t: &BarisToken<'_>) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO refresh_tokens
           (user_id, token_hash, family_id, ip, user_agent, expires_at, created_at, last_used_at, session_started_at,
            impersonasi_id, klien, perangkat_id, perangkat_nama, platform, versi_app, kota)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $9, $10, $11, $12, $13, $14, $15)",
    )
    .bind(t.user_id)
    .bind(t.hash)
    .bind(t.family_id)
    .bind(t.ip)
    .bind(t.user_agent)
    .bind(t.kedaluwarsa)
    .bind(t.dibuat)
    .bind(t.sesi_mulai)
    .bind(t.impersonasi_id)
    .bind(t.klien)
    .bind(t.perangkat_id)
    .bind(t.perangkat_nama)
    .bind(t.platform)
    .bind(t.versi_app)
    .bind(t.kota)
    .execute(conn)
    .await?;
    Ok(())
}

/// End every live session of the account except `kecuali`; returns their ids.
pub async fn cabut_semua(
    conn: &mut PgConnection,
    user_id: Uuid,
    kecuali: Option<Uuid>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut dicabut: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE refresh_tokens SET revoked_at = NOW()
          WHERE user_id = $1 AND revoked_at IS NULL AND ($2::uuid IS NULL OR family_id <> $2)
          RETURNING family_id",
    )
    .bind(user_id)
    .bind(kecuali)
    .fetch_all(conn)
    .await?;
    dicabut.sort_unstable();
    dicabut.dedup();
    Ok(dicabut)
}

/// Permissions of the role and those given to the account itself.
pub async fn izin_efektif(
    db: impl PgExecutor<'_>,
    user_id: Uuid,
    peran: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT rp.permission_nama FROM role_permissions rp WHERE rp.role_kunci::text = $1
          UNION
         SELECT up.permission_nama FROM user_permissions up
          WHERE up.pengguna_id = $2 AND (up.berlaku_sampai IS NULL OR up.berlaku_sampai > NOW())
          ORDER BY 1",
    )
    .bind(peran)
    .bind(user_id)
    .fetch_all(db)
    .await
}

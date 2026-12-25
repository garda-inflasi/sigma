//! Sessions and activity of one account. A session (one device) is one `family_id` in `refresh_tokens`,
//! which is also the `sid` claim of its access tokens; it lives while a token of the family is live.

use chrono::{DateTime, Duration, Utc};
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::auth_ops::PgAuthOps;

/// A rotated token presented again within this window is a second tab refreshing at the same moment.
pub const REFRESH_GRACE_SECS: i64 = 10;

/// Condition for a token that can still be exchanged. Rows rotated before `revoked_at` was also set on
/// rotation carry only `rotated_at`.
const LIVE: &str = "revoked_at IS NULL AND rotated_at IS NULL AND expires_at > NOW()";

/// Longest user agent stored (`refresh_tokens.user_agent` is VARCHAR(512)).
const MAX_USER_AGENT: usize = 512;

/// Where a request came from.
#[derive(Debug, Clone, Default)]
pub struct Asal {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

impl Asal {
    pub fn new(ip: Option<&str>, user_agent: Option<&str>) -> Self {
        let user_agent = user_agent
            .map(|ua| ua.trim().chars().take(MAX_USER_AGENT).collect::<String>())
            .filter(|ua| !ua.is_empty());
        Self { ip: ip.map(ToOwned::to_owned), user_agent }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SesiRefresh {
    pub user_id: Uuid,
    pub family_id: Uuid,
    /// The caller must check that this impersonation may still go on before issuing an access token.
    pub impersonasi: Option<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HasilRefresh {
    /// The new token is stored and replaces the old one.
    Diputar(SesiRefresh),
    /// Simultaneous refresh within the grace window: only a new access token may be issued.
    Diulang(SesiRefresh),
    /// An old token was used again: the whole session has been revoked.
    DipakaiUlang { family_id: Uuid },
}

#[derive(Debug, Clone)]
pub struct SesiAktif {
    pub id: Uuid,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    pub mulai: DateTime<Utc>,
    pub terakhir_dipakai: DateTime<Utc>,
    pub kedaluwarsa: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct RiwayatSesi {
    pub id: Uuid,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    pub mulai: DateTime<Utc>,
    pub terakhir_dipakai: DateTime<Utc>,
    pub berakhir: Option<DateTime<Utc>>,
    pub status: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusRiwayat {
    Semua,
    Aktif,
    Berakhir,
}

#[derive(Debug, Clone, Default)]
pub struct SaringAktivitas {
    pub aksi: Option<String>,
    pub hasil: Option<String>,
    /// `Some(true)`: done by the account; `Some(false)`: done to it by someone else.
    pub sebagai_pelaku: Option<bool>,
    pub dari: Option<DateTime<Utc>>,
    /// Exclusive upper bound.
    pub sebelum: Option<DateTime<Utc>>,
    pub setelah: Option<(DateTime<Utc>, i64)>,
}

#[derive(Debug, Clone)]
pub struct Aktivitas {
    pub id: i64,
    pub waktu: DateTime<Utc>,
    pub aksi: String,
    pub entitas: String,
    pub entitas_id: String,
    pub hasil: String,
    pub pelaku: bool,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub oleh_peran: Option<String>,
}

fn db(ctx: &'static str) -> impl FnOnce(sqlx::Error) -> KernelError {
    move |e| KernelError::Internal(format!("{ctx}: {e}"))
}

fn unik(mut ids: Vec<Uuid>) -> Vec<Uuid> {
    ids.sort_unstable();
    ids.dedup();
    ids
}

pub(crate) struct TokenBaru<'a> {
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub hash: &'a str,
    pub mulai: DateTime<Utc>,
    pub ttl_hours: i64,
    /// Impersonation this session belongs to and when that ends.
    pub impersonasi: Option<(Uuid, Option<DateTime<Utc>>)>,
}

pub(crate) async fn simpan_token(
    tx: &mut Transaction<'_, Postgres>,
    token: TokenBaru<'_>,
    asal: &Asal,
) -> Result<(), KernelError> {
    let now = Utc::now();
    let expires = now + Duration::hours(token.ttl_hours);
    let impersonation_end = token.impersonasi.and_then(|i| i.1);
    sqlx::query(
        "INSERT INTO refresh_tokens
           (user_id, token_hash, family_id, ip, user_agent, expires_at, created_at, last_used_at,
            session_started_at, impersonasi_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $9)",
    )
    .bind(token.user_id)
    .bind(token.hash)
    .bind(token.family_id)
    .bind(&asal.ip)
    .bind(&asal.user_agent)
    .bind(impersonation_end.map_or(expires, |end| end.min(expires)))
    .bind(now)
    .bind(token.mulai)
    .bind(token.impersonasi.map(|i| i.0))
    .execute(&mut **tx)
    .await
    .map_err(db("simpan refresh token"))?;
    Ok(())
}

async fn cabut(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    kecuali: Option<Uuid>,
) -> Result<Vec<Uuid>, KernelError> {
    sqlx::query_scalar(
        "UPDATE refresh_tokens SET revoked_at = NOW()
          WHERE user_id = $1 AND revoked_at IS NULL AND ($2::uuid IS NULL OR family_id <> $2)
          RETURNING family_id",
    )
    .bind(user_id)
    .bind(kecuali)
    .fetch_all(&mut **tx)
    .await
    .map(unik)
    .map_err(db("cabut sesi"))
}

async fn catat(
    tx: &mut Transaction<'_, Postgres>,
    (aktor, aksi): (Uuid, &str),
    entitas: (&str, String),
    metadata: Option<Value>,
    asal: &Asal,
) -> Result<(), KernelError> {
    let event = AuditWriteEvent {
        ip: asal.ip.clone(),
        user_agent: asal.user_agent.clone(),
        metadata,
        ..AuditWriteEvent::baru(Some(aktor), aksi, entitas.0, entitas.1)
    };
    record_audit_tx(tx, &event).await.map(|_| ())
}

impl PgAuthOps {
    fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Exchange a refresh token for `new_hash`. The row lock makes simultaneous requests take turns, so one
    /// token never yields two replacements.
    pub async fn rotate_refresh_token(
        &self,
        old_hash: &str,
        new_hash: &str,
        ttl_hours: i64,
        asal: &Asal,
    ) -> Result<HasilRefresh, KernelError> {
        let mut tx = self.pool().begin().await.map_err(db("mulai refresh"))?;
        let row = sqlx::query(
            "SELECT t.id, t.user_id, t.family_id, t.expires_at, t.revoked_at, t.rotated_at, t.session_started_at,
                    t.impersonasi_id, i.kedaluwarsa_pada AS impersonasi_sampai
               FROM refresh_tokens t LEFT JOIN impersonasi_sesi i ON i.id = t.impersonasi_id
              WHERE t.token_hash = $1 FOR UPDATE OF t",
        )
        .bind(old_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db("cari refresh token"))?
        .ok_or_else(|| KernelError::Unauthorized("refresh token tidak dikenal".into()))?;

        let now = Utc::now();
        let id: i64 = row.get("id");
        let user_id: Uuid = row.get("user_id");
        let family_id: Uuid = row.get("family_id");
        let rotated_at: Option<DateTime<Utc>> = row.get("rotated_at");
        let sesi = SesiRefresh { user_id, family_id, impersonasi: row.get("impersonasi_id") };

        if let Some(rotated) = rotated_at {
            let live: bool = sqlx::query_scalar(&format!(
                "SELECT EXISTS (SELECT 1 FROM refresh_tokens WHERE family_id = $1 AND {LIVE})"
            ))
            .bind(family_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(db("periksa sesi"))?;
            if !live {
                return Err(KernelError::Unauthorized("sesi sudah berakhir".into()));
            }
            if now - rotated <= Duration::seconds(REFRESH_GRACE_SECS) {
                return Ok(HasilRefresh::Diulang(sesi));
            }
            sqlx::query("UPDATE refresh_tokens SET revoked_at = NOW() WHERE family_id = $1 AND revoked_at IS NULL")
                .bind(family_id)
                .execute(&mut *tx)
                .await
                .map_err(db("cabut sesi setelah pemakaian ulang"))?;
            let event = AuditWriteEvent {
                hasil: "DITOLAK".into(),
                ip: asal.ip.clone(),
                user_agent: asal.user_agent.clone(),
                metadata: Some(json!({ "family_id": family_id })),
                ..AuditWriteEvent::baru(Some(user_id), "TOKEN_REUSE", "refresh_token", id.to_string())
            };
            record_audit_tx(&mut tx, &event).await?;
            tx.commit().await.map_err(db("simpan pencabutan"))?;
            return Ok(HasilRefresh::DipakaiUlang { family_id });
        }

        let revoked_at: Option<DateTime<Utc>> = row.get("revoked_at");
        if revoked_at.is_some() || row.get::<DateTime<Utc>, _>("expires_at") <= now {
            return Err(KernelError::Unauthorized("refresh token telah dicabut atau kedaluwarsa".into()));
        }
        sqlx::query("UPDATE refresh_tokens SET rotated_at = $1, revoked_at = $1, last_used_at = $1 WHERE id = $2")
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(db("tandai token lama"))?;
        let mulai = row.get("session_started_at");
        let impersonasi = sesi.impersonasi.map(|id| (id, row.get("impersonasi_sampai")));
        let token = TokenBaru { user_id, family_id, hash: new_hash, mulai, ttl_hours, impersonasi };
        simpan_token(&mut tx, token, asal).await?;
        tx.commit().await.map_err(db("simpan refresh"))?;
        Ok(HasilRefresh::Diputar(sesi))
    }

    /// After a credential change: revoke every other session and give the current one a new token.
    /// Without a live current session a new one starts. Returns the session id and the revoked ones.
    pub async fn replace_current_session(
        &self,
        user_id: Uuid,
        current: Option<Uuid>,
        new_hash: &str,
        ttl_hours: i64,
        asal: &Asal,
    ) -> Result<(Uuid, Vec<Uuid>), KernelError> {
        let mut tx = self.pool().begin().await.map_err(db("mulai ganti sesi"))?;
        let mulai: Option<DateTime<Utc>> = sqlx::query_scalar(&format!(
            "SELECT session_started_at FROM refresh_tokens
              WHERE user_id = $1 AND family_id = $2 AND impersonasi_id IS NULL AND {LIVE}
              ORDER BY id DESC LIMIT 1 FOR UPDATE"
        ))
        .bind(user_id)
        .bind(current)
        .fetch_optional(&mut *tx)
        .await
        .map_err(db("cari sesi ini"))?;
        let kept = current.filter(|_| mulai.is_some());
        let revoked = cabut(&mut tx, user_id, kept).await?;
        let family_id = kept.unwrap_or_else(Uuid::new_v4);
        sqlx::query(
            "UPDATE refresh_tokens SET revoked_at = NOW(), rotated_at = NOW()
              WHERE family_id = $1 AND revoked_at IS NULL",
        )
        .bind(family_id)
        .execute(&mut *tx)
        .await
        .map_err(db("pensiunkan token lama"))?;
        let mulai = mulai.unwrap_or_else(Utc::now);
        let token = TokenBaru { user_id, family_id, hash: new_hash, mulai, ttl_hours, impersonasi: None };
        simpan_token(&mut tx, token, asal).await?;
        tx.commit().await.map_err(db("simpan sesi"))?;
        Ok((family_id, revoked))
    }

    /// Live sessions, most recently used first.
    pub async fn list_sessions(&self, user_id: Uuid) -> Result<Vec<SesiAktif>, KernelError> {
        let rows = sqlx::query(&format!(
            "SELECT * FROM (
                SELECT DISTINCT ON (family_id) family_id, user_agent, ip, session_started_at, last_used_at, expires_at
                  FROM refresh_tokens
                 WHERE user_id = $1 AND impersonasi_id IS NULL AND {LIVE}
                 ORDER BY family_id, id DESC) s
              ORDER BY last_used_at DESC, family_id"
        ))
        .bind(user_id)
        .fetch_all(self.pool())
        .await
        .map_err(db("daftar sesi aktif"))?;
        Ok(rows
            .into_iter()
            .map(|r| SesiAktif {
                id: r.get("family_id"),
                user_agent: r.get("user_agent"),
                ip: r.get("ip"),
                mulai: r.get("session_started_at"),
                terakhir_dipakai: r.get("last_used_at"),
                kedaluwarsa: r.get("expires_at"),
            })
            .collect())
    }

    /// Sessions of the account including ended ones, newest first, starting after `after`.
    pub async fn session_history(
        &self,
        user_id: Uuid,
        status: StatusRiwayat,
        after: Option<(DateTime<Utc>, Uuid)>,
        limit: i64,
    ) -> Result<Vec<RiwayatSesi>, KernelError> {
        let active = match status {
            StatusRiwayat::Semua => None,
            StatusRiwayat::Aktif => Some(true),
            StatusRiwayat::Berakhir => Some(false),
        };
        let rows = sqlx::query(&format!(
            "SELECT * FROM (
                SELECT family_id,
                       MIN(session_started_at) AS mulai,
                       MAX(last_used_at) AS terakhir,
                       (ARRAY_AGG(ip ORDER BY created_at, id))[1] AS ip,
                       (ARRAY_AGG(user_agent ORDER BY created_at, id))[1] AS user_agent,
                       BOOL_OR({LIVE}) AS aktif,
                       MAX(revoked_at) FILTER (WHERE rotated_at IS NULL OR revoked_at > rotated_at) AS dicabut,
                       MAX(expires_at) AS kedaluwarsa
                  FROM refresh_tokens
                 WHERE user_id = $1 AND impersonasi_id IS NULL
                 GROUP BY family_id) s
              WHERE ($2::boolean IS NULL OR aktif = $2)
                AND ($3::timestamptz IS NULL OR (mulai, family_id) < ($3, $4::uuid))
              ORDER BY mulai DESC, family_id DESC LIMIT $5"
        ))
        .bind(user_id)
        .bind(active)
        .bind(after.map(|a| a.0))
        .bind(after.map(|a| a.1))
        .bind(limit)
        .fetch_all(self.pool())
        .await
        .map_err(db("riwayat sesi"))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let revoked: Option<DateTime<Utc>> = r.get("dicabut");
                let (status, berakhir) = if r.get("aktif") {
                    ("AKTIF", None)
                } else if revoked.is_some() {
                    ("DICABUT", revoked)
                } else {
                    ("KEDALUWARSA", Some(r.get("kedaluwarsa")))
                };
                RiwayatSesi {
                    id: r.get("family_id"),
                    user_agent: r.get("user_agent"),
                    ip: r.get("ip"),
                    mulai: r.get("mulai"),
                    terakhir_dipakai: r.get("terakhir"),
                    berakhir,
                    status,
                }
            })
            .collect())
    }

    /// End one session of the account; `false` when it does not exist, has ended or belongs to someone else.
    pub async fn revoke_session_audited(
        &self,
        user_id: Uuid,
        family_id: Uuid,
        aksi: &str,
        asal: &Asal,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool().begin().await.map_err(db("mulai cabut sesi"))?;
        let done = sqlx::query(
            "UPDATE refresh_tokens SET revoked_at = NOW()
              WHERE user_id = $1 AND family_id = $2 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .bind(family_id)
        .execute(&mut *tx)
        .await
        .map_err(db("cabut sesi"))?;
        if done.rows_affected() == 0 {
            return Ok(false);
        }
        catat(&mut tx, (user_id, aksi), ("sesi", family_id.to_string()), None, asal).await?;
        tx.commit().await.map_err(db("simpan pencabutan"))?;
        Ok(true)
    }

    /// End all sessions of the account except `keep`, returning the ids of the ended ones. `pencatatan` is
    /// who did it and the action code for the audit trail.
    pub async fn revoke_sessions_audited(
        &self,
        user_id: Uuid,
        keep: Option<Uuid>,
        pencatatan: (Uuid, &str),
        asal: &Asal,
    ) -> Result<Vec<Uuid>, KernelError> {
        let mut tx = self.pool().begin().await.map_err(db("mulai cabut sesi"))?;
        let ended = cabut(&mut tx, user_id, keep).await?;
        let metadata = Some(json!({ "jumlah_sesi": ended.len() }));
        catat(&mut tx, pencatatan, ("pengguna", user_id.to_string()), metadata, asal).await?;
        tx.commit().await.map_err(db("simpan pencabutan"))?;
        Ok(ended)
    }

    /// Audit rows the account caused or that others caused on it, newest first.
    pub async fn list_activity(
        &self,
        user_id: Uuid,
        saring: &SaringAktivitas,
        limit: i64,
    ) -> Result<Vec<Aktivitas>, KernelError> {
        let mut q = QueryBuilder::<Postgres>::new(
            "SELECT id, waktu, aksi, entitas, entitas_id, hasil, ip, user_agent, aktor_peran, aktor_id = ",
        );
        q.push_bind(user_id).push(" AS pelaku FROM audit_log WHERE (");
        if saring.sebagai_pelaku != Some(false) {
            q.push("aktor_id = ").push_bind(user_id);
        }
        if saring.sebagai_pelaku.is_none() {
            q.push(" OR ");
        }
        if saring.sebagai_pelaku != Some(true) {
            q.push("(entitas = 'pengguna' AND entitas_id = ").push_bind(user_id.to_string());
            q.push(" AND aktor_id IS DISTINCT FROM ").push_bind(user_id).push(")");
        }
        q.push(")");
        if let Some(aksi) = &saring.aksi {
            q.push(" AND aksi = ").push_bind(aksi);
        }
        if let Some(hasil) = &saring.hasil {
            q.push(" AND hasil = ").push_bind(hasil);
        }
        if let Some(dari) = saring.dari {
            q.push(" AND waktu >= ").push_bind(dari);
        }
        if let Some(sebelum) = saring.sebelum {
            q.push(" AND waktu < ").push_bind(sebelum);
        }
        if let Some((waktu, id)) = saring.setelah {
            q.push(" AND (waktu, id) < (").push_bind(waktu).push(", ").push_bind(id).push(")");
        }
        q.push(" ORDER BY waktu DESC, id DESC LIMIT ").push_bind(limit);
        let rows = q.build().fetch_all(self.pool()).await.map_err(db("riwayat aktivitas"))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let pelaku = r.get::<Option<bool>, _>("pelaku").unwrap_or(false);
                // Device and address belong to whoever acted, so they are only shown on own actions.
                Aktivitas {
                    id: r.get("id"),
                    waktu: r.get("waktu"),
                    aksi: r.get("aksi"),
                    entitas: r.get("entitas"),
                    entitas_id: r.get("entitas_id"),
                    hasil: r.get("hasil"),
                    pelaku,
                    ip: r.get::<Option<String>, _>("ip").filter(|_| pelaku),
                    user_agent: r.get::<Option<String>, _>("user_agent").filter(|_| pelaku),
                    oleh_peran: r.get::<Option<String>, _>("aktor_peran").filter(|_| !pelaku),
                }
            })
            .collect())
    }
}

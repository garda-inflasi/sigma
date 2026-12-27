//! Sessions and activity of one account. A session (one device) is one `family_id` in `refresh_tokens`,
//! which is also the `sid` claim of its access tokens; it lives while a token of the family is live.

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder, Row, Transaction};
use uuid::Uuid;

use identity::domain::sesi::{SesiImpersonasi, kedaluwarsa_token};
pub use identity::domain::sesi::{Asal, Klien};
use pg_shared::sesi::{BarisToken, cabut_semua};

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::auth_ops::PgAuthOps;

/// Condition for a token that can still be exchanged. Rows rotated before `revoked_at` was also set on
/// rotation carry only `rotated_at`.
const LIVE: &str = "revoked_at IS NULL AND rotated_at IS NULL AND expires_at > NOW()";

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

pub(crate) struct TokenBaru<'a> {
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub hash: &'a str,
    pub mulai: DateTime<Utc>,
    pub impersonasi: Option<SesiImpersonasi>,
}

pub(crate) async fn simpan_token(
    tx: &mut Transaction<'_, Postgres>,
    token: TokenBaru<'_>,
    asal: &Asal,
) -> Result<(), KernelError> {
    let now = Utc::now();
    let baris = BarisToken {
        user_id: token.user_id,
        family_id: token.family_id,
        hash: token.hash,
        sesi_mulai: token.mulai,
        dibuat: now,
        kedaluwarsa: kedaluwarsa_token(asal.klien, token.impersonasi, now),
        impersonasi_id: token.impersonasi.map(|i| i.id),
        klien: asal.klien.kode(),
        ip: asal.ip.as_deref(),
        user_agent: asal.user_agent.as_deref(),
        perangkat_id: asal.perangkat.id,
        perangkat_nama: asal.perangkat.nama.as_deref(),
        platform: asal.perangkat.platform.as_deref(),
        versi_app: asal.perangkat.versi_app.as_deref(),
        kota: None,
    };
    pg_shared::sesi::simpan_token(tx, &baris).await.map_err(db("simpan refresh token"))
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
        let ended = cabut_semua(&mut tx, user_id, keep).await.map_err(db("cabut sesi"))?;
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

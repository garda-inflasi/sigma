//! Transactional `audit_log` writer (PostgreSQL trigger `trg_audit_log_rantai` locks & chains
//! SHA-256 automatically) + live streaming `garda-audit-v1` integrity verifier.

use backoffice::{AuditLogRow, AuditVerifier};
use chrono::{DateTime, Utc};
use kernel::{KernelError, Principal};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AuditWriteEvent {
    pub aktor_id: Option<Uuid>,
    pub aktor_nama: Option<String>,
    pub aktor_email: Option<String>,
    pub aktor_peran: Option<String>,
    pub aksi: String,
    pub entitas: String,
    pub entitas_id: String,
    pub hasil: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub correlation_id: Option<String>,
    pub sebelum: Option<Value>,
    pub sesudah: Option<Value>,
    pub metadata: Option<Value>,
}

/// Merge impersonation dual-actor metadata (`pelaku_*` + `sasaran_*`) into an audit `metadata` JSON value.
/// Safe to call with `None` or non-impersonated principals (no-op).
pub fn attach_impersonation_metadata(existing: Option<Value>, principal: Option<&Principal>) -> Option<Value> {
    let Some(p) = principal else { return existing; };
    let Some(ref imp) = p.impersonation else { return existing; };
    let imp_json = json!({
        "id": imp.id,
        "pelaku_id": imp.by.user_id,
        "pelaku_nama": imp.by.name,
        "pelaku_email": imp.by.email,
        "pelaku_peran": imp.by.role,
        "sasaran_id": p.user_id,
        "sasaran_peran": p.role,
    });
    let mut obj = match existing {
        Some(Value::Object(m)) => m,
        Some(other) => {
            let mut m = serde_json::Map::new();
            m.insert("detail".into(), other);
            m
        }
        None => serde_json::Map::new(),
    };
    obj.insert("impersonasi".into(), imp_json);
    Some(Value::Object(obj))
}

impl AuditWriteEvent {
    /// Populate actor fields & impersonation dual-actor metadata from an authenticated `Principal`.
    pub fn with_principal(mut self, principal: Option<&Principal>) -> Self {
        if let Some(p) = principal {
            if self.aktor_id.is_none() {
                self.aktor_id = Uuid::parse_str(&p.user_id).ok();
            }
            if self.aktor_peran.is_none() {
                self.aktor_peran = Some(p.role.clone());
            }
            self.metadata = attach_impersonation_metadata(self.metadata.take(), Some(p));
        }
        self
    }
}

/// Insert an `audit_log` row **inside the caller's PostgreSQL transaction**.
/// If the transaction rolls back, the audit row rolls back atomically.
pub async fn record_audit_tx(
    tx: &mut Transaction<'_, Postgres>,
    event: &AuditWriteEvent,
) -> Result<i64, KernelError> {
    let mut resolved_nama = event.aktor_nama.clone();
    let mut resolved_email = event.aktor_email.clone();
    if let Some(uid) = event.aktor_id
        && (resolved_nama.is_none() || resolved_email.is_none())
        && let Some(row) = sqlx::query("SELECT nama, email FROM pengguna WHERE id = $1 LIMIT 1")
            .bind(uid)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "gagal membaca aktor audit_log");
                KernelError::Internal("kesalahan kueri basis data (audit_aktor)".into())
            })?
    {
        if resolved_nama.is_none() {
            resolved_nama = row.get::<Option<String>, _>("nama");
        }
        if resolved_email.is_none() {
            resolved_email = row.get::<Option<String>, _>("email");
        }
    }

    let row_id: i64 = sqlx::query_scalar(
        "INSERT INTO audit_log
            (aktor_id, aktor_nama, aktor_email, aktor_peran, aksi, entitas, entitas_id,
             hasil, ip, user_agent, correlation_id, sebelum, sesudah, metadata)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         RETURNING id",
    )
    .bind(event.aktor_id)
    .bind(resolved_nama.as_deref())
    .bind(resolved_email.as_deref())
    .bind(event.aktor_peran.as_deref())
    .bind(&event.aksi)
    .bind(&event.entitas)
    .bind(&event.entitas_id)
    .bind(&event.hasil)
    .bind(event.ip.as_deref())
    .bind(event.user_agent.as_deref())
    .bind(event.correlation_id.as_deref())
    .bind(&event.sebelum)
    .bind(&event.sesudah)
    .bind(&event.metadata)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "gagal menulis audit_log transaksional");
        KernelError::Internal("kesalahan kueri basis data (audit_insert)".into())
    })?;
    Ok(row_id)
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditIntegrityReport {
    pub valid: bool,
    pub jumlah_baris: i64,
    pub jumlah_masalah: i64,
    pub id_awal: i64,
    pub id_akhir: i64,
    pub masalah: Vec<backoffice::AuditIssue>,
}

/// Stream `audit_log` rows ordered by ascending `id` and verify the `garda-audit-v1` SHA-256 chain.
pub async fn verify_audit_chain_live(pool: &PgPool, limit: i64) -> Result<AuditIntegrityReport, KernelError> {
    let rows = sqlx::query(
        "SELECT id, waktu, kode, aktor_nama, aktor_email, aktor_peran, aksi, entitas, entitas_id,
                hasil, ip, user_agent, correlation_id, sebelum::text AS sebelum, sesudah::text AS sesudah,
                metadata::text AS metadata, hash_sebelumnya, hash
           FROM audit_log
          ORDER BY id ASC
          LIMIT $1",
    )
    .bind(limit.clamp(1, 100_000))
    .fetch_all(pool)
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "gagal membaca audit_log untuk verifikasi");
        KernelError::Internal("kesalahan kueri basis data (audit_verify)".into())
    })?;

    let mut verifier = AuditVerifier::new(vec![]);
    for r in rows {
        let waktu: DateTime<Utc> = r.get("waktu");
        let item = AuditLogRow {
            id: r.get("id"),
            waktu,
            kode: r.get("kode"),
            aktor_nama: r.get("aktor_nama"),
            aktor_email: r.get("aktor_email"),
            aktor_peran: r.get("aktor_peran"),
            aksi: r.get("aksi"),
            entitas: r.get("entitas"),
            entitas_id: r.get("entitas_id"),
            hasil: r.get("hasil"),
            ip: r.get("ip"),
            user_agent: r.get("user_agent"),
            correlation_id: r.get("correlation_id"),
            sebelum: r.get("sebelum"),
            sesudah: r.get("sesudah"),
            metadata: r.get("metadata"),
            hash_sebelumnya: r.get("hash_sebelumnya"),
            hash: r.get("hash"),
        };
        if let Err(err) = verifier.verify_row(&item) {
            return Err(KernelError::Internal(err));
        }
    }
    let _head = verifier.finish();

    Ok(AuditIntegrityReport {
        valid: verifier.jumlah_masalah == 0,
        jumlah_baris: verifier.jumlah_baris,
        jumlah_masalah: verifier.jumlah_masalah,
        id_awal: verifier.id_awal,
        id_akhir: verifier.id_akhir,
        masalah: verifier.masalah,
    })
}

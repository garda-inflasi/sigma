//! Transactional `audit_log` writer (PostgreSQL trigger `trg_audit_log_rantai` locks & chains
//! SHA-256 automatically). The only writer of the log for every repository crate; reading and verifying it is in
//! `postgres_primary::audit_ops`.

use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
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
    /// Successful action without details; set the other fields with struct update syntax.
    pub fn baru(
        aktor_id: Option<Uuid>,
        aksi: impl Into<String>,
        entitas: impl Into<String>,
        entitas_id: impl Into<String>,
    ) -> Self {
        Self {
            aktor_id,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: aksi.into(),
            entitas: entitas.into(),
            entitas_id: entitas_id.into(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: None,
            metadata: None,
        }
    }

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
    tulis_audit(tx, event).await.map_err(|e| {
        tracing::error!(error = %e, "gagal menulis audit_log transaksional");
        KernelError::Internal("kesalahan kueri basis data (audit_insert)".into())
    })
}

/// [`record_audit_tx`] with the database error itself, for callers that tell an outage from a bug.
pub async fn tulis_audit(tx: &mut Transaction<'_, Postgres>, event: &AuditWriteEvent) -> Result<i64, sqlx::Error> {
    let mut resolved_nama = event.aktor_nama.clone();
    let mut resolved_email = event.aktor_email.clone();
    let mut resolved_peran = event.aktor_peran.clone();
    if let Some(uid) = event.aktor_id
        && (resolved_nama.is_none() || resolved_email.is_none() || resolved_peran.is_none())
        && let Some(row) = sqlx::query("SELECT nama, email, peran::text AS peran FROM pengguna WHERE id = $1 LIMIT 1")
            .bind(uid)
            .fetch_optional(&mut **tx)
            .await?
    {
        if resolved_nama.is_none() {
            resolved_nama = row.get::<Option<String>, _>("nama");
        }
        if resolved_email.is_none() {
            resolved_email = row.get::<Option<String>, _>("email");
        }
        if resolved_peran.is_none() {
            resolved_peran = row.get::<Option<String>, _>("peran");
        }
    }

    sqlx::query_scalar(
        "INSERT INTO audit_log
            (aktor_id, aktor_nama, aktor_email, aktor_peran, aksi, entitas, entitas_id,
             hasil, ip, user_agent, correlation_id, sebelum, sesudah, metadata)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)
         RETURNING id",
    )
    .bind(event.aktor_id)
    .bind(resolved_nama.as_deref())
    .bind(resolved_email.as_deref())
    .bind(resolved_peran.as_deref())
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
}

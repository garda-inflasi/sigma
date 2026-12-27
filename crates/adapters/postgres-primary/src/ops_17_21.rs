//! Live SQLx operations for tasks 17–20:
//! - `17` Siklus (`evaluate_and_save_siklus_tx`)
//! - `18` ML Integrasi (`get_ml_cycle_detail`, `list_ml_jobs`, `get_ml_job_detail`, ZERO MongoDB)
//! - `19` Profil & MFA (`update_profile_tx`, `change_password_tx`, `set_mfa_secret_tx`, `enable_mfa_tx`, `regenerate_backup_codes_tx`, `disable_mfa_tx`)

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::siklus_engine;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

#[derive(Debug, Clone)]
pub struct PgOps1721 {
    pool: PgPool,
}

impl PgOps1721 {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ── 17: Siklus Ekonomi Otomatis ─────────────────────────────────────────

    pub async fn evaluate_and_save_siklus_tx(
        &self,
        wilayah: &str,
        actor_id: Uuid,
    ) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("eval_siklus_begin", e))?;
        let ev = siklus_engine::evaluate(&mut tx, wilayah).await?;
        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "EVALUASI_SIKLUS".into(),
                entitas: "siklus_ekonomi".into(),
                entitas_id: wilayah.into(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: Some(json!({ "siklus": ev.sebelumnya })),
                sesudah: Some(json!({ "siklus": ev.siklus, "berubah": ev.berubah })),
                metadata: Some(ev.alasan.clone()),
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("eval_siklus_commit", e))?;

        Ok(json!({
            "wilayah_kode": wilayah,
            "siklus_sebelumnya": ev.sebelumnya,
            "siklus": ev.siklus,
            "berubah": ev.berubah,
            "ringkasan": ev.ringkasan,
            "alasan": ev.alasan
        }))
    }

    // ── 18: ML Integrasi (ZERO MongoDB) ─────────────────────────────────────

    pub async fn list_ml_jobs(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT run_id AS id, crawler AS nama, sumber, dataset, status, mulai, selesai,
                    jumlah_baru, jumlah_diteruskan, pesan, pemicu
               FROM crawl_runs
              ORDER BY mulai DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_ml_jobs", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<String, _>("id"),
                    "jenis": "CRAWLER",
                    "nama": r.get::<String, _>("nama"),
                    "sumber": r.get::<String, _>("sumber"),
                    "dataset": r.get::<String, _>("dataset"),
                    "status": r.get::<String, _>("status"),
                    "mulai": r.get::<DateTime<Utc>, _>("mulai"),
                    "selesai": r.get::<Option<DateTime<Utc>>, _>("selesai"),
                    "jumlah_baru": r.get::<i32, _>("jumlah_baru"),
                    "jumlah_diteruskan": r.get::<i32, _>("jumlah_diteruskan"),
                    "pesan": r.get::<Option<String>, _>("pesan"),
                    "pemicu": r.get::<Option<String>, _>("pemicu"),
                })
            })
            .collect())
    }

    pub async fn get_ml_job_detail(&self, id: &str) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT run_id AS id, crawler AS nama, sumber, dataset, status, mulai, selesai,
                    jumlah_baru, jumlah_diteruskan, s3_prefix, pesan, pemicu
               FROM crawl_runs WHERE run_id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_ml_job_detail", e))?;
        Ok(row.map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "jenis": "CRAWLER",
                "nama": r.get::<String, _>("nama"),
                "sumber": r.get::<String, _>("sumber"),
                "dataset": r.get::<String, _>("dataset"),
                "status": r.get::<String, _>("status"),
                "mulai": r.get::<DateTime<Utc>, _>("mulai"),
                "selesai": r.get::<Option<DateTime<Utc>>, _>("selesai"),
                "jumlah_baru": r.get::<i32, _>("jumlah_baru"),
                "jumlah_diteruskan": r.get::<i32, _>("jumlah_diteruskan"),
                "s3_prefix": r.get::<Option<String>, _>("s3_prefix"),
                "pesan": r.get::<Option<String>, _>("pesan"),
                "pemicu": r.get::<Option<String>, _>("pemicu"),
            })
        }))
    }
}

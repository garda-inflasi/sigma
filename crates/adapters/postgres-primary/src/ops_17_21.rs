//! Live SQLx operations for tasks 17–20:
//! - `17` Siklus (`evaluate_and_save_siklus_tx`)
//! - `18` ML Integrasi (`get_ml_cycle_detail`, `list_ml_jobs`, `get_ml_job_detail`, ZERO MongoDB)
//! - `19` Profil & MFA (`update_profile_tx`, `change_password_tx`, `set_mfa_secret_tx`, `enable_mfa_tx`, `regenerate_backup_codes_tx`, `disable_mfa_tx`)

use chrono::{DateTime, Utc};
use kernel::{KernelError, mask_phone};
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

    // ── 19: Profil & MFA ────────────────────────────────────────────────────

    /// Change own name and/or phone (`Some(None)` removes the number). Writes and audits only when a value
    /// really differs. `false` when the account does not exist.
    pub async fn update_profile_tx(
        &self,
        user_id: Uuid,
        nama: Option<&str>,
        telepon: Option<Option<&str>>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("upd_prof_begin", e))?;
        let row = sqlx::query("SELECT nama, telepon FROM pengguna WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("upd_prof_read", e))?;
        let Some(row) = row else { return Ok(false) };
        let old_name: String = row.get("nama");
        let old_phone: Option<String> = row.get("telepon");
        let new_name = nama.unwrap_or(&old_name);
        let new_phone = telepon.unwrap_or(old_phone.as_deref());
        if new_name == old_name && new_phone == old_phone.as_deref() {
            return Ok(true);
        }
        sqlx::query("UPDATE pengguna SET nama = $2, telepon = $3, diupdate_pada = NOW() WHERE id = $1")
            .bind(user_id)
            .bind(new_name)
            .bind(new_phone)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("upd_prof_exec", e))?;
        let state = |nama: &str, telepon: Option<&str>| json!({ "nama": nama, "telepon": telepon.map(mask_phone) });
        let event = AuditWriteEvent {
            sebelum: Some(state(&old_name, old_phone.as_deref())),
            sesudah: Some(state(new_name, new_phone)),
            ..AuditWriteEvent::baru(Some(user_id), "UPDATE_PROFIL", "pengguna", user_id.to_string())
        };
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("upd_prof_commit", e))?;
        Ok(true)
    }

    pub async fn get_password_and_mfa_flags(
        &self,
        user_id: Uuid,
    ) -> Result<Option<(String, bool, bool, Option<String>)>, KernelError> {
        let row = sqlx::query(
            "SELECT password_hash, mfa_aktif, mfa_wajib, mfa_secret FROM pengguna WHERE id = $1 LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_pw_mfa", e))?;
        Ok(row.map(|r| {
            (
                r.get("password_hash"),
                r.get("mfa_aktif"),
                r.get("mfa_wajib"),
                r.get("mfa_secret"),
            )
        }))
    }

    pub async fn change_password_tx(&self, user_id: Uuid, new_hash: &str) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("chg_pw_begin", e))?;
        sqlx::query(
            "UPDATE pengguna
                SET password_hash = $2,
                    wajib_ganti_password = false,
                    password_diubah_pada = NOW(),
                    diupdate_pada = NOW()
              WHERE id = $1",
        )
        .bind(user_id)
        .bind(new_hash)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("chg_pw_exec", e))?;
        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(user_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "CHANGE_PASSWORD".into(),
                entitas: "pengguna".into(),
                entitas_id: user_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: None,
                metadata: None,
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("chg_pw_commit", e))?;
        Ok(())
    }

    pub async fn store_mfa_secret_tx(&self, user_id: Uuid, sealed_v1: &str) -> Result<(), KernelError> {
        sqlx::query("UPDATE pengguna SET mfa_secret = $2, diupdate_pada = NOW() WHERE id = $1")
            .bind(user_id)
            .bind(sealed_v1)
            .execute(&self.pool)
            .await
            .map_err(|e| map_db("store_mfa_secret", e))?;
        Ok(())
    }

    pub async fn activate_mfa_with_codes_tx(
        &self,
        user_id: Uuid,
        hashed_codes: &[String],
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("act_mfa_begin", e))?;
        sqlx::query("UPDATE pengguna SET mfa_aktif = true, diupdate_pada = NOW() WHERE id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("act_mfa_upd", e))?;
        sqlx::query("DELETE FROM mfa_kode_cadangan WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("act_mfa_del_codes", e))?;
        for h in hashed_codes {
            sqlx::query("INSERT INTO mfa_kode_cadangan (user_id, kode_hash) VALUES ($1, $2)")
                .bind(user_id)
                .bind(h)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("act_mfa_ins_code", e))?;
        }
        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(user_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "MFA_VERIFY".into(),
                entitas: "pengguna".into(),
                entitas_id: user_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "mfa_aktif": true })),
                metadata: None,
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("act_mfa_commit", e))?;
        Ok(())
    }

    pub async fn disable_mfa_tx(&self, user_id: Uuid) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("dis_mfa_begin", e))?;
        sqlx::query("UPDATE pengguna SET mfa_aktif = false, mfa_secret = NULL, diupdate_pada = NOW() WHERE id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("dis_mfa_upd", e))?;
        sqlx::query("DELETE FROM mfa_kode_cadangan WHERE user_id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("dis_mfa_del_codes", e))?;
        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(user_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "MFA_DISABLE".into(),
                entitas: "pengguna".into(),
                entitas_id: user_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "mfa_aktif": false })),
                metadata: None,
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("dis_mfa_commit", e))?;
        Ok(())
    }
}

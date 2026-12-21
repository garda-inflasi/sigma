//! Live SQLx operations for tasks 17–20:
//! - `17` Siklus (`evaluate_and_save_siklus_tx`)
//! - `18` ML Integrasi (`get_ml_cycle_detail`, `list_ml_jobs`, `get_ml_job_detail`, ZERO MongoDB)
//! - `19` Profil & MFA (`update_profile_tx`, `change_password_tx`, `set_mfa_secret_tx`, `enable_mfa_tx`, `regenerate_backup_codes_tx`, `disable_mfa_tx`)
//! - `20` Impersonasi (`is_impersonation_active`, `get/upsert policy`, `targets`, `history`, `start/end/force_end`)

use chrono::{DateTime, Duration, NaiveDate, Utc};
use kernel::{KernelError, mask_phone};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};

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
        let active_alerts: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ews_alert WHERE status <> 'SELESAI'::status_ews",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("eval_siklus_alerts", e))?;
        let critical_alerts: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM ews_alert WHERE status <> 'SELESAI'::status_ews AND severity = 'KRITIS'::severity",
        )
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("eval_siklus_crit", e))?;

        // Unified rule evaluation matching `worker_ops.rs` & `domain::siklus::domain`
        // (evaluates `aturan_siklus` for both `ALERT_EWS` and `INFLASI_MTM`; no hardcoded thresholds).
        let rules = sqlx::query(
            "SELECT kode, siklus::text AS siklus, indikator, jenis_ews::text AS jenis_ews,
                    severity_min::text AS severity_min, jumlah_min, ambang, prioritas
               FROM aturan_siklus
              WHERE aktif = true
              ORDER BY prioritas ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("eval_siklus_rules", e))?;

        let latest_mtm: Option<f64> = sqlx::query_scalar(
            "SELECT mtm::float8 FROM inflasi_bulanan WHERE wilayah_kode = $1 ORDER BY periode DESC LIMIT 1",
        )
        .bind(wilayah)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("eval_siklus_mtm", e))?;

        let mut next_siklus = "NORMAL".to_string();
        let mut matched_rule: Option<String> = None;
        let mut missing_mtm = false;

        for r in rules {
            let kode: String = r.get("kode");
            let siklus: String = r.get("siklus");
            let indikator: String = r.get("indikator");
            match indikator.as_str() {
                "ALERT_EWS" => {
                    let jenis: String = r.get::<Option<String>, _>("jenis_ews").unwrap_or_default();
                    let sev_min: String = r.get::<Option<String>, _>("severity_min").unwrap_or_default();
                    let jml_min: i32 = r.get::<Option<i32>, _>("jumlah_min").unwrap_or(1);
                    let cnt: i64 = sqlx::query_scalar(
                        "SELECT COUNT(*) FROM ews_alert
                          WHERE status <> 'SELESAI'::status_ews
                            AND jenis::text = $1
                            AND severity >= $2::severity",
                    )
                    .bind(&jenis)
                    .bind(&sev_min)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| map_db("eval_siklus_rule_ews", e))?;
                    if cnt >= i64::from(jml_min.max(1)) {
                        next_siklus = siklus;
                        matched_rule = Some(kode);
                        break;
                    }
                }
                "INFLASI_MTM" => {
                    let Some(mtm) = latest_mtm else {
                        missing_mtm = true;
                        continue;
                    };
                    if let Some(ambang) = r.get::<Option<f64>, _>("ambang") {
                        let matched = if siklus == "SURPLUS" { mtm <= ambang } else { mtm >= ambang };
                        if matched {
                            next_siklus = siklus;
                            matched_rule = Some(kode);
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        let next_siklus = next_siklus.as_str();
        let data_tersedia = !missing_mtm || matched_rule.is_some();
        let _ = (matched_rule, data_tersedia);
        let cur: Option<String> = sqlx::query_scalar(
            "SELECT siklus::text FROM siklus_ekonomi WHERE wilayah_kode = $1 AND akhir_pada IS NULL ORDER BY mulai_pada DESC LIMIT 1",
        )
        .bind(wilayah)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("eval_siklus_cur", e))?;

        let alasan = json!({
            "alert_aktif": active_alerts,
            "alert_kritis": critical_alerts,
            "pemicu": "evaluasi_manual_apiv2"
        });
        let changed = cur.as_deref() != Some(next_siklus);
        if changed {
            sqlx::query(
                "UPDATE siklus_ekonomi SET akhir_pada = NOW() WHERE wilayah_kode = $1 AND akhir_pada IS NULL",
            )
            .bind(wilayah)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("eval_siklus_close", e))?;
            sqlx::query(
                "INSERT INTO siklus_ekonomi (wilayah_kode, siklus, mulai_pada, otomatis, alasan)
                 VALUES ($1, $2::siklus, NOW(), false, $3)",
            )
            .bind(wilayah)
            .bind(next_siklus)
            .bind(&alasan)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("eval_siklus_insert", e))?;
        }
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
                sebelum: Some(json!({ "siklus": cur })),
                sesudah: Some(json!({ "siklus": next_siklus, "berubah": changed })),
                metadata: Some(alasan.clone()),
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("eval_siklus_commit", e))?;

        Ok(json!({
            "wilayah_kode": wilayah,
            "siklus_sebelumnya": cur,
            "siklus": next_siklus,
            "berubah": changed,
            "alasan": alasan
        }))
    }

    // ── 18: ML Integrasi (ZERO MongoDB) ─────────────────────────────────────

    pub async fn get_ml_cycle_detail(&self, cycle_id: &str) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT cycle_id, cycle_timestamp, data_cutoff, duration_ms, status, pesan,
                    versi_kode, target_inflasi, jumlah, source_freshness, model_metrics,
                    s3_serving_prefix, manifest_uri
               FROM ml_training_cycles WHERE cycle_id = $1 LIMIT 1",
        )
        .bind(cycle_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_ml_cycle_detail", e))?;
        Ok(row.map(|r| {
            json!({
                "cycle_id": r.get::<String, _>("cycle_id"),
                "cycle_timestamp": r.get::<DateTime<Utc>, _>("cycle_timestamp"),
                "data_cutoff": r.get::<Option<NaiveDate>, _>("data_cutoff").map(|d| d.to_string()),
                "duration_ms": r.get::<Option<i64>, _>("duration_ms"),
                "status": r.get::<String, _>("status"),
                "pesan": r.get::<Option<String>, _>("pesan"),
                "versi_kode": r.get::<Option<String>, _>("versi_kode"),
                "target_inflasi": r.get::<Option<String>, _>("target_inflasi"),
                "jumlah": r.get::<Option<Value>, _>("jumlah"),
                "source_freshness": r.get::<Option<Value>, _>("source_freshness"),
                "model_metrics": r.get::<Option<Value>, _>("model_metrics"),
                "s3_serving_prefix": r.get::<Option<String>, _>("s3_serving_prefix"),
                "manifest_uri": r.get::<Option<String>, _>("manifest_uri"),
            })
        }))
    }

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

    pub async fn update_profile_tx(
        &self,
        user_id: Uuid,
        nama: Option<&str>,
        telepon: Option<&str>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("upd_prof_begin", e))?;
        let done = sqlx::query(
            "UPDATE pengguna
                SET nama = COALESCE($2, nama),
                    telepon = COALESCE($3, telepon),
                    diupdate_pada = NOW()
              WHERE id = $1",
        )
        .bind(user_id)
        .bind(nama)
        .bind(telepon)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("upd_prof_exec", e))?;
        if done.rows_affected() > 0 {
            record_audit_tx(
                &mut tx,
                &AuditWriteEvent {
                    aktor_id: Some(user_id),
                    aktor_nama: nama.map(ToOwned::to_owned),
                    aktor_email: None,
                    aktor_peran: None,
                    aksi: "UPDATE_PROFIL".into(),
                    entitas: "pengguna".into(),
                    entitas_id: user_id.to_string(),
                    hasil: "BERHASIL".into(),
                    ip: None,
                    user_agent: None,
                    correlation_id: None,
                    sebelum: None,
                    sesudah: Some(json!({
                        "nama": nama,
                        "telepon": telepon.map(mask_phone),
                    })),
                    metadata: None,
                },
            )
            .await?;
        }
        tx.commit().await.map_err(|e| map_db("upd_prof_commit", e))?;
        Ok(done.rows_affected() > 0)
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
                aksi: "GANTI_PASSWORD".into(),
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
                aksi: "AKTIFKAN_MFA".into(),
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
                aksi: "NONAKTIFKAN_MFA".into(),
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

    // ── 20: Impersonasi (`imp` Guard + Policy + Sessions) ───────────────────

    /// Fail-closed live L7 check for JWT tokens carrying an `imp` claim.
    pub async fn is_impersonation_active(&self, session_id: Uuid) -> bool {
        let ok: Option<bool> = sqlx::query_scalar(
            "SELECT (berakhir_pada IS NULL AND kedaluwarsa_pada > NOW())
               FROM impersonasi_sesi WHERE id = $1 LIMIT 1",
        )
        .bind(session_id)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();
        ok == Some(true)
    }

    pub async fn get_impersonation_policy(&self) -> Result<Value, KernelError> {
        let row = sqlx::query(
            "SELECT k.aktif, k.wajib_alasan, k.durasi_maks_menit, k.versi,
                    k.diperbarui_pada, k.diperbarui_oleh::text AS diperbarui_oleh,
                    u.nama AS diperbarui_oleh_nama
               FROM impersonasi_kebijakan k
               LEFT JOIN pengguna u ON u.id = k.diperbarui_oleh
              WHERE k.id = 1 LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_imp_policy", e))?;
        Ok(match row {
            Some(r) => json!({
                "aktif": r.get::<bool, _>("aktif"),
                "wajib_alasan": r.get::<bool, _>("wajib_alasan"),
                "durasi_maks_menit": r.get::<i32, _>("durasi_maks_menit"),
                "versi": r.get::<i64, _>("versi"),
                "diperbarui_pada": r.get::<Option<DateTime<Utc>>, _>("diperbarui_pada"),
                "diperbarui_oleh": r.get::<Option<String>, _>("diperbarui_oleh"),
                "diperbarui_oleh_nama": r.get::<Option<String>, _>("diperbarui_oleh_nama"),
                "pelaku": [],
            }),
            None => json!({
                "aktif": false,
                "wajib_alasan": true,
                "durasi_maks_menit": 60,
                "versi": 0,
                "diperbarui_pada": Value::Null,
                "diperbarui_oleh": Value::Null,
                "diperbarui_oleh_nama": Value::Null,
                "pelaku": [],
            }),
        })
    }

    pub async fn upsert_impersonation_policy_tx(
        &self,
        aktif: bool,
        wajib_alasan: bool,
        durasi_maks_menit: i32,
        actor_id: Uuid,
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("put_imp_policy_begin", e))?;
        sqlx::query(
            "INSERT INTO impersonasi_kebijakan (id, aktif, wajib_alasan, durasi_maks_menit, versi, diperbarui_pada, diperbarui_oleh)
             VALUES (1, $1, $2, $3, 1, NOW(), $4)
             ON CONFLICT (id) DO UPDATE SET
               aktif = EXCLUDED.aktif,
               wajib_alasan = EXCLUDED.wajib_alasan,
               durasi_maks_menit = EXCLUDED.durasi_maks_menit,
               versi = impersonasi_kebijakan.versi + 1,
               diperbarui_pada = NOW(),
               diperbarui_oleh = EXCLUDED.diperbarui_oleh",
        )
        .bind(aktif)
        .bind(wajib_alasan)
        .bind(durasi_maks_menit.clamp(5, 240))
        .bind(actor_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("put_imp_policy_exec", e))?;
        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: Some("ADMIN_SISTEM".into()),
                aksi: "UBAH_KEBIJAKAN_IMPERSONASI".into(),
                entitas: "impersonasi_kebijakan".into(),
                entitas_id: "1".into(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "aktif": aktif, "wajib_alasan": wajib_alasan, "durasi_maks_menit": durasi_maks_menit })),
                metadata: None,
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("put_imp_policy_commit", e))?;
        Ok(())
    }

    pub async fn list_impersonation_targets(&self, exclude_id: Uuid) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id::text AS id, nama, email, peran::text AS role, status::text AS status
               FROM pengguna WHERE status = 'AKTIF' AND id <> $1 ORDER BY nama LIMIT 100",
        )
        .bind(exclude_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_imp_targets", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<String, _>("id"),
                    "nama": r.get::<String, _>("nama"),
                    "email": r.get::<String, _>("email"),
                    "role": r.get::<String, _>("role"),
                    "status": r.get::<String, _>("status"),
                })
            })
            .collect())
    }

    /// Go-parity envelope for `GET /v1/auth/impersonation/targets`:
    /// never returns 403 for unprivileged callers; returns `boleh: false, peran: []`.
    pub async fn list_impersonation_targets_envelope(
        &self,
        caller_id: Uuid,
        can_manage: bool,
        is_impersonating: bool,
    ) -> Result<Value, KernelError> {
        let policy = self.get_impersonation_policy().await?;
        let aktif = policy["aktif"].as_bool().unwrap_or(false);
        let wajib_alasan = policy["wajib_alasan"].as_bool().unwrap_or(true);
        let durasi_maks_menit = policy["durasi_maks_menit"].as_i64();

        if !can_manage || !aktif || is_impersonating {
            return Ok(json!({
                "boleh": false,
                "aktif": aktif,
                "wajib_alasan": wajib_alasan,
                "durasi_maks_menit": durasi_maks_menit,
                "peran": [],
            }));
        }

        let rows = sqlx::query(
            "SELECT id::text AS id, nama, email, lembaga, kabupaten_kode, peran::text AS peran
               FROM pengguna
              WHERE status = 'AKTIF' AND id <> $1
              ORDER BY nama
              LIMIT 200",
        )
        .bind(caller_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_imp_targets_env", e))?;

        const ROLE_ORDER: &[(&str, &str, &str)] = &[
            ("STRATEGIS_FMIPA", "Pimpinan FMIPA USK", "STRATEGIS"),
            ("STRATEGIS_BI", "Analis Bank Indonesia", "STRATEGIS"),
            ("STRATEGIS_BPS", "Statistisi BPS", "STRATEGIS"),
            ("STRATEGIS_DJPB", "Analis Kanwil DJPb", "STRATEGIS"),
            ("MANAJER_PROGRAM", "Manajer Program", "MANAJERIAL"),
            ("MANAJER_DATA", "Unit Data & Statistik", "MANAJERIAL"),
            ("MANAJER_KEBIJAKAN", "Unit Hubungan Pemerintah & Kebijakan", "MANAJERIAL"),
            ("MANAJER_PEMBIAYAAN", "Unit Pembiayaan & Investasi", "MANAJERIAL"),
            ("MANAJER_RISIKO", "Unit Monitoring & Risiko", "MANAJERIAL"),
            ("MANAJER_MUTU", "Unit Mutu & Pascapanen", "MANAJERIAL"),
            ("OPS_KOORDINATOR", "Koordinator Lapangan", "OPERASIONAL"),
            ("OPS_AGREGATOR", "Unit Agregator", "OPERASIONAL"),
            ("OPS_MAHASISWA", "Agen Lapangan Mahasiswa", "OPERASIONAL"),
            ("ADMIN_SISTEM", "Administrator Sistem", "SISTEM"),
        ];

        let mut by_role: std::collections::HashMap<String, Vec<Value>> = std::collections::HashMap::new();
        for r in rows {
            let role = r.get::<String, _>("peran");
            by_role.entry(role).or_default().push(json!({
                "id": r.get::<String, _>("id"),
                "nama": r.get::<String, _>("nama"),
                "email": r.get::<String, _>("email"),
                "lembaga": r.get::<Option<String>, _>("lembaga"),
                "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
            }));
        }

        let mut peran_list = Vec::new();
        for (kunci, label, lapis) in ROLE_ORDER {
            if let Some(akun) = by_role.remove(*kunci)
                && !akun.is_empty()
            {
                peran_list.push(json!({
                    "peran": kunci,
                    "label": label,
                    "lapis": lapis,
                    "akun": akun,
                }));
            }
        }

        Ok(json!({
            "boleh": true,
            "aktif": aktif,
            "wajib_alasan": wajib_alasan,
            "durasi_maks_menit": durasi_maks_menit,
            "peran": peran_list,
        }))
    }

    pub async fn list_impersonation_history(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id::text AS id, pelaku_id::text AS pelaku_id, pelaku_nama, pelaku_email,
                    pelaku_peran::text AS pelaku_peran, sasaran_id::text AS sasaran_id,
                    sasaran_nama, sasaran_email, sasaran_peran::text AS sasaran_peran,
                    alasan, mulai_pada, kedaluwarsa_pada, berakhir_pada, alasan_berakhir,
                    ip, user_agent
               FROM impersonasi_sesi
              ORDER BY mulai_pada DESC, id DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_imp_history", e))?;
        let now = Utc::now();
        Ok(rows
            .into_iter()
            .map(|r| {
                let berakhir = r.get::<Option<DateTime<Utc>>, _>("berakhir_pada");
                let kedaluwarsa = r.get::<Option<DateTime<Utc>>, _>("kedaluwarsa_pada");
                let aktif = berakhir.is_none() && kedaluwarsa.is_none_or(|k| k > now);
                json!({
                    "id": r.get::<String, _>("id"),
                    "pelaku": {
                        "id": r.get::<Option<String>, _>("pelaku_id").unwrap_or_default(),
                        "nama": r.get::<String, _>("pelaku_nama"),
                        "email": r.get::<String, _>("pelaku_email"),
                        "peran": r.get::<String, _>("pelaku_peran"),
                    },
                    "sasaran": {
                        "id": r.get::<Option<String>, _>("sasaran_id").unwrap_or_default(),
                        "nama": r.get::<String, _>("sasaran_nama"),
                        "email": r.get::<String, _>("sasaran_email"),
                        "peran": r.get::<String, _>("sasaran_peran"),
                    },
                    "alasan": r.get::<Option<String>, _>("alasan"),
                    "mulai_pada": r.get::<DateTime<Utc>, _>("mulai_pada"),
                    "kedaluwarsa_pada": kedaluwarsa,
                    "berakhir_pada": berakhir,
                    "alasan_berakhir": r.get::<Option<String>, _>("alasan_berakhir"),
                    "aktif": aktif,
                    "ip": r.get::<Option<String>, _>("ip").unwrap_or_default(),
                    "perangkat": r.get::<Option<String>, _>("user_agent").unwrap_or_default(),
                })
            })
            .collect())
    }

    pub async fn start_impersonation_tx(
        &self,
        actor_id: Uuid,
        target_id: Uuid,
        alasan: &str,
        ttl_mins: i64,
    ) -> Result<(Uuid, DateTime<Utc>), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("start_imp_begin", e))?;
        let actor_row = sqlx::query("SELECT nama, email, peran::text AS peran FROM pengguna WHERE id = $1")
            .bind(actor_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("start_imp_actor", e))?
            .ok_or_else(|| KernelError::NotFound("pelaku tidak ditemukan".into()))?;
        let target_row = sqlx::query("SELECT nama, email, peran::text AS peran FROM pengguna WHERE id = $1 AND status = 'AKTIF'")
            .bind(target_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("start_imp_target", e))?
            .ok_or_else(|| KernelError::NotFound("sasaran tidak ditemukan".into()))?;
        let sid = Uuid::new_v4();
        let exp = Utc::now() + Duration::minutes(ttl_mins.clamp(5, 240));
        sqlx::query(
            "INSERT INTO impersonasi_sesi
               (id, pelaku_id, pelaku_nama, pelaku_email, pelaku_peran,
                sasaran_id, sasaran_nama, sasaran_email, sasaran_peran,
                alasan, family_id, mulai_pada, kedaluwarsa_pada)
             VALUES ($1, $2, $3, $4, $5::peran, $6, $7, $8, $9::peran, $10, $11, NOW(), $12)",
        )
        .bind(sid)
        .bind(actor_id)
        .bind(actor_row.get::<String, _>("nama"))
        .bind(actor_row.get::<String, _>("email"))
        .bind(actor_row.get::<String, _>("peran"))
        .bind(target_id)
        .bind(target_row.get::<String, _>("nama"))
        .bind(target_row.get::<String, _>("email"))
        .bind(target_row.get::<String, _>("peran"))
        .bind(alasan)
        .bind(Uuid::new_v4())
        .bind(exp)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("start_imp_insert", e))?;

        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: Some(actor_row.get("nama")),
                aktor_email: Some(actor_row.get("email")),
                aktor_peran: Some(actor_row.get("peran")),
                aksi: "MULAI_IMPERSONASI".into(),
                entitas: "impersonasi_sesi".into(),
                entitas_id: sid.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "sasaran_id": target_id, "alasan": alasan })),
                metadata: Some(json!({ "pelaku_id": actor_id, "sasaran_id": target_id })),
            },
        )
        .await?;
        tx.commit().await.map_err(|e| map_db("start_imp_commit", e))?;
        Ok((sid, exp))
    }

    pub async fn end_impersonation_tx(
        &self,
        session_id: Uuid,
        actor_id: Uuid,
        reason: &str,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("end_imp_begin", e))?;
        let done = sqlx::query(
            "UPDATE impersonasi_sesi
                SET berakhir_pada = NOW(), alasan_berakhir = $2
              WHERE id = $1 AND berakhir_pada IS NULL",
        )
        .bind(session_id)
        .bind(reason)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("end_imp_exec", e))?;
        if done.rows_affected() > 0 {
            record_audit_tx(
                &mut tx,
                &AuditWriteEvent {
                    aktor_id: Some(actor_id),
                    aktor_nama: None,
                    aktor_email: None,
                    aktor_peran: None,
                    aksi: "AKHIRI_IMPERSONASI".into(),
                    entitas: "impersonasi_sesi".into(),
                    entitas_id: session_id.to_string(),
                    hasil: "BERHASIL".into(),
                    ip: None,
                    user_agent: None,
                    correlation_id: None,
                    sebelum: None,
                    sesudah: Some(json!({ "alasan_berakhir": reason })),
                    metadata: None,
                },
            )
            .await?;
        }
        tx.commit().await.map_err(|e| map_db("end_imp_commit", e))?;
        Ok(done.rows_affected() > 0)
    }
}

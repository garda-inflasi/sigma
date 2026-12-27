//! PostgreSQL live implementations for `apps/worker` background jobs, transactional outbox
//! relay (`EwsAlertTriggered` -> `intervensi` & `siklus`), goose-compatible migration runner,
//! idempotent seed profiles, and `gardactl` queries.

use std::collections::HashSet;
use std::path::Path;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use kernel::KernelError;
use notifikasi::domain::push::JenisPush;
use pg_shared::outbox::Peristiwa;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Acquire, PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::ews_ops::{HasilEvaluasi, picu_tindak_lanjut};
use crate::ops_05_10::PgOps0510;
use crate::audit_ops::verify_audit_chain_live;
use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::push_ops::{bersihkan_push_tx, sebar_push_tx};
use crate::siklus_engine;
use crate::try_advisory_xact_lock;

/// Shared maintenance lock key preventing `audit_partisi` and `audit_verifikasi` overlap.
pub const AUDIT_MAINTENANCE_LOCK_KEY: i64 = 0x4741_5244_415F_4155; // "GARDA_AU"

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OutboxRelayReport {
    pub picked: usize,
    pub processed: usize,
    pub retried: usize,
    pub dead_lettered: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationEntry {
    pub version: i64,
    pub filename: String,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationReport {
    pub dry_run: bool,
    pub already_applied: usize,
    pub pending: Vec<MigrationEntry>,
    pub applied_now: Vec<i64>,
}

/// Deterministic advisory-lock key derived via SHA-256 prefix.
pub fn derive_lock_key(name: &str) -> i64 {
    let mut h = Sha256::new();
    h.update(b"garda-lock-v1:");
    h.update(name.as_bytes());
    let d = h.finalize();
    i64::from_be_bytes(d[..8].try_into().expect("8 bytes"))
}

/// Compute retry backoff duration in seconds: `min(5 * 2^attempts, 300)`.
pub fn outbox_retry_backoff_secs(attempts: i32) -> i64 {
    let exp = attempts.clamp(0, 6) as u32;
    (5_i64 * (1_i64 << exp)).min(300)
}

/// Enqueue an event row inside an existing PostgreSQL transaction (transactional outbox).
pub async fn enqueue_outbox_tx(
    tx: &mut Transaction<'_, Postgres>,
    event_id: Uuid,
    event_type: &str,
    aggregate_type: &str,
    aggregate_id: &str,
    payload: &Value,
    max_attempts: i32,
) -> Result<(), KernelError> {
    let p = Peristiwa { event_id, event_type, aggregate_type, aggregate_id, payload: payload.clone(), max_attempts };
    pg_shared::outbox::tulis(tx, &p).await.map_err(|e| KernelError::Internal(format!("enqueue outbox gagal: {e}")))
}

/// Parse the `-- +goose Up` SQL section from a goose migration file.
pub fn extract_goose_up_sql(content: &str) -> String {
    let mut in_up = false;
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("-- +goose Up") {
            in_up = true;
            continue;
        }
        if trimmed.starts_with("-- +goose Down") {
            break;
        }
        if in_up {
            out.push(line);
        }
    }
    if out.is_empty() && !content.contains("-- +goose Up") {
        content.to_string()
    } else {
        out.join("\n")
    }
}

/// Goose-compatible migration runner protected by advisory lock.
pub async fn run_goose_migrations(
    pool: &PgPool,
    dir: &Path,
    dry_run: bool,
) -> Result<MigrationReport, KernelError> {
    let mut files: Vec<(i64, String, std::path::PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|e| KernelError::Internal(format!("gagal baca dir migrasi {}: {e}", dir.display())))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("sql") {
            continue;
        }
        let Some(fname) = path.file_name().and_then(|s| s.to_str()).map(str::to_string) else {
            continue;
        };
        let Some(ver_str) = fname.split('_').next() else {
            continue;
        };
        let Ok(ver) = ver_str.parse::<i64>() else {
            continue;
        };
        files.push((ver, fname, path));
    }
    files.sort_by_key(|(v, _, _)| *v);

    let mut lock_conn = pool
        .acquire()
        .await
        .map_err(|e| KernelError::Internal(format!("acquire conn migrate gagal: {e}")))?;
    let lock_key = derive_lock_key("apiv2-migrate-v1");
    let got_lock: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(lock_key)
        .fetch_one(&mut *lock_conn)
        .await
        .map_err(|e| KernelError::Internal(format!("advisory lock migrate gagal: {e}")))?;
    if !got_lock {
        return Err(KernelError::Conflict(
            "runner migrasi lain sedang memegang advisory lock".into(),
        ));
    }

    let result = async {
        // Only a missing table means "nothing applied yet". Any other failure must stop the run, or every migration
        // would be applied again from the first one.
        let belum_ada: bool = sqlx::query_scalar("SELECT to_regclass('goose_db_version') IS NULL")
            .fetch_one(&mut *lock_conn)
            .await
            .map_err(|e| KernelError::Internal(format!("periksa goose_db_version gagal: {e}")))?;
        if belum_ada && !dry_run {
            sqlx::query(
                "CREATE TABLE goose_db_version (
                     id integer PRIMARY KEY GENERATED BY DEFAULT AS IDENTITY,
                     version_id bigint NOT NULL,
                     is_applied boolean NOT NULL,
                     tstamp timestamp NOT NULL DEFAULT now())",
            )
            .execute(&mut *lock_conn)
            .await
            .map_err(|e| KernelError::Internal(format!("buat goose_db_version gagal: {e}")))?;
        }
        let applied_rows: Vec<i64> = if belum_ada {
            Vec::new()
        } else {
            sqlx::query_scalar("SELECT version_id FROM goose_db_version WHERE is_applied = true")
                .fetch_all(&mut *lock_conn)
                .await
                .map_err(|e| KernelError::Internal(format!("baca goose_db_version gagal: {e}")))?
        };
        let applied: HashSet<i64> = applied_rows.into_iter().collect();

        let pending: Vec<(i64, String, std::path::PathBuf)> = files
            .into_iter()
            .filter(|(v, _, _)| !applied.contains(v))
            .collect();
        let pending_entries: Vec<MigrationEntry> = pending
            .iter()
            .map(|(v, f, _)| MigrationEntry {
                version: *v,
                filename: f.clone(),
                applied: false,
            })
            .collect();
        let mut applied_now = Vec::new();

        if !dry_run {
            for (ver, fname, path) in pending {
                let raw = std::fs::read_to_string(&path)
                    .map_err(|e| KernelError::Internal(format!("gagal baca {fname}: {e}")))?;
                let up_sql = extract_goose_up_sql(&raw);
                let mut tx = pool
                    .begin()
                    .await
                    .map_err(|e| KernelError::Internal(format!("begin migrate tx gagal: {e}")))?;
                sqlx::raw_sql(&up_sql)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| KernelError::Internal(format!("migrasi {fname} gagal: {e}")))?;
                sqlx::query(
                    "INSERT INTO goose_db_version (version_id, is_applied) VALUES ($1, true)",
                )
                .bind(ver)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    KernelError::Internal(format!("catat goose_db_version {ver} gagal: {e}"))
                })?;
                tx.commit()
                    .await
                    .map_err(|e| KernelError::Internal(format!("commit migrasi {fname} gagal: {e}")))?;
                applied_now.push(ver);
            }
        }

        Ok(MigrationReport {
            dry_run,
            already_applied: applied.len(),
            pending: pending_entries,
            applied_now,
        })
    }
    .await;

    let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(lock_key)
        .execute(&mut *lock_conn)
        .await;
    result
}

#[derive(Debug, Clone)]
pub struct PgWorkerOps {
    pool: PgPool,
}

impl PgWorkerOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    // ── 1. Outbox Relay (retry backoff + dead-letter + idempotent EwsAlertTriggered consumer) ──

    pub async fn run_outbox_relay_once(&self, lock_key: i64, batch_size: i64) -> Result<Option<OutboxRelayReport>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("outbox begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }

        let rows = sqlx::query(
            "SELECT id, event_id, event_type, aggregate_id, payload, attempts, max_attempts
             FROM outbox
             WHERE status = 'PENDING' AND next_retry_at <= NOW()
             ORDER BY id ASC
             LIMIT $1
             FOR UPDATE SKIP LOCKED",
        )
        .bind(batch_size.clamp(1, 200))
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("outbox poll gagal: {e}")))?;

        let mut report = OutboxRelayReport {
            picked: rows.len(),
            ..OutboxRelayReport::default()
        };

        for row in rows {
            let id: i64 = row.get("id");
            let event_id: Uuid = row.get("event_id");
            let event_type: String = row.get("event_type");
            let payload: Value = row.get("payload");
            let attempts: i32 = row.get("attempts");
            let max_attempts: i32 = row.get("max_attempts");

            // Savepoint: a failed statement would otherwise abort the whole batch, so the event could neither be
            // retried nor moved to the dead letters.
            let mut event_tx =
                tx.begin().await.map_err(|e| KernelError::Internal(format!("outbox savepoint gagal: {e}")))?;
            let dispatch_res = match (event_type.as_str(), JenisPush::parse(&event_type)) {
                ("EwsAlertTriggered", _) => self.consume_ews_alert_triggered_tx(&mut event_tx, event_id, &payload).await,
                (_, Some(jenis)) => sebar_push_tx(&mut event_tx, event_id, jenis, &payload).await,
                (other, None) => Err(KernelError::Validation(format!("event_type outbox tidak dikenal: {other}"))),
            };
            match &dispatch_res {
                Ok(()) => event_tx.commit().await,
                Err(_) => event_tx.rollback().await,
            }
            .map_err(|e| KernelError::Internal(format!("outbox savepoint gagal: {e}")))?;

            match dispatch_res {
                Ok(()) => {
                    sqlx::query(
                        "UPDATE outbox SET status = 'PROCESSED', processed_at = NOW(), last_error = NULL WHERE id = $1",
                    )
                    .bind(id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| KernelError::Internal(format!("outbox mark processed gagal: {e}")))?;
                    report.processed += 1;
                }
                Err(err) => {
                    let next_attempts = attempts + 1;
                    let msg = err.to_string();
                    if next_attempts >= max_attempts {
                        sqlx::query(
                            "UPDATE outbox SET status = 'DEAD_LETTER', attempts = $2, last_error = $3 WHERE id = $1",
                        )
                        .bind(id)
                        .bind(next_attempts)
                        .bind(&msg)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| KernelError::Internal(format!("outbox dead-letter gagal: {e}")))?;
                        report.dead_lettered += 1;
                    } else {
                        let backoff_secs = outbox_retry_backoff_secs(next_attempts);
                        sqlx::query(
                            "UPDATE outbox SET attempts = $2, last_error = $3,
                                    next_retry_at = NOW() + make_interval(secs => $4::double precision)
                             WHERE id = $1",
                        )
                        .bind(id)
                        .bind(next_attempts)
                        .bind(&msg)
                        .bind(backoff_secs as f64)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| KernelError::Internal(format!("outbox retry update gagal: {e}")))?;
                        report.retried += 1;
                    }
                }
            }
        }

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("outbox commit gagal: {e}")))?;
        Ok(Some(report))
    }

    async fn consume_ews_alert_triggered_tx(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        event_id: Uuid,
        payload: &Value,
    ) -> Result<(), KernelError> {
        let alert_id = payload
            .get("alert_id")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| KernelError::Validation("payload EwsAlertTriggered wajib memuat alert_id (i64)".into()))?;

        // Consumer 1: `intervensi` (at most one card per alert).
        let dedup_int = sqlx::query(
            "INSERT INTO outbox_consumer_dedup (event_id, consumer) VALUES ($1, 'intervensi') ON CONFLICT DO NOTHING",
        )
        .bind(event_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| KernelError::Internal(format!("dedup intervensi gagal: {e}")))?;

        if dedup_int.rows_affected() == 1 {
            crate::intervensi_ops::buat_kartu_otomatis(tx, alert_id).await?;
        }

        // Consumer 2: `siklus` (idempotent via outbox_consumer_dedup).
        let dedup_sik = sqlx::query(
            "INSERT INTO outbox_consumer_dedup (event_id, consumer) VALUES ($1, 'siklus') ON CONFLICT DO NOTHING",
        )
        .bind(event_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| KernelError::Internal(format!("dedup siklus gagal: {e}")))?;

        if dedup_sik.rows_affected() == 1 {
            let _ = self.evaluate_siklus_tx(tx).await?;
        }
        Ok(())
    }

    /// Resolve canonical Go<->Rust PostgreSQL advisory lock key using `hashtextextended($1, 0)`
    /// (`apps/api/internal/platform/jobs/jobs.go`).
    pub async fn resolve_canonical_lock_key(&self, key_str: &str) -> Result<i64, KernelError> {
        sqlx::query_scalar("SELECT hashtextextended($1, 0)")
            .bind(key_str)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| KernelError::Internal(format!("hashtextextended gagal: {e}")))
    }

    // ── 2. `dashboard_refresh` (session lock because REFRESH MV CONCURRENTLY cannot run inside tx) ──

    pub async fn run_dashboard_refresh(&self, lock_key: i64) -> Result<Option<Value>, KernelError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| KernelError::Internal(format!("acquire conn gagal: {e}")))?;
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
            .bind(lock_key)
            .fetch_one(&mut *conn)
            .await
            .map_err(|e| KernelError::Internal(format!("advisory lock dashboard gagal: {e}")))?;
        if !locked {
            return Ok(None);
        }

        let mvs = [
            "agregat_harga_harian",
            "mv_heatmap_harga",
            "mv_kpi_operasional",
            "gold_harga_harian",
        ];
        let mut refreshed = Vec::new();
        let mut errors = Vec::new();
        for mv in mvs {
            // Use SECURITY DEFINER helper `garda_segarkan_mv` (migration 000119) so least-privilege
            // DB_APP_USER (`garda_aplikasi`) can refresh materialized views without owning them.
            // A view that was never filled cannot be refreshed CONCURRENTLY.
            match sqlx::query(
                "SELECT garda_segarkan_mv($1, (SELECT ispopulated FROM pg_matviews WHERE schemaname = 'public' AND matviewname = $1))",
            )
                .bind(mv)
                .execute(&mut *conn)
                .await
            {
                Ok(_) => refreshed.push(mv),
                Err(e) => errors.push(format!("{mv}: {e}")),
            }
        }
        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(lock_key)
            .execute(&mut *conn)
            .await;

        if !errors.is_empty() {
            return Err(KernelError::Internal(format!(
                "refresh MV sebagian gagal: {}",
                errors.join("; ")
            )));
        }
        Ok(Some(json!({ "refreshed": refreshed })))
    }

    // ── 3. `kpi_hitung` (idempotent monthly recomputation) ──

    pub async fn run_kpi_hitung(&self, lock_key: i64, months: i32) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("kpi begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }
        let res = crate::kpi_ops::hitung_tx(&mut tx, months.clamp(1, 36)).await?;
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("kpi commit gagal: {e}")))?;
        Ok(Some(res))
    }

    // ── 4. `siklus_evaluasi` ──

    pub async fn run_siklus_evaluasi(&self, lock_key: i64) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("siklus begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }
        let res = self.evaluate_siklus_tx(&mut tx).await?;
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("siklus commit gagal: {e}")))?;
        Ok(Some(res))
    }

    async fn evaluate_siklus_tx(&self, tx: &mut Transaction<'_, Postgres>) -> Result<Value, KernelError> {
        let ev = siklus_engine::evaluate(tx, siklus_engine::DEFAULT_WILAYAH).await?;
        if ev.berubah {
            tracing::info!(
                dari = ev.sebelumnya.map_or("-", |s| s.as_db_str()),
                ke = ev.siklus.map_or("-", |s| s.as_db_str()),
                ringkasan = %ev.ringkasan,
                "siklus ekonomi berganti"
            );
            record_audit_tx(
                tx,
                &AuditWriteEvent {
                    aktor_id: None,
                    aktor_nama: Some("Mesin siklus".into()),
                    aktor_email: None,
                    aktor_peran: None,
                    aksi: "GANTI_SIKLUS".into(),
                    entitas: "siklus_ekonomi".into(),
                    entitas_id: siklus_engine::DEFAULT_WILAYAH.into(),
                    hasil: "BERHASIL".into(),
                    ip: None,
                    user_agent: None,
                    correlation_id: None,
                    sebelum: Some(json!({ "siklus": ev.sebelumnya })),
                    sesudah: Some(json!({ "siklus": ev.siklus, "alasan": ev.alasan })),
                    metadata: Some(json!({ "pemicu": "jadwal", "ringkasan": ev.ringkasan })),
                },
            )
            .await?;
        }
        Ok(json!({ "siklus": ev.siklus, "berubah": ev.berubah, "ringkasan": ev.ringkasan }))
    }

    // ── 5. `auth_pembersihan` ──

    pub async fn run_auth_pembersihan(
        &self,
        lock_key: i64,
        login_days: i64,
        reset_days: i64,
        batch: i64,
    ) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("auth cleanup begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }
        let b = batch.clamp(1, 100_000);
        let d_jwt = sqlx::query(
            "DELETE FROM jwt_blacklist WHERE jti IN (
                SELECT jti FROM jwt_blacklist WHERE expires_at < NOW() LIMIT $1
             )",
        )
        .bind(b)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("cleanup jwt_blacklist gagal: {e}")))?
        .rows_affected();

        let d_rt = sqlx::query(
            "DELETE FROM refresh_tokens WHERE id IN (
                SELECT id FROM refresh_tokens
                WHERE expires_at < NOW() OR (revoked_at IS NOT NULL AND revoked_at < NOW() - INTERVAL '7 days')
                LIMIT $1
             )",
        )
        .bind(b)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("cleanup refresh_tokens gagal: {e}")))?
        .rows_affected();

        let d_prt = sqlx::query(
            "DELETE FROM password_reset_tokens WHERE id IN (
                SELECT id FROM password_reset_tokens
                WHERE (expires_at < NOW() - make_interval(days => $2::int))
                   OR (used_at IS NOT NULL AND used_at < NOW() - make_interval(days => $2::int))
                LIMIT $1
             )",
        )
        .bind(b)
        .bind(reset_days.max(0) as i32)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("cleanup reset_tokens gagal: {e}")))?
        .rows_affected();

        let d_la = if login_days >= 1 {
            sqlx::query(
                "DELETE FROM login_attempts WHERE id IN (
                    SELECT id FROM login_attempts
                    WHERE attempted_at < NOW() - make_interval(days => $2::int)
                    LIMIT $1
                 )",
            )
            .bind(b)
            .bind(login_days as i32)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("cleanup login_attempts gagal: {e}")))?
            .rows_affected()
        } else {
            0
        };

        // After the sessions: devices of a session that was just deleted go too.
        let (d_push, d_notif) = bersihkan_push_tx(&mut tx, b).await?;

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("auth cleanup commit gagal: {e}")))?;
        Ok(Some(json!({
            "jwt_blacklist": d_jwt,
            "refresh_tokens": d_rt,
            "password_reset_tokens": d_prt,
            "login_attempts": d_la,
            "perangkat_push": d_push,
            "notifikasi_perangkat": d_notif,
        })))
    }

    // ── 6. `audit_partisi` (shared maintenance lock with `audit_verifikasi`) ──

    pub async fn run_audit_partisi(&self, months_ahead: i32) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("audit_partisi begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, AUDIT_MAINTENANCE_LOCK_KEY).await? {
            return Ok(None);
        }

        // Use SECURITY DEFINER helper `audit_log_siapkan_partisi` (migration 000119) so least-privilege
        // DB_APP_USER (`garda_aplikasi`) can prepare upcoming monthly partitions without DDL ownership.
        let total_months = (months_ahead.clamp(0, 24) + 1).clamp(1, 25);
        let rows: Vec<(String,)> =
            sqlx::query_as("SELECT nama FROM audit_log_siapkan_partisi(NOW(), $1) AS nama")
                .bind(total_months)
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| KernelError::Internal(format!("audit_log_siapkan_partisi gagal: {e}")))?;
        let ensured: Vec<String> = rows.into_iter().map(|(n,)| n).collect();

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("audit_partisi commit gagal: {e}")))?;
        Ok(Some(json!({ "partitions_ensured": ensured })))
    }

    // ── 7. `audit_verifikasi` (shared maintenance lock with `audit_partisi`) ──

    pub async fn run_audit_verifikasi(&self, pemicu: &str) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("audit_verifikasi begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, AUDIT_MAINTENANCE_LOCK_KEY).await? {
            return Ok(None);
        }
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("audit_verifikasi unlock gagal: {e}")))?;

        let started = Utc::now();
        let report = verify_audit_chain_live(&self.pool).await?;
        let status = if report.valid { "VALID" } else { "RUSAK" };
        let pemicu_norm = if pemicu == "MANUAL" { "MANUAL" } else { "JADWAL" };
        sqlx::query(
            "INSERT INTO audit_log_verifikasi
               (mulai, selesai, pemicu, status, jumlah_baris, jumlah_segmen, jumlah_masalah, id_awal, id_akhir, hash_akhir, masalah)
             VALUES ($1, NOW(), $2, $3, $4, $5, $6, NULLIF($7, 0), NULLIF($8, 0), decode($9, 'hex'), $10)",
        )
        .bind(started)
        .bind(pemicu_norm)
        .bind(status)
        .bind(report.jumlah_baris)
        .bind(report.jumlah_segmen)
        .bind(report.jumlah_masalah)
        .bind(report.id_awal)
        .bind(report.id_akhir)
        .bind(report.hash_akhir.as_deref())
        .bind((!report.valid).then(|| json!(report.masalah)))
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("catat audit_log_verifikasi gagal: {e}")))?;

        Ok(Some(json!({
            "status": status,
            "jumlah_baris": report.jumlah_baris,
            "jumlah_masalah": report.jumlah_masalah,
            "valid": report.valid,
        })))
    }

    /// The API's operations on the same pool, for jobs that share them.
    pub fn ops_05_10(&self) -> PgOps0510 {
        PgOps0510::new(self.pool.clone())
    }

    // ── 8. `ews` (evaluate every active rule; hand alerts written by others to the outbox too) ──

    pub async fn run_ews_job(&self, lock_key: i64) -> Result<Option<HasilEvaluasi>, KernelError> {
        // This transaction only holds the lock; every alert commits on its own.
        let mut kunci = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("ews job begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut kunci, lock_key).await? {
            return Ok(None);
        }
        let hasil = self.ops_05_10().evaluasi_ews(Utc::now()).await?;

        // The ML pipeline writes its alerts directly, so they have no outbox event yet.
        let alerts: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT a.id, a.severity::text, a.judul FROM ews_alert a
              WHERE a.status <> 'SELESAI' AND a.severity >= 'SIAGA' AND a.aturan_id IS NULL
                AND a.dibuat_pada >= now() - interval '24 hours'
              ORDER BY a.id LIMIT 100",
        )
        .fetch_all(&mut *kunci)
        .await
        .map_err(|e| KernelError::Internal(format!("ews job query gagal: {e}")))?;
        for (id, tingkat, judul) in alerts {
            picu_tindak_lanjut(&mut kunci, id, &tingkat, &judul).await?;
        }
        kunci
            .commit()
            .await
            .map_err(|e| KernelError::Internal(format!("ews job commit gagal: {e}")))?;
        Ok(Some(hasil))
    }

    // ── 9. `ingestion` (cron WIB gated by `INGEST_SCHEDULER=on`) ──

    pub async fn run_ingestion_job(
        &self,
        lock_key: i64,
        scheduler_enabled: bool,
    ) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("ingestion job begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }

        let wib = FixedOffset::east_opt(7 * 3600).expect("WIB UTC+7");
        let now_wib = wib.from_utc_datetime(&Utc::now().naive_utc());
        let rows = sqlx::query(
            "SELECT kode, jadwal_cron, status::text AS status FROM sumber_data ORDER BY kode ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("ingestion query gagal: {e}")))?;

        let sources: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                json!({
                    "kode": r.get::<String, _>("kode"),
                    "jadwal_cron": r.get::<String, _>("jadwal_cron"),
                    "status": r.get::<String, _>("status"),
                })
            })
            .collect();

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("ingestion job commit gagal: {e}")))?;
        Ok(Some(json!({
            "scheduler_enabled": scheduler_enabled,
            "wib_time": now_wib.to_rfc3339(),
            "sources": sources.len(),
        })))
    }

    // ── 10. `ml` (sync status `ml_training_cycles` & `crawl_runs`) ──

    pub async fn run_ml_job(&self, lock_key: i64) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("ml job begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }
        let latest_cycle: Option<String> = sqlx::query_scalar(
            "SELECT cycle_id FROM ml_training_cycles ORDER BY cycle_timestamp DESC LIMIT 1",
        )
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("query ml_training_cycles gagal: {e}")))?;
        let crawl_runs: i64 = sqlx::query_scalar("SELECT count(*) FROM crawl_runs")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("query crawl_runs gagal: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("ml job commit gagal: {e}")))?;
        Ok(Some(json!({ "latest_cycle": latest_cycle, "crawl_runs": crawl_runs })))
    }

    // ── 11. `prediksi` (check champion model & prediction freshness) ──

    pub async fn run_prediksi_job(&self, lock_key: i64) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("prediksi job begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }
        let total_models: i64 = sqlx::query_scalar("SELECT count(*) FROM model_registry")
            .fetch_one(&mut *tx)
            .await
            .unwrap_or(0);
        let latest_pred: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT max(dibuat_pada) FROM prediksi_harga")
                .fetch_optional(&mut *tx)
                .await
                .ok()
                .flatten();
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("prediksi job commit gagal: {e}")))?;
        Ok(Some(json!({
            "models": total_models,
            "latest_prediction_at": latest_pred.map(|d| d.to_rfc3339()),
        })))
    }

    // ── `inflasi_prediksi` ──

    pub async fn run_inflasi_prediksi(&self, lock_key: i64) -> Result<Option<Value>, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("inflasi prediksi begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Ok(None);
        }
        let res = crate::inflasi_ops::prediksi_tx(&mut tx, crate::kalender_ops::hari_ini_wib()).await?;
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("inflasi prediksi commit gagal: {e}")))?;
        Ok(Some(res))
    }

    // ── `gardactl` helpers ──

    pub async fn gardactl_ingest_list(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT kode, nama, status::text AS status, jadwal_cron, terakhir_jalan FROM sumber_data ORDER BY kode ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("gardactl ingest list gagal: {e}")))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "kode": r.get::<String, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "status": r.get::<String, _>("status"),
                    "jadwal_cron": r.get::<String, _>("jadwal_cron"),
                    "terakhir_jalan": r.get::<Option<DateTime<Utc>>, _>("terakhir_jalan"),
                })
            })
            .collect())
    }

    pub async fn gardactl_ingest_pemetaan(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT p.jenis, p.alias, p.kode_master, p.diabaikan, s.kode AS sumber_kode
             FROM pemetaan_sumber p
             JOIN sumber_data s ON s.id = p.sumber_id
             ORDER BY s.kode ASC, p.jenis ASC, p.alias ASC
             LIMIT 500",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("gardactl pemetaan gagal: {e}")))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "sumber_kode": r.get::<String, _>("sumber_kode"),
                    "jenis": r.get::<String, _>("jenis"),
                    "alias": r.get::<String, _>("alias"),
                    "kode_master": r.get::<Option<String>, _>("kode_master"),
                    "diabaikan": r.get::<bool, _>("diabaikan"),
                })
            })
            .collect())
    }

    pub async fn gardactl_master_summary(&self) -> Result<Value, KernelError> {
        let prov: i64 = sqlx::query_scalar("SELECT count(*) FROM provinsi").fetch_one(&self.pool).await.unwrap_or(0);
        let kab: i64 = sqlx::query_scalar("SELECT count(*) FROM kabupaten").fetch_one(&self.pool).await.unwrap_or(0);
        let kec: i64 = sqlx::query_scalar("SELECT count(*) FROM kecamatan").fetch_one(&self.pool).await.unwrap_or(0);
        let pasar: i64 = sqlx::query_scalar("SELECT count(*) FROM pasar").fetch_one(&self.pool).await.unwrap_or(0);
        let kom: i64 = sqlx::query_scalar("SELECT count(*) FROM komoditas").fetch_one(&self.pool).await.unwrap_or(0);
        Ok(json!({
            "provinsi": prov,
            "kabupaten": kab,
            "kecamatan": kec,
            "pasar": pasar,
            "komoditas": kom,
        }))
    }

    pub async fn verify_seed_state_locked(&self, lock_key: i64) -> Result<i64, KernelError> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("seed begin gagal: {e}")))?;
        if !try_advisory_xact_lock(&mut tx, lock_key).await? {
            return Err(KernelError::Conflict(
                "seeder lain sedang memegang advisory lock".into(),
            ));
        }
        let roles_count: i64 = sqlx::query_scalar("SELECT count(*) FROM roles")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("seed roles query gagal: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("seed commit gagal: {e}")))?;
        Ok(roles_count)
    }
}

pub(crate) fn deterministic_event_uuid(kind: &str, id: i64) -> Uuid {
    let mut h = Sha256::new();
    h.update(b"garda-outbox-v1:");
    h.update(kind.as_bytes());
    h.update(b":");
    h.update(id.to_be_bytes());
    let d = h.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&d[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x50;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goose_up_extractor_and_backoff_math() {
        let sql = "-- +goose Up\nCREATE TABLE a(id int);\n-- +goose Down\nDROP TABLE a;\n";
        assert_eq!(extract_goose_up_sql(sql).trim(), "CREATE TABLE a(id int);");
        assert_eq!(outbox_retry_backoff_secs(0), 5);
        assert_eq!(outbox_retry_backoff_secs(1), 10);
        assert_eq!(outbox_retry_backoff_secs(6), 300);
        assert_eq!(outbox_retry_backoff_secs(99), 300);
        assert_eq!(
            deterministic_event_uuid("ews-alert", 42),
            deterministic_event_uuid("ews-alert", 42)
        );
        assert_ne!(
            deterministic_event_uuid("ews-alert", 42),
            deterministic_event_uuid("ews-alert", 43)
        );
    }
}

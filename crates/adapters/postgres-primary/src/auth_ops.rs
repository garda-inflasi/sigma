//! Live authentication & session SQLx operations (`01-auth.md`):
//! lockout (`kunci_login` by SHA-256 `email_hash`), atomic refresh rotation with reuse detection,
//! and session revocation across PostgreSQL `refresh_tokens`.

use chrono::{DateTime, Duration, Utc};
use kernel::KernelError;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};

pub const MAX_LOGIN_FAILURES: i32 = 5;
pub const LOCKOUT_SECS: i64 = 15 * 60;

#[derive(Debug, Clone)]
pub struct RefreshRotationResult {
    pub user_id: Uuid,
    pub family_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct PgAuthOps {
    pool: PgPool,
}

impl PgAuthOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn check_lockout_remaining_secs(&self, email_hash: &str) -> Result<Option<u64>, KernelError> {
        let until: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT terkunci_sampai FROM kunci_login WHERE email_hash = $1 LIMIT 1",
        )
        .bind(email_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("cek lockout: {e}")))?
        .flatten();

        if let Some(u) = until {
            let now = Utc::now();
            if u > now {
                return Ok(Some((u - now).num_seconds().max(1) as u64));
            }
        }
        Ok(None)
    }

    pub async fn record_failed_login(&self, email_hash: &str) -> Result<(), KernelError> {
        let now = Utc::now();
        let lock_until = now + Duration::seconds(LOCKOUT_SECS);
        sqlx::query(
            "INSERT INTO kunci_login (email_hash, gagal, jendela_mulai, terkunci_sampai, diperbarui_pada)
             VALUES ($1, 1, $2, NULL, $2)
             ON CONFLICT (email_hash) DO UPDATE SET
               gagal = CASE
                 WHEN kunci_login.terkunci_sampai IS NOT NULL AND kunci_login.terkunci_sampai <= $2 THEN 1
                 ELSE kunci_login.gagal + 1
               END,
               terkunci_sampai = CASE
                 WHEN (CASE WHEN kunci_login.terkunci_sampai IS NOT NULL AND kunci_login.terkunci_sampai <= $2 THEN 1 ELSE kunci_login.gagal + 1 END) >= $3
                 THEN $4
                 ELSE kunci_login.terkunci_sampai
               END,
               diperbarui_pada = $2",
        )
        .bind(email_hash)
        .bind(now)
        .bind(MAX_LOGIN_FAILURES)
        .bind(lock_until)
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("catat gagal login: {e}")))?;
        Ok(())
    }

    pub async fn clear_lockout(&self, email_hash: &str) -> Result<(), KernelError> {
        sqlx::query("DELETE FROM kunci_login WHERE email_hash = $1")
            .bind(email_hash)
            .execute(&self.pool)
            .await
            .map_err(|e| KernelError::Internal(format!("hapus lockout: {e}")))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_session_with_audit(
        &self,
        user_id: Uuid,
        nama: &str,
        email: &str,
        role: &str,
        refresh_token_hash: &str,
        ip: Option<&str>,
        user_agent: Option<&str>,
        ttl_hours: i64,
    ) -> Result<Uuid, KernelError> {
        let now = Utc::now();
        let family_id = Uuid::new_v4();
        let expires_at = now + Duration::hours(ttl_hours);

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("begin tx login: {e}")))?;

        sqlx::query(
            "INSERT INTO refresh_tokens
               (user_id, token_hash, family_id, ip, user_agent, expires_at, created_at, session_started_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $7)",
        )
        .bind(user_id)
        .bind(refresh_token_hash)
        .bind(family_id)
        .bind(ip)
        .bind(user_agent)
        .bind(expires_at)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("simpan refresh token: {e}")))?;

        sqlx::query("UPDATE pengguna SET terakhir_masuk = $1 WHERE id = $2")
            .bind(now)
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("update terakhir_masuk: {e}")))?;

        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(user_id),
                aktor_nama: Some(nama.into()),
                aktor_email: Some(email.into()),
                aktor_peran: Some(role.into()),
                aksi: "LOGIN".into(),
                entitas: "pengguna".into(),
                entitas_id: user_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: ip.map(ToOwned::to_owned),
                user_agent: user_agent.map(ToOwned::to_owned),
                correlation_id: None,
                sebelum: None,
                sesudah: None,
                metadata: Some(serde_json::json!({ "engine": "apiv2-rust", "sid": family_id.to_string() })),
            },
        )
        .await?;

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("commit login: {e}")))?;
        Ok(family_id)
    }

    /// Atomic refresh token rotation with **reuse detection**: if a previously rotated token is
    /// presented again, the ENTIRE `family_id` is revoked immediately and `Unauthorized` returned.
    pub async fn rotate_refresh_token(
        &self,
        old_hash: &str,
        new_hash: &str,
        ttl_hours: i64,
    ) -> Result<RefreshRotationResult, KernelError> {
        let now = Utc::now();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("begin tx refresh: {e}")))?;

        let row = sqlx::query(
            "SELECT id, user_id, family_id, expires_at, revoked_at, rotated_at
               FROM refresh_tokens
              WHERE token_hash = $1
              FOR UPDATE",
        )
        .bind(old_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("cari refresh token: {e}")))?;

        let Some(r) = row else {
            return Err(KernelError::Unauthorized("refresh token tidak dikenal".into()));
        };

        let id: i64 = r.get("id");
        let user_id: Uuid = r.get("user_id");
        let family_id: Uuid = r.get("family_id");
        let expires_at: DateTime<Utc> = r.get("expires_at");
        let revoked_at: Option<DateTime<Utc>> = r.get("revoked_at");
        let rotated_at: Option<DateTime<Utc>> = r.get("rotated_at");

        if rotated_at.is_some() {
            // Reuse attack detected -> revoke entire session family immediately!
            sqlx::query("UPDATE refresh_tokens SET revoked_at = $1 WHERE family_id = $2 AND revoked_at IS NULL")
                .bind(now)
                .bind(family_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| KernelError::Internal(format!("revoke reuse family: {e}")))?;
            tx.commit()
                .await
                .map_err(|e| KernelError::Internal(format!("commit reuse revoke: {e}")))?;
            return Err(KernelError::Unauthorized(
                "reuse refresh token terdeteksi; seluruh sesi dicabut".into(),
            ));
        }
        if revoked_at.is_some() || expires_at <= now {
            return Err(KernelError::Unauthorized(
                "refresh token telah dicabut atau kedaluwarsa".into(),
            ));
        }

        sqlx::query("UPDATE refresh_tokens SET rotated_at = $1, last_used_at = $1 WHERE id = $2")
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("tandai rotated: {e}")))?;

        sqlx::query(
            "INSERT INTO refresh_tokens (user_id, token_hash, family_id, expires_at, created_at, session_started_at)
             VALUES ($1, $2, $3, $4, $5, $5)",
        )
        .bind(user_id)
        .bind(new_hash)
        .bind(family_id)
        .bind(now + Duration::hours(ttl_hours))
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("simpan refresh baru: {e}")))?;

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("commit refresh: {e}")))?;
        Ok(RefreshRotationResult { user_id, family_id })
    }

    pub async fn revoke_family(&self, family_id: Uuid, owner_id: Option<Uuid>) -> Result<u64, KernelError> {
        let now = Utc::now();
        let res = match owner_id {
            Some(uid) => {
                sqlx::query(
                    "UPDATE refresh_tokens SET revoked_at = $1 WHERE family_id = $2 AND user_id = $3 AND revoked_at IS NULL",
                )
                .bind(now)
                .bind(family_id)
                .bind(uid)
                .execute(&self.pool)
                .await
            }
            None => {
                sqlx::query(
                    "UPDATE refresh_tokens SET revoked_at = $1 WHERE family_id = $2 AND revoked_at IS NULL",
                )
                .bind(now)
                .bind(family_id)
                .execute(&self.pool)
                .await
            }
        }
        .map_err(|e| KernelError::Internal(format!("revoke family: {e}")))?;
        Ok(res.rows_affected())
    }

    pub async fn revoke_all_for_user(&self, user_id: Uuid, except_family: Option<Uuid>) -> Result<Vec<Uuid>, KernelError> {
        let now = Utc::now();
        let rows: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE refresh_tokens
                SET revoked_at = $1
              WHERE user_id = $2
                AND revoked_at IS NULL
                AND ($3::uuid IS NULL OR family_id <> $3)
              RETURNING family_id",
        )
        .bind(now)
        .bind(user_id)
        .bind(except_family)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("revoke all user sessions: {e}")))?;
        Ok(rows)
    }

    // ── Password Reset & Account Activation (`01-auth.md`) ──────────────────

    /// Create a 60-minute password reset token row (storing SHA-256 `token_hash` only).
    /// Returns `Ok(Some((user_id, nama, email)))` when an active account exists, else `Ok(None)`.
    pub async fn create_password_reset_token(
        &self,
        email: &str,
        token_hash: &str,
        ttl_mins: i64,
    ) -> Result<Option<(Uuid, String, String)>, KernelError> {
        let user = sqlx::query(
            "SELECT id, nama, email FROM pengguna
              WHERE LOWER(email) = LOWER($1) AND status = 'AKTIF'
              LIMIT 1",
        )
        .bind(email.trim())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("cari user reset password: {e}")))?;
        let Some(u) = user else {
            return Ok(None);
        };
        let uid: Uuid = u.get("id");
        let nama: String = u.get("nama");
        let email_val: String = u.get("email");
        let expires_at = Utc::now() + Duration::minutes(ttl_mins.clamp(5, 120));

        sqlx::query(
            "INSERT INTO password_reset_tokens (user_id, token_hash, expires_at)
             VALUES ($1, $2, $3)",
        )
        .bind(uid)
        .bind(token_hash)
        .bind(expires_at)
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("simpan reset token: {e}")))?;

        Ok(Some((uid, nama, email_val)))
    }

    /// Atomically consume a reset token, update password hash, clear `wajib_ganti_password`,
    /// revoke ALL active refresh token families, and record `RESET_PASSWORD` audit log.
    pub async fn consume_password_reset_token_tx(
        &self,
        token_hash: &str,
        new_pw_hash: &str,
        ip: Option<&str>,
    ) -> Result<(Uuid, Vec<Uuid>), KernelError> {
        let now = Utc::now();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("begin tx reset password: {e}")))?;

        let row = sqlx::query(
            "SELECT id, user_id, expires_at, used_at
               FROM password_reset_tokens
              WHERE token_hash = $1
              FOR UPDATE",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("cari reset token: {e}")))?;

        let Some(r) = row else {
            return Err(KernelError::Unauthorized("token reset tidak valid".into()));
        };
        let tok_id: i64 = r.get("id");
        let user_id: Uuid = r.get("user_id");
        let expires_at: DateTime<Utc> = r.get("expires_at");
        let used_at: Option<DateTime<Utc>> = r.get("used_at");
        if used_at.is_some() || expires_at <= now {
            return Err(KernelError::Unauthorized(
                "token reset sudah digunakan atau kedaluwarsa".into(),
            ));
        }

        sqlx::query("UPDATE password_reset_tokens SET used_at = $1 WHERE id = $2")
            .bind(now)
            .bind(tok_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("tandai reset token terpakai: {e}")))?;

        sqlx::query(
            "UPDATE pengguna
                SET password_hash = $2,
                    wajib_ganti_password = false,
                    password_diubah_pada = $3,
                    diupdate_pada = $3
              WHERE id = $1",
        )
        .bind(user_id)
        .bind(new_pw_hash)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("update password reset: {e}")))?;

        let revoked_families: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE refresh_tokens
                SET revoked_at = $1
              WHERE user_id = $2 AND revoked_at IS NULL
              RETURNING family_id",
        )
        .bind(now)
        .bind(user_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("revoke sesi reset password: {e}")))?;

        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(user_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "RESET_PASSWORD".into(),
                entitas: "pengguna".into(),
                entitas_id: user_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: ip.map(ToOwned::to_owned),
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: None,
                metadata: Some(serde_json::json!({ "revoked_families": revoked_families.len() })),
            },
        )
        .await?;

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("commit reset password: {e}")))?;
        Ok((user_id, revoked_families))
    }

    /// Atomically activate an invited account using `undangan_pengguna` token hash.
    pub async fn activate_invitation_tx(
        &self,
        token_hash: &str,
        new_pw_hash: &str,
        ip: Option<&str>,
    ) -> Result<Uuid, KernelError> {
        let now = Utc::now();
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| KernelError::Internal(format!("begin tx aktivasi: {e}")))?;

        let row = sqlx::query(
            "SELECT id, user_id, expires_at, used_at, dicabut_pada
               FROM undangan_pengguna
              WHERE token_hash = $1
              FOR UPDATE",
        )
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("cari undangan: {e}")))?;

        let Some(r) = row else {
            return Err(KernelError::Unauthorized("token aktivasi tidak valid".into()));
        };
        let inv_id: i64 = r.get("id");
        let user_id: Uuid = r.get("user_id");
        let expires_at: DateTime<Utc> = r.get("expires_at");
        let used_at: Option<DateTime<Utc>> = r.get("used_at");
        let revoked_at: Option<DateTime<Utc>> = r.get("dicabut_pada");
        if used_at.is_some() || revoked_at.is_some() || expires_at <= now {
            return Err(KernelError::Unauthorized(
                "undangan sudah digunakan, dicabut, atau kedaluwarsa".into(),
            ));
        }

        sqlx::query("UPDATE undangan_pengguna SET used_at = $1 WHERE id = $2")
            .bind(now)
            .bind(inv_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("tandai undangan dipakai: {e}")))?;

        sqlx::query(
            "UPDATE pengguna
                SET password_hash = $2,
                    status = 'AKTIF',
                    wajib_ganti_password = false,
                    password_diubah_pada = $3,
                    diupdate_pada = $3
              WHERE id = $1",
        )
        .bind(user_id)
        .bind(new_pw_hash)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("aktifkan pengguna: {e}")))?;

        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(user_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "AKTIVASI_AKUN".into(),
                entitas: "pengguna".into(),
                entitas_id: user_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: ip.map(ToOwned::to_owned),
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(serde_json::json!({ "status": "AKTIF" })),
                metadata: None,
            },
        )
        .await?;

        tx.commit()
            .await
            .map_err(|e| KernelError::Internal(format!("commit aktivasi: {e}")))?;
        Ok(user_id)
    }

    // ── Google OIDC SSO PKCE State (`01-auth.md`) ───────────────────────────

    pub async fn create_sso_state(
        &self,
        state_hash: &str,
        binding_hash: &str,
        provider: &str,
        nonce: &str,
        code_verifier: &str,
        ttl_mins: i64,
    ) -> Result<(), KernelError> {
        let expires_at = Utc::now() + Duration::minutes(ttl_mins.clamp(2, 30));
        sqlx::query(
            "INSERT INTO sso_login_state (state_hash, binding_hash, provider, nonce, code_verifier, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(state_hash)
        .bind(binding_hash)
        .bind(provider)
        .bind(nonce)
        .bind(code_verifier)
        .bind(expires_at)
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("simpan sso state: {e}")))?;
        Ok(())
    }

    /// Consume SSO state atomically (single-use anti-CSRF / anti-replay).
    pub async fn consume_sso_state(
        &self,
        state_hash: &str,
    ) -> Result<Option<(String, String)>, KernelError> {
        let row = sqlx::query(
            "DELETE FROM sso_login_state
              WHERE state_hash = $1 AND expires_at > NOW()
              RETURNING nonce, code_verifier",
        )
        .bind(state_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("konsumsi sso state: {e}")))?;
        Ok(row.map(|r| (r.get("nonce"), r.get("code_verifier"))))
    }

    pub async fn find_user_for_sso(
        &self,
        email: &str,
    ) -> Result<Option<(Uuid, String, String, String, bool, bool, bool, Option<String>, Option<String>)>, KernelError> {
        let row = sqlx::query(
            "SELECT id, nama, email, peran::text AS peran,
                    wajib_ganti_password, mfa_aktif, mfa_wajib, lembaga, kabupaten_kode
               FROM pengguna
              WHERE LOWER(email) = LOWER($1) AND status = 'AKTIF'
              LIMIT 1",
        )
        .bind(email.trim())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("cari user sso: {e}")))?;
        Ok(row.map(|r| {
            (
                r.get("id"),
                r.get("nama"),
                r.get("email"),
                r.get("peran"),
                r.get("wajib_ganti_password"),
                r.get("mfa_aktif"),
                r.get("mfa_wajib"),
                r.get("lembaga"),
                r.get("kabupaten_kode"),
            )
        }))
    }

    pub async fn link_sso_subject(
        &self,
        user_id: Uuid,
        provider: &str,
        subject: &str,
    ) -> Result<(), KernelError> {
        sqlx::query(
            "UPDATE pengguna
                SET sso_provider = $2,
                    sso_subject = $3,
                    sso_terhubung_pada = COALESCE(sso_terhubung_pada, NOW()),
                    diupdate_pada = NOW()
              WHERE id = $1",
        )
        .bind(user_id)
        .bind(provider)
        .bind(subject)
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("tautkan sso subject: {e}")))?;
        Ok(())
    }

    // ── MFA TOTP Replay Protection & Backup Codes (`01-auth.md`, `19-profil.md`) ──

    pub async fn get_mfa_state(
        &self,
        user_id: Uuid,
    ) -> Result<Option<(bool, Option<String>, i64)>, KernelError> {
        let row = sqlx::query(
            "SELECT mfa_aktif, mfa_secret, COALESCE(mfa_langkah_terakhir, 0) AS last_step
               FROM pengguna WHERE id = $1 LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("baca state mfa: {e}")))?;
        Ok(row.map(|r| {
            (
                r.get("mfa_aktif"),
                r.get("mfa_secret"),
                r.get("last_step"),
            )
        }))
    }

    /// Update `mfa_langkah_terakhir` only if strictly advancing (prevents TOTP replay races).
    pub async fn record_mfa_step(&self, user_id: Uuid, step: i64) -> Result<bool, KernelError> {
        let res = sqlx::query(
            "UPDATE pengguna
                SET mfa_langkah_terakhir = $2, diupdate_pada = NOW()
              WHERE id = $1 AND COALESCE(mfa_langkah_terakhir, 0) < $2",
        )
        .bind(user_id)
        .bind(step)
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("catat step mfa: {e}")))?;
        Ok(res.rows_affected() > 0)
    }

    /// Id the account had before user ids became UUIDs (migration 110), if any.
    pub async fn legacy_user_id(&self, user_id: Uuid) -> Result<Option<String>, KernelError> {
        sqlx::query_scalar("SELECT id_lama FROM pengguna_id_lama WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| KernelError::Internal(format!("baca id lama pengguna: {e}")))
    }

    /// Atomically consume a single unused backup code hash.
    pub async fn consume_backup_code(&self, user_id: Uuid, code_hash: &str) -> Result<bool, KernelError> {
        let res = sqlx::query(
            "UPDATE mfa_kode_cadangan
                SET dipakai_pada = NOW()
              WHERE id = (
                  SELECT id FROM mfa_kode_cadangan
                   WHERE user_id = $1 AND kode_hash = $2 AND dipakai_pada IS NULL
                   LIMIT 1
                   FOR UPDATE SKIP LOCKED
              )",
        )
        .bind(user_id)
        .bind(code_hash)
        .execute(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("konsumsi backup code: {e}")))?;
        Ok(res.rows_affected() > 0)
    }
}

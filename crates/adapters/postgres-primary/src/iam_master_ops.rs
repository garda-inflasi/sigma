//! Live SQLx operations for RBAC catalog check (`00`/`02`), Admin IAM mutations (`02`),
//! Audit CSV export (`03`), and Master-data versions/proposals/SoD/direct CRUD (`04`).

use backoffice::{MANAGE_USERS_PERMISSION, ensure_not_last_user_manager, sanitize_csv_cell, verify_catalog};
use chrono::{DateTime, Duration, Utc};
use kernel::{
    KernelError, Principal, has_csv_formula_prefix, mask_ip_partial, mask_phone,
    reject_markup_or_script, reject_unsafe_chars,
};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};

/// Verify `backoffice::ALL_PERMISSIONS` (36) matches PostgreSQL `permissions` table.
pub async fn verify_catalog_against_db(pool: &PgPool) -> Result<(), KernelError> {
    let codes: Vec<String> = sqlx::query_scalar("SELECT nama FROM permissions ORDER BY nama")
        .fetch_all(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("baca katalog izin DB: {e}")))?;
    verify_catalog(&codes).map_err(|diff| {
        KernelError::Validation(format!(
            "katalog izin DB tidak cocok kode Rust: hilang={:?}, berlebih={:?}",
            diff.missing_in_target, diff.extra_in_target
        ))
    })
}

/// Check whether the current DB role possesses UPDATE/DELETE privileges on `audit_log`.
pub async fn check_audit_log_privileges(pool: &PgPool) -> (bool, bool) {
    let row = sqlx::query(
        "SELECT has_table_privilege(current_user, 'audit_log', 'UPDATE') AS can_update,
                has_table_privilege(current_user, 'audit_log', 'DELETE') AS can_delete",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    row.map(|r| (r.get("can_update"), r.get("can_delete")))
        .unwrap_or((false, false))
}

#[derive(Debug, Clone)]
pub struct PgAdminMasterOps {
    pool: PgPool,
}

impl PgAdminMasterOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ── IAM Users & Permissions (02) ────────────────────────────────────────

    pub async fn get_user_by_id(&self, id: Uuid) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT p.id::text AS id, p.nama, p.email, p.peran::text AS peran, p.lapis::text AS lapis,
                    p.lembaga, p.kabupaten_kode, p.status::text AS status, p.mfa_aktif, p.telepon,
                    p.terakhir_masuk, p.dibuat_pada, kl.terkunci_sampai
               FROM pengguna p
               LEFT JOIN kunci_login kl
                 ON kl.email_hash = encode(sha256(convert_to(LOWER(TRIM(p.email)), 'UTF8')), 'hex')
                AND kl.terkunci_sampai > NOW()
              WHERE p.id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("get user: {e}")))?;

        Ok(row.map(|r| {
            let tel: Option<String> = r.get("telepon");
            let peran_val: String = r.get("peran");
            let mut obj = json!({
                "id": r.get::<String, _>("id"),
                "nama": r.get::<String, _>("nama"),
                "email": r.get::<String, _>("email"),
                "peran": peran_val,
                "role": peran_val,
                "lapis": r.get::<String, _>("lapis"),
                "lembaga": r.get::<Option<String>, _>("lembaga"),
                "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                "status": r.get::<String, _>("status"),
                "mfa_aktif": r.get::<bool, _>("mfa_aktif"),
                "telepon": tel.as_deref().map(mask_phone),
                "terakhir_masuk": r.get::<Option<DateTime<Utc>>, _>("terakhir_masuk"),
                "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
            });
            if let Some(lock_until) = r.get::<Option<DateTime<Utc>>, _>("terkunci_sampai")
                && let Some(m) = obj.as_object_mut()
            {
                m.insert("terkunci_sampai".into(), json!(lock_until));
            }
            obj
        }))
    }

    pub async fn unlock_account_by_user_id(&self, target_id: Uuid, actor_id: Option<Uuid>, actor_role: &str) -> Result<bool, KernelError> {
        self.unlock_account_with_principal(target_id, actor_id, actor_role, None).await
    }

    pub async fn unlock_account_with_principal(
        &self,
        target_id: Uuid,
        actor_id: Option<Uuid>,
        actor_role: &str,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let email: Option<String> = sqlx::query_scalar("SELECT email FROM pengguna WHERE id = $1")
            .bind(target_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| KernelError::Internal(format!("cari email user: {e}")))?;
        let Some(email) = email else { return Ok(false); };
        let email_hash = sha256_lower(&email);

        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        sqlx::query("DELETE FROM kunci_login WHERE email_hash = $1")
            .bind(&email_hash)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;

        let event = AuditWriteEvent {
            aktor_id: actor_id,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: Some(actor_role.into()),
            aksi: "BUKA_KUNCI_AKUN".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: None,
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(true)
    }

    pub async fn list_user_direct_permissions(&self, target_id: Uuid) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT up.permission_nama,
                    COALESCE(pr.deskripsi, '') AS deskripsi,
                    COALESCE(pr.kelompok, '') AS kelompok,
                    up.berlaku_sampai,
                    COALESCE(up.alasan, '') AS alasan,
                    up.diberikan_oleh::text AS diberikan_oleh,
                    p.nama AS diberikan_oleh_nama,
                    up.diberikan_pada
               FROM user_permissions up
               LEFT JOIN permissions pr ON pr.nama = up.permission_nama
               LEFT JOIN pengguna p ON p.id = up.diberikan_oleh
              WHERE up.pengguna_id = $1
              ORDER BY up.permission_nama",
        )
        .bind(target_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("list user perms: {e}")))?;

        let now = Utc::now();
        Ok(rows
            .into_iter()
            .map(|r| {
                let perm: String = r.get("permission_nama");
                let exp: Option<DateTime<Utc>> = r.get("berlaku_sampai");
                let aktif = exp.map(|d| d > now).unwrap_or(true);
                json!({
                    "izin": perm,
                    "permission": perm,
                    "deskripsi": r.get::<String, _>("deskripsi"),
                    "kelompok": r.get::<String, _>("kelompok"),
                    "aktif": aktif,
                    "berlaku_sampai": exp,
                    "alasan": r.get::<String, _>("alasan"),
                    "diberikan_oleh": r.get::<Option<String>, _>("diberikan_oleh"),
                    "diberikan_oleh_nama": r.get::<Option<String>, _>("diberikan_oleh_nama"),
                    "diberikan_pada": r.get::<DateTime<Utc>, _>("diberikan_pada"),
                })
            })
            .collect())
    }

    pub async fn grant_user_permission_tx(
        &self,
        target_id: Uuid,
        permission: &str,
        alasan: &str,
        actor_id: Option<Uuid>,
        berlaku_sampai: Option<DateTime<Utc>>,
    ) -> Result<(), KernelError> {
        self.grant_user_permission_with_principal(
            target_id,
            permission,
            alasan,
            actor_id,
            berlaku_sampai,
            None,
        )
        .await
    }

    pub async fn grant_user_permission_with_principal(
        &self,
        target_id: Uuid,
        permission: &str,
        alasan: &str,
        actor_id: Option<Uuid>,
        berlaku_sampai: Option<DateTime<Utc>>,
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        sqlx::query(
            "INSERT INTO user_permissions (pengguna_id, permission_nama, berlaku_sampai, alasan, diberikan_oleh, diberikan_pada)
             VALUES ($1, $2, $3, $4, $5, NOW())
             ON CONFLICT (pengguna_id, permission_nama) DO UPDATE SET
               berlaku_sampai = EXCLUDED.berlaku_sampai,
               alasan = EXCLUDED.alasan,
               diberikan_oleh = EXCLUDED.diberikan_oleh,
               diberikan_pada = NOW()",
        )
        .bind(target_id)
        .bind(permission)
        .bind(berlaku_sampai)
        .bind(alasan)
        .bind(actor_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Validation(format!("gagal memberi izin '{permission}': {e}")))?;

        let event = AuditWriteEvent {
            aktor_id: actor_id,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BERI_IZIN_LANGSUNG".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "permission": permission, "alasan": alasan })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(())
    }

    pub async fn revoke_user_permission_tx(
        &self,
        target_id: Uuid,
        permission: &str,
        actor_id: Option<Uuid>,
    ) -> Result<bool, KernelError> {
        self.revoke_user_permission_with_principal(target_id, permission, actor_id, None)
            .await
    }

    pub async fn revoke_user_permission_with_principal(
        &self,
        target_id: Uuid,
        permission: &str,
        actor_id: Option<Uuid>,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let res = sqlx::query(
            "DELETE FROM user_permissions WHERE pengguna_id = $1 AND permission_nama = $2",
        )
        .bind(target_id)
        .bind(permission)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        if res.rows_affected() > 0 {
            if permission == MANAGE_USERS_PERMISSION {
                let remaining = count_active_user_managers_tx(&mut tx).await?;
                ensure_not_last_user_manager(remaining)?;
            }
            let event = AuditWriteEvent {
                aktor_id: actor_id,
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "CABUT_IZIN_LANGSUNG".into(),
                entitas: "pengguna".into(),
                entitas_id: target_id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: Some(json!({ "permission": permission })),
                sesudah: None,
                metadata: None,
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(res.rows_affected() > 0)
    }

    // ── Complete IAM Mutations (`02-pengguna-rbac.md`) ──────────────────────

    #[allow(clippy::too_many_arguments)]
    pub async fn create_user_tx(
        &self,
        requested_id: Option<Uuid>,
        nama: &str,
        email: &str,
        role: &str,
        lembaga: &str,
        kabupaten_kode: Option<&str>,
        telepon: Option<&str>,
        password_hash: Option<&str>,
        status: &str,
        principal: Option<&Principal>,
    ) -> Result<Uuid, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let lapis: String = sqlx::query_scalar("SELECT lapis::text FROM roles WHERE kunci::text = $1 LIMIT 1")
            .bind(role)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("cek role '{role}': {e}")))?
            .ok_or_else(|| KernelError::Validation(format!("peran '{role}' tidak dikenal")))?;

        let email_norm = email.trim().to_ascii_lowercase();
        let new_id = requested_id.unwrap_or_else(Uuid::new_v4);
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO pengguna
               (id, nama, email, password_hash, peran, lapis, lembaga, kabupaten_kode, telepon, status, wajib_ganti_password)
             VALUES ($1, $2, $3, $4, $5::peran, $6::lapis, $7, $8, $9, $10::status_akun, $11)
             RETURNING id",
        )
        .bind(new_id)
        .bind(nama.trim())
        .bind(&email_norm)
        .bind(password_hash)
        .bind(role)
        .bind(&lapis)
        .bind(lembaga.trim())
        .bind(kabupaten_kode)
        .bind(telepon)
        .bind(status)
        .bind(password_hash.is_some())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                KernelError::Conflict(format!("email '{email_norm}' sudah terdaftar"))
            }
            _ => KernelError::Validation(format!("gagal membuat pengguna: {e}")),
        })?;

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "CREATE_USER".into(),
            entitas: "pengguna".into(),
            entitas_id: uid.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({
                "email": email_norm,
                "peran": role,
                "status": status,
                "telepon": telepon.map(mask_phone),
            })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(uid)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_user_tx(
        &self,
        target_id: Uuid,
        nama: Option<&str>,
        lembaga: Option<&str>,
        kabupaten_kode: Option<&str>,
        status: Option<&str>,
        telepon: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let (ok, _) = self
            .update_user_full_tx(
                target_id,
                nama,
                None,
                None,
                None,
                lembaga,
                kabupaten_kode,
                status,
                telepon,
                principal,
            )
            .await?;
        Ok(ok)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_user_full_tx(
        &self,
        target_id: Uuid,
        nama: Option<&str>,
        email: Option<&str>,
        peran: Option<&str>,
        lapis: Option<&str>,
        lembaga: Option<&str>,
        kabupaten_kode: Option<&str>,
        status: Option<&str>,
        telepon: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<(bool, Vec<Uuid>), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| {
            tracing::error!(error = %e, "update_user_begin failed");
            KernelError::Internal("gagal memulai transaksi pembaruan pengguna".into())
        })?;
        let old = sqlx::query(
            "SELECT nama, email, lembaga, kabupaten_kode, status::text AS status, telepon, peran::text AS peran, lapis::text AS lapis
               FROM pengguna WHERE id = $1 FOR UPDATE",
        )
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "update_user_lock failed");
            KernelError::Internal("gagal membaca data pengguna".into())
        })?;
        let Some(old) = old else { return Ok((false, vec![])); };
        let old_status: String = old.get("status");
        let old_role: String = old.get("peran");
        let old_email: String = old.get("email");
        let old_lapis: String = old.get("lapis");

        let clean_email = email
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        if let Some(ref em) = clean_email
            && !em.contains('@')
        {
            return Err(KernelError::Validation("format email tidak valid".into()));
        }

        let resolved_lapis = if let Some(role_req) = peran.map(str::trim).filter(|s| !s.is_empty()) {
            let db_lapis: String = sqlx::query_scalar(
                "SELECT lapis::text FROM roles WHERE kunci::text = $1 LIMIT 1",
            )
            .bind(role_req)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "update_user_role_lookup failed");
                KernelError::Internal("gagal memvalidasi peran pengguna".into())
            })?
            .ok_or_else(|| KernelError::Validation(format!("peran '{role_req}' tidak dikenal")))?;
            Some(lapis.map(str::to_string).unwrap_or(db_lapis))
        } else {
            lapis.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
        };

        let role_clean = peran.map(str::trim).filter(|s| !s.is_empty());
        let status_clean = status.map(str::trim).filter(|s| !s.is_empty());

        sqlx::query(
            "UPDATE pengguna
                SET nama = COALESCE($2, nama),
                    email = COALESCE($3, email),
                    peran = COALESCE($4::peran, peran),
                    lapis = COALESCE($5::lapis, lapis),
                    lembaga = COALESCE($6, lembaga),
                    kabupaten_kode = COALESCE($7, kabupaten_kode),
                    status = COALESCE($8::status_akun, status),
                    telepon = COALESCE($9, telepon),
                    diupdate_pada = NOW()
              WHERE id = $1",
        )
        .bind(target_id)
        .bind(nama)
        .bind(clean_email.as_deref())
        .bind(role_clean)
        .bind(resolved_lapis.as_deref())
        .bind(lembaga)
        .bind(kabupaten_kode)
        .bind(status_clean)
        .bind(telepon)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "update_user_exec failed");
            match e {
                sqlx::Error::Database(ref db_err) if db_err.code().as_deref() == Some("23505") => {
                    KernelError::Conflict("email sudah terdaftar".into())
                }
                sqlx::Error::Database(ref db_err)
                    if matches!(db_err.code().as_deref(), Some("22P02" | "23514" | "23503")) =>
                {
                    KernelError::Validation("data pembaruan pengguna tidak valid".into())
                }
                _ => KernelError::Internal("gagal memperbarui pengguna".into()),
            }
        })?;

        let role_changed = role_clean.is_some_and(|r| r != old_role);
        let deactivated = status_clean.is_some_and(|st| st != "AKTIF" && old_status == "AKTIF");

        if deactivated || role_changed {
            let remaining = count_active_user_managers_tx(&mut tx).await?;
            ensure_not_last_user_manager(remaining)?;
        }

        let mut revoked_fids = Vec::new();
        if deactivated || role_changed {
            revoked_fids = sqlx::query_scalar(
                "UPDATE refresh_tokens SET revoked_at = NOW()
                  WHERE user_id = $1 AND revoked_at IS NULL
                  RETURNING family_id",
            )
            .bind(target_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "update_user_revoke failed");
                KernelError::Internal("gagal mencabut sesi lama pengguna".into())
            })?;
        }

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "UPDATE_USER".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({
                "email": old_email,
                "status": old_status,
                "peran": old_role,
                "lapis": old_lapis,
                "telepon": old.get::<Option<String>, _>("telepon").as_deref().map(mask_phone),
            })),
            sesudah: Some(json!({
                "nama": nama,
                "email": clean_email,
                "peran": role_clean,
                "lapis": resolved_lapis,
                "lembaga": lembaga,
                "status": status_clean,
                "telepon": telepon.map(mask_phone),
            })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| {
            tracing::error!(error = %e, "update_user_commit failed");
            KernelError::Internal("gagal menyimpan perubahan pengguna".into())
        })?;
        Ok((true, revoked_fids))
    }

    /// Permanently delete a user. Account-owned rows (sessions, tokens, MFA codes, direct grants) go with it
    /// (`ON DELETE CASCADE`) and optional trails keep their snapshot (`SET NULL`).
    ///
    /// Rejected without touching the account or its sessions when the target is the caller (400), is still the
    /// recorded origin of data (`ON DELETE RESTRICT`, 409), or is the last active `pengguna.kelola` holder (409).
    pub async fn delete_user_tx(
        &self,
        target_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<(bool, Vec<Uuid>), KernelError> {
        if principal.is_some_and(|p| is_own_account(p, target_id)) {
            return Err(KernelError::Validation("Tidak dapat menghapus akun sendiri.".into()));
        }

        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let Some(old) = sqlx::query(
            "SELECT nama, email, peran::text AS peran, status::text AS status
               FROM pengguna WHERE id = $1 FOR UPDATE",
        )
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?
        else {
            return Ok((false, vec![]));
        };

        // Read before the delete: `refresh_tokens` cascades, and the caller still has to revoke live access tokens.
        let revoked: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT family_id FROM refresh_tokens WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(target_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        sqlx::query("DELETE FROM pengguna WHERE id = $1")
            .bind(target_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| match e {
                // 23503 through PostgreSQL 17; `ON DELETE RESTRICT` reports 23001 from PostgreSQL 18.
                sqlx::Error::Database(ref db_err)
                    if matches!(db_err.code().as_deref(), Some("23503" | "23001")) =>
                {
                    KernelError::Conflict(
                        "Pengguna masih tercatat sebagai pelaku data (entri harga, tugas, intervensi, brief, \
                         atau model). Nonaktifkan akun sebagai gantinya."
                            .into(),
                    )
                }
                other => KernelError::Internal(format!("hapus pengguna: {other}")),
            })?;

        let remaining = count_active_user_managers_tx(&mut tx).await?;
        ensure_not_last_user_manager(remaining)?;

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "DELETE_USER".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({
                "nama": old.get::<String, _>("nama"),
                "email": old.get::<String, _>("email"),
                "peran": old.get::<String, _>("peran"),
                "status": old.get::<String, _>("status"),
            })),
            sesudah: None,
            metadata: Some(json!({ "revoked_sessions": revoked.len() })),
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok((true, revoked))
    }

    pub async fn bulk_users_tx(
        &self,
        ids: &[Uuid],
        action: &str,
        principal: Option<&Principal>,
    ) -> Result<(u64, Vec<Uuid>), KernelError> {
        if ids.is_empty() {
            return Err(KernelError::Validation("daftar ids tidak boleh kosong".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let mut revoked = Vec::new();
        let affected = match action {
            "aktifkan" => {
                sqlx::query("UPDATE pengguna SET status = 'AKTIF', diupdate_pada = NOW() WHERE id = ANY($1)")
                    .bind(ids)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| KernelError::Internal(e.to_string()))?
                    .rows_affected()
            }
            "nonaktifkan" | "hapus" => {
                let rows = sqlx::query("UPDATE pengguna SET status = 'NONAKTIF', diupdate_pada = NOW() WHERE id = ANY($1)")
                    .bind(ids)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| KernelError::Internal(e.to_string()))?
                    .rows_affected();
                let remaining = count_active_user_managers_tx(&mut tx).await?;
                ensure_not_last_user_manager(remaining)?;
                revoked = sqlx::query_scalar(
                    "UPDATE refresh_tokens SET revoked_at = NOW() WHERE user_id = ANY($1) AND revoked_at IS NULL RETURNING family_id",
                )
                .bind(ids)
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| KernelError::Internal(e.to_string()))?;
                rows
            }
            "wajibkan_mfa" => {
                sqlx::query("UPDATE pengguna SET mfa_wajib = true, diupdate_pada = NOW() WHERE id = ANY($1)")
                    .bind(ids)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "bulk_wajibkan_mfa failed");
                        KernelError::Internal("gagal mewajibkan MFA pengguna".into())
                    })?
                    .rows_affected()
            }
            "revoke_sessions" | "akhiri_sesi" => {
                revoked = sqlx::query_scalar(
                    "UPDATE refresh_tokens SET revoked_at = NOW() WHERE user_id = ANY($1) AND revoked_at IS NULL RETURNING family_id",
                )
                .bind(ids)
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| {
                    tracing::error!(error = %e, "bulk_akhiri_sesi failed");
                    KernelError::Internal("gagal mengakhiri sesi pengguna".into())
                })?;
                revoked.len() as u64
            }
            other => {
                return Err(KernelError::Validation(format!(
                    "aksi bulk '{other}' tidak dikenal (gunakan aktifkan|nonaktifkan|wajibkan_mfa|akhiri_sesi)"
                )));
            }
        };

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_PENGGUNA".into(),
            entitas: "pengguna".into(),
            entitas_id: format!("bulk:{}", ids.len()),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "action": action, "affected": affected })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok((affected, revoked))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn invite_user_tx(
        &self,
        nama: &str,
        email: &str,
        role: &str,
        lembaga: &str,
        kabupaten_kode: Option<&str>,
        token_hash: &str,
        principal: Option<&Principal>,
    ) -> Result<(Uuid, String), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let lapis: String = sqlx::query_scalar("SELECT lapis::text FROM roles WHERE kunci::text = $1 LIMIT 1")
            .bind(role)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?
            .ok_or_else(|| KernelError::Validation(format!("peran '{role}' tidak dikenal")))?;

        let email_norm = email.trim().to_ascii_lowercase();
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO pengguna (nama, email, peran, lapis, lembaga, kabupaten_kode, status)
             VALUES ($1, $2, $3::peran, $4::lapis, $5, $6, 'MENUNGGU')
             RETURNING id",
        )
        .bind(nama.trim())
        .bind(&email_norm)
        .bind(role)
        .bind(&lapis)
        .bind(lembaga.trim())
        .bind(kabupaten_kode)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                KernelError::Conflict(format!("email '{email_norm}' sudah terdaftar"))
            }
            _ => KernelError::Validation(format!("gagal membuat undangan pengguna: {e}")),
        })?;

        let inviter = principal.and_then(|p| Uuid::parse_str(&p.user_id).ok());
        sqlx::query(
            "INSERT INTO undangan_pengguna (user_id, token_hash, email, diundang_oleh, expires_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(uid)
        .bind(token_hash)
        .bind(&email_norm)
        .bind(inviter)
        .bind(Utc::now() + Duration::hours(72))
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("simpan undangan: {e}")))?;

        let event = AuditWriteEvent {
            aktor_id: inviter,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "UNDANG_PENGGUNA".into(),
            entitas: "pengguna".into(),
            entitas_id: uid.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "email": email_norm, "peran": role, "status": "MENUNGGU" })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok((uid, email_norm))
    }

    pub async fn resend_invitation_tx(
        &self,
        target_id: Uuid,
        token_hash: &str,
        principal: Option<&Principal>,
    ) -> Result<Option<(String, String)>, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let row = sqlx::query(
            "SELECT nama, email, status::text AS status FROM pengguna WHERE id = $1 FOR UPDATE",
        )
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;
        let Some(r) = row else { return Ok(None); };
        let status: String = r.get("status");
        if status != "MENUNGGU" {
            return Err(KernelError::Conflict("undangan hanya dapat dikirim ulang untuk akun berstatus MENUNGGU".into()));
        }
        let nama: String = r.get("nama");
        let email: String = r.get("email");
        let inviter = principal.and_then(|p| Uuid::parse_str(&p.user_id).ok());

        // Revoke previous active invite to satisfy partial unique index `uq_undangan_pengguna_aktif`.
        sqlx::query(
            "UPDATE undangan_pengguna SET dicabut_pada = NOW()
              WHERE user_id = $1 AND used_at IS NULL AND dicabut_pada IS NULL",
        )
        .bind(target_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        sqlx::query(
            "INSERT INTO undangan_pengguna (user_id, token_hash, email, diundang_oleh, expires_at)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(target_id)
        .bind(token_hash)
        .bind(&email)
        .bind(inviter)
        .bind(Utc::now() + Duration::hours(72))
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        let event = AuditWriteEvent {
            aktor_id: inviter,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "UNDANG_ULANG_PENGGUNA".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "email": email })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(Some((nama, email)))
    }

    pub async fn reset_password_admin_tx(
        &self,
        target_id: Uuid,
        new_pw_hash: &str,
        principal: Option<&Principal>,
    ) -> Result<Option<Vec<Uuid>>, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let done = sqlx::query(
            "UPDATE pengguna
                SET password_hash = $2,
                    wajib_ganti_password = true,
                    password_diubah_pada = NOW(),
                    diupdate_pada = NOW()
              WHERE id = $1",
        )
        .bind(target_id)
        .bind(new_pw_hash)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;
        if done.rows_affected() == 0 {
            return Ok(None);
        }
        let revoked: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE refresh_tokens SET revoked_at = NOW()
              WHERE user_id = $1 AND revoked_at IS NULL
              RETURNING family_id",
        )
        .bind(target_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "ADMIN_RESET_PASSWORD".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "wajib_ganti_password": true })),
            metadata: Some(json!({ "revoked_sessions": revoked.len() })),
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(Some(revoked))
    }

    pub async fn reset_mfa_admin_tx(
        &self,
        target_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<Option<(bool, Vec<Uuid>)>, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let was_active: Option<bool> = sqlx::query_scalar(
            "SELECT mfa_aktif FROM pengguna WHERE id = $1 FOR UPDATE",
        )
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;
        let Some(was_active) = was_active else {
            return Ok(None);
        };

        let mut revoked = Vec::new();
        if was_active {
            sqlx::query(
                "UPDATE pengguna
                    SET mfa_aktif = false, mfa_secret = NULL, mfa_langkah_terakhir = 0, diupdate_pada = NOW()
                  WHERE id = $1",
            )
            .bind(target_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;
            sqlx::query("DELETE FROM mfa_kode_cadangan WHERE user_id = $1")
                .bind(target_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| KernelError::Internal(e.to_string()))?;
            revoked = sqlx::query_scalar(
                "UPDATE refresh_tokens SET revoked_at = NOW()
                  WHERE user_id = $1 AND revoked_at IS NULL
                  RETURNING family_id",
            )
            .bind(target_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;
        }

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "RESET_MFA".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "mfa_aktif": was_active })),
            sesudah: Some(json!({ "mfa_aktif": false })),
            metadata: Some(json!({ "revoked_sessions": revoked.len() })),
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(Some((was_active, revoked)))
    }

    pub async fn assign_role_tx(
        &self,
        target_id: Uuid,
        new_role: &str,
        principal: Option<&Principal>,
    ) -> Result<(bool, Vec<Uuid>), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| {
            tracing::error!(error = %e, "assign_role_begin failed");
            KernelError::Internal("gagal memulai transaksi perubahan peran".into())
        })?;
        let new_lapis: String = sqlx::query_scalar("SELECT lapis::text FROM roles WHERE kunci::text = $1 LIMIT 1")
            .bind(new_role)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "assign_role_lookup failed");
                KernelError::Internal("gagal memvalidasi peran".into())
            })?
            .ok_or_else(|| KernelError::Validation(format!("peran '{new_role}' tidak dikenal")))?;

        let old_role: Option<String> = sqlx::query_scalar(
            "SELECT peran::text FROM pengguna WHERE id = $1 FOR UPDATE",
        )
        .bind(target_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "assign_role_lock failed");
            KernelError::Internal("gagal membaca pengguna".into())
        })?;
        let Some(old_role) = old_role else { return Ok((false, vec![])); };

        sqlx::query(
            "UPDATE pengguna SET peran = $2::peran, lapis = $3::lapis, diupdate_pada = NOW() WHERE id = $1",
        )
        .bind(target_id)
        .bind(new_role)
        .bind(&new_lapis)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "assign_role_update failed");
            KernelError::Internal("gagal memperbarui peran pengguna".into())
        })?;

        // Enforce last-holder guard for `pengguna.kelola` after role change!
        let remaining = count_active_user_managers_tx(&mut tx).await?;
        ensure_not_last_user_manager(remaining)?;

        // Revoke active sessions immediately so stale permissions expire right away.
        let revoked: Vec<Uuid> = if old_role != new_role {
            sqlx::query_scalar(
                "UPDATE refresh_tokens SET revoked_at = NOW()
                  WHERE user_id = $1 AND revoked_at IS NULL
                  RETURNING family_id",
            )
            .bind(target_id)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "assign_role_revoke failed");
                KernelError::Internal("gagal mencabut sesi lama pengguna".into())
            })?
        } else {
            vec![]
        };

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "ASSIGN_ROLE".into(),
            entitas: "pengguna".into(),
            entitas_id: target_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "peran": old_role })),
            sesudah: Some(json!({ "peran": new_role })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| {
            tracing::error!(error = %e, "assign_role_commit failed");
            KernelError::Internal("gagal menyimpan perubahan peran".into())
        })?;
        Ok((true, revoked))
    }

    pub async fn list_role_history(
        &self,
        target_id: Uuid,
        limit: i64,
    ) -> Result<(Vec<Value>, bool), KernelError> {
        let cap = limit.clamp(1, 200);
        let rows = sqlx::query(
            "SELECT id, waktu, aksi, aktor_id::text AS aktor_id, aktor_nama,
                    sebelum->>'peran' AS dari, sesudah->>'peran' AS ke
               FROM audit_log
              WHERE entitas = 'pengguna'
                AND entitas_id = $1
                AND hasil = 'BERHASIL'
                AND sesudah ? 'peran'
                AND (sebelum->>'peran' IS DISTINCT FROM sesudah->>'peran')
              ORDER BY waktu DESC, id DESC
              LIMIT $2",
        )
        .bind(target_id.to_string())
        .bind(cap + 1)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("riwayat peran: {e}")))?;

        let truncated = rows.len() as i64 > cap;
        let items = rows
            .into_iter()
            .take(cap as usize)
            .map(|r| {
                let aktor_id: Option<String> = r.get("aktor_id");
                let aktor_nama: Option<String> = r.get("aktor_nama");
                let aktor = if aktor_id.is_some() || aktor_nama.is_some() {
                    json!({ "id": aktor_id, "nama": aktor_nama })
                } else {
                    Value::Null
                };
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "aksi": r.get::<String, _>("aksi"),
                    "dari": r.get::<Option<String>, _>("dari"),
                    "ke": r.get::<Option<String>, _>("ke"),
                    "aktor": aktor,
                })
            })
            .collect();
        Ok((items, truncated))
    }

    pub async fn set_role_permissions_tx(
        &self,
        role_kunci: &str,
        permissions: &[String],
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let _ = self
            .set_role_permissions_versioned_tx(role_kunci, permissions, None, principal)
            .await?;
        Ok(())
    }

    pub async fn set_role_permissions_versioned_tx(
        &self,
        role_kunci: &str,
        permissions: &[String],
        expected_versi: Option<i64>,
        principal: Option<&Principal>,
    ) -> Result<i64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let db_versi: Option<i64> = sqlx::query_scalar(
            "SELECT versi FROM roles WHERE kunci::text = $1 FOR UPDATE",
        )
        .bind(role_kunci)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;
        let Some(db_versi) = db_versi else {
            return Err(KernelError::NotFound(format!("peran '{role_kunci}' tidak ditemukan")));
        };
        if let Some(exp) = expected_versi
            && exp != db_versi
        {
            return Err(KernelError::Conflict(
                "matriks izin peran telah diubah admin lain; muat ulang sebelum menyimpan".into(),
            ));
        }

        let old_perms: Vec<String> = sqlx::query_scalar(
            "SELECT permission_nama FROM role_permissions WHERE role_kunci::text = $1 ORDER BY permission_nama",
        )
        .bind(role_kunci)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        // Validate all submitted permissions exist in `permissions` catalog.
        if !permissions.is_empty() {
            let valid_count: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM permissions WHERE nama = ANY($1)",
            )
            .bind(permissions)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;
            let unique: std::collections::HashSet<&str> = permissions.iter().map(String::as_str).collect();
            if valid_count != unique.len() as i64 {
                return Err(KernelError::Validation("terdapat kode izin yang tidak dikenal di katalog RBAC".into()));
            }
        }

        sqlx::query("DELETE FROM role_permissions WHERE role_kunci::text = $1")
            .bind(role_kunci)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;

        let unique_sorted: std::collections::BTreeSet<&str> = permissions.iter().map(String::as_str).collect();
        for p in &unique_sorted {
            sqlx::query(
                "INSERT INTO role_permissions (role_kunci, permission_nama) VALUES ($1::peran, $2)",
            )
            .bind(role_kunci)
            .bind(*p)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;
        }

        // CRITICAL: Enforce last-holder guard for `pengguna.kelola` inside the transaction!
        let remaining = count_active_user_managers_tx(&mut tx).await?;
        ensure_not_last_user_manager(remaining)?;

        let new_versi: i64 = sqlx::query_scalar(
            "UPDATE roles SET versi = versi + 1, diperbarui_pada = NOW() WHERE kunci::text = $1 RETURNING versi",
        )
        .bind(role_kunci)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "UBAH_IZIN_PERAN".into(),
            entitas: "roles".into(),
            entitas_id: role_kunci.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "permissions": old_perms })),
            sesudah: Some(json!({ "permissions": unique_sorted.into_iter().collect::<Vec<_>>() })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(new_versi)
    }

    pub async fn import_users_csv_tx(
        &self,
        csv_text: &str,
        principal: Option<&Principal>,
    ) -> Result<Value, KernelError> {
        self.import_users_csv_with_options_tx(csv_text, false, false, principal)
            .await
    }

    pub async fn import_users_csv_with_options_tx(
        &self,
        csv_text: &str,
        dry_run: bool,
        email_aktif: bool,
        principal: Option<&Principal>,
    ) -> Result<Value, KernelError> {
        let trimmed = csv_text.trim_start_matches('\u{feff}');
        let mut lines = trimmed.lines().filter(|l| !l.trim().is_empty());
        let Some(header_line) = lines.next() else {
            return Err(KernelError::Validation("berkas CSV kosong".into()));
        };
        let delim = if header_line.contains(';') { ';' } else { ',' };
        let split_row = |line: &str| -> Vec<String> {
            if delim == ';' {
                line.split(';').map(|s| s.trim().trim_matches('"').to_string()).collect()
            } else {
                parse_csv_line(line)
            }
        };
        let headers: Vec<String> = split_row(header_line)
            .into_iter()
            .map(|h| h.trim().to_ascii_lowercase())
            .collect();
        let idx = |name: &str| headers.iter().position(|h| h == name);
        let (Some(i_nama), Some(i_email), Some(i_role), Some(i_lembaga)) =
            (idx("nama"), idx("email"), idx("role").or_else(|| idx("peran")), idx("lembaga"))
        else {
            return Err(KernelError::Validation(
                "header CSV wajib memuat kolom: nama,email,peran,lembaga".into(),
            ));
        };
        let i_kab = idx("kabupaten_kode");
        let i_tel = idx("telepon");

        let mut tx = self.pool.begin().await.map_err(|e| {
            tracing::error!(error = %e, "import_csv_begin failed");
            KernelError::Internal("gagal memulai transaksi impor CSV".into())
        })?;
        let mut total = 0usize;
        let mut valid_count = 0usize;
        let mut galat_count = 0usize;
        let mut dibuat_count = 0usize;
        let mut baris = Vec::<Value>::new();

        for (row_num, raw_line) in lines.enumerate() {
            if row_num >= 500 {
                return Err(KernelError::Validation("batas maksimum 500 baris per impor".into()));
            }
            total += 1;
            let line_no = row_num + 2;
            let cols = split_row(raw_line);
            let get = |i: usize| cols.get(i).map(|s| s.trim()).unwrap_or("");
            let nama = get(i_nama).trim_start_matches('\'');
            let email = get(i_email).trim_start_matches('\'').to_ascii_lowercase();
            let role = get(i_role);
            let lembaga = get(i_lembaga).trim_start_matches('\'');
            let kab = i_kab.map(get).unwrap_or("");
            let tel = i_tel.map(get).filter(|s| !s.is_empty());

            let mut row_errs = Vec::<String>::new();
            for (field, raw) in [
                ("nama", get(i_nama)),
                ("email", get(i_email)),
                ("peran", get(i_role)),
                ("lembaga", get(i_lembaga)),
                ("kabupaten_kode", kab),
                ("telepon", tel.unwrap_or("")),
            ] {
                if !raw.is_empty() {
                    if let Err(e) = reject_unsafe_chars(field, raw, false) {
                        row_errs.push(e.to_string());
                    } else if let Err(e) = reject_markup_or_script(field, raw) {
                        row_errs.push(e.to_string());
                    } else if has_csv_formula_prefix(raw) && field != "telepon" {
                        row_errs.push(format!("{field} tidak boleh diawali karakter formula spreadsheet"));
                    }
                }
            }
            if nama.is_empty() { row_errs.push("nama wajib diisi".into()); }
            if !email.contains('@') { row_errs.push("email tidak valid".into()); }
            if role.is_empty() { row_errs.push("peran wajib diisi".into()); }
            if lembaga.is_empty() { row_errs.push("lembaga wajib diisi".into()); }

            let lapis_opt: Option<String> = if !role.is_empty() {
                sqlx::query_scalar("SELECT lapis::text FROM roles WHERE kunci::text = $1 LIMIT 1")
                    .bind(role)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "import_csv_role_lookup failed");
                        KernelError::Internal("gagal memvalidasi peran impor CSV".into())
                    })?
            } else {
                None
            };
            if !role.is_empty() && lapis_opt.is_none() {
                row_errs.push(format!("peran '{role}' tidak dikenal"));
            }

            if email.contains('@') {
                let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM pengguna WHERE LOWER(email) = $1 LIMIT 1")
                    .bind(&email)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| {
                        tracing::error!(error = %e, "import_csv_email_check failed");
                        KernelError::Internal("gagal memeriksa duplikasi email".into())
                    })?;
                if exists.is_some() {
                    row_errs.push(format!("email '{email}' sudah terdaftar"));
                }
            }

            if !row_errs.is_empty() {
                galat_count += 1;
                baris.push(json!({
                    "baris": line_no,
                    "nama": nama,
                    "email": email,
                    "peran": role,
                    "lembaga": lembaga,
                    "kabupaten_kode": kab,
                    "status": "galat",
                    "galat": row_errs,
                }));
                continue;
            }

            if dry_run {
                valid_count += 1;
                baris.push(json!({
                    "baris": line_no,
                    "nama": nama,
                    "email": email,
                    "peran": role,
                    "lembaga": lembaga,
                    "kabupaten_kode": kab,
                    "status": "valid",
                    "galat": [],
                }));
                continue;
            }

            let lapis = lapis_opt.unwrap_or_else(|| "OPERASIONAL".into());
            let kab_opt = if kab.is_empty() { None } else { Some(kab) };
            let res: Result<Uuid, sqlx::Error> = sqlx::query_scalar(
                "INSERT INTO pengguna (nama, email, peran, lapis, lembaga, kabupaten_kode, telepon, status)
                 VALUES ($1, $2, $3::peran, $4::lapis, $5, $6, $7, 'MENUNGGU')
                 RETURNING id",
            )
            .bind(nama)
            .bind(&email)
            .bind(role)
            .bind(&lapis)
            .bind(lembaga)
            .bind(kab_opt)
            .bind(tel)
            .fetch_one(&mut *tx)
            .await;

            match res {
                Ok(uid) => {
                    dibuat_count += 1;
                    baris.push(json!({
                        "baris": line_no,
                        "nama": nama,
                        "email": email,
                        "peran": role,
                        "lembaga": lembaga,
                        "kabupaten_kode": kab,
                        "status": "dibuat",
                        "galat": [],
                        "id": uid.to_string(),
                    }));
                }
                Err(e) => {
                    tracing::error!(error = %e, line = line_no, "import_csv_row_insert failed");
                    galat_count += 1;
                    baris.push(json!({
                        "baris": line_no,
                        "nama": nama,
                        "email": email,
                        "peran": role,
                        "lembaga": lembaga,
                        "kabupaten_kode": kab,
                        "status": "galat",
                        "galat": ["gagal menyimpan baris pengguna"],
                    }));
                }
            }
        }

        if !dry_run {
            let event = AuditWriteEvent {
                aktor_id: None,
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "IMPOR_PENGGUNA_CSV".into(),
                entitas: "pengguna".into(),
                entitas_id: "csv-import".into(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "total": total, "dibuat": dibuat_count, "galat": galat_count })),
                metadata: None,
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
            tx.commit().await.map_err(|e| {
                tracing::error!(error = %e, "import_csv_commit failed");
                KernelError::Internal("gagal menyimpan hasil impor CSV".into())
            })?;
        } else {
            let _ = tx.rollback().await;
        }

        Ok(json!({
            "dry_run": dry_run,
            "total": total,
            "valid": valid_count,
            "galat": galat_count,
            "dibuat": dibuat_count,
            "email_aktif": email_aktif,
            "baris": baris,
        }))
    }

    pub async fn export_users_csv(&self) -> Result<String, KernelError> {
        let rows = sqlx::query(
            "SELECT id::text AS id, nama, email, peran::text AS role, status::text AS status, telepon
               FROM pengguna ORDER BY dibuat_pada DESC LIMIT 5000",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("ekspor users: {e}")))?;

        let mut csv = String::from("id,nama,email,role,status,telepon_tersamar\n");
        for r in rows {
            let tel: Option<String> = r.get("telepon");
            let masked = tel.as_deref().map(mask_phone).unwrap_or_default();
            csv.push_str(&format!(
                "{},{},{},{},{},{}\n",
                csv_field(&r.get::<String, _>("id")),
                csv_field(&r.get::<String, _>("nama")),
                csv_field(&r.get::<String, _>("email")),
                csv_field(&r.get::<String, _>("role")),
                csv_field(&r.get::<String, _>("status")),
                csv_field(&masked),
            ));
        }
        Ok(csv)
    }

    // ── Audit Export CSV (03) ───────────────────────────────────────────────

    pub async fn export_audit_csv(&self, limit: i64) -> Result<String, KernelError> {
        let rows = sqlx::query(
            "SELECT id, waktu, aktor_email, aktor_peran, aksi, entitas, entitas_id, hasil, ip
               FROM audit_log ORDER BY id DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 10_000))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("ekspor audit: {e}")))?;

        let mut csv = String::from("id,waktu,aktor_email,aktor_peran,aksi,entitas,entitas_id,hasil,ip\n");
        for r in rows {
            let waktu: DateTime<Utc> = r.get("waktu");
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{},{}\n",
                r.get::<i64, _>("id"),
                waktu.to_rfc3339(),
                csv_field(r.get::<Option<String>, _>("aktor_email").as_deref().unwrap_or("")),
                csv_field(r.get::<Option<String>, _>("aktor_peran").as_deref().unwrap_or("")),
                csv_field(&r.get::<String, _>("aksi")),
                csv_field(&r.get::<String, _>("entitas")),
                csv_field(&r.get::<String, _>("entitas_id")),
                csv_field(&r.get::<String, _>("hasil")),
                csv_field(&mask_ip_partial(r.get::<Option<String>, _>("ip").as_deref().unwrap_or(""))),
            ));
        }
        Ok(csv)
    }

    // ── Master Details & Proposals SoD (04) ─────────────────────────────────

    pub async fn get_komoditas_versi(&self, kode: &str) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT versi, nama, kategori, satuan, harga_acuan, shelf_life_hari, pilot, berlaku_dari
               FROM komoditas_versi WHERE komoditas_kode = $1 ORDER BY versi DESC",
        )
        .bind(kode)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("komoditas versi: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "versi": r.get::<i32, _>("versi"),
                    "nama": r.get::<String, _>("nama"),
                    "kategori": r.get::<String, _>("kategori"),
                    "satuan": r.get::<String, _>("satuan"),
                    "harga_acuan": r.get::<i32, _>("harga_acuan"),
                    "shelf_life_hari": r.get::<i32, _>("shelf_life_hari"),
                    "pilot": r.get::<bool, _>("pilot"),
                    "berlaku_dari": r.get::<DateTime<Utc>, _>("berlaku_dari"),
                })
            })
            .collect())
    }

    pub async fn list_perubahan_master(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, entitas, entitas_id, jenis, versi, status::text AS status,
                    diajukan_oleh_id::text AS diajukan_oleh_id, alasan, dibuat_pada
               FROM perubahan_master ORDER BY dibuat_pada DESC, id DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| KernelError::Internal(format!("list perubahan_master: {e}")))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "entitas": r.get::<String, _>("entitas"),
                    "entitas_id": r.get::<Option<String>, _>("entitas_id"),
                    "jenis": r.get::<Option<String>, _>("jenis"),
                    "versi": r.get::<i32, _>("versi"),
                    "status": r.get::<String, _>("status"),
                    "diajukan_oleh_id": r.get::<Option<String>, _>("diajukan_oleh_id"),
                    "alasan": r.get::<Option<String>, _>("alasan"),
                    "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
                })
            })
            .collect())
    }

    pub async fn delete_komoditas_safe(&self, kode: &str, actor_id: Option<Uuid>) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let res = sqlx::query("DELETE FROM komoditas WHERE kode = $1")
            .bind(kode)
            .execute(&mut *tx)
            .await;

        match res {
            Ok(done) => {
                if done.rows_affected() > 0 {
                    record_audit_tx(
                        &mut tx,
                        &AuditWriteEvent {
                            aktor_id: actor_id,
                            aktor_nama: None,
                            aktor_email: None,
                            aktor_peran: None,
                            aksi: "HAPUS_KOMODITAS".into(),
                            entitas: "komoditas".into(),
                            entitas_id: kode.into(),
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
                }
                tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
                Ok(done.rows_affected() > 0)
            }
            Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23503") => {
                Err(KernelError::Conflict(format!(
                    "komoditas '{kode}' tidak dapat dihapus karena masih dirujuk oleh data lain"
                )))
            }
            Err(e) => Err(KernelError::Internal(format!("hapus komoditas: {e}"))),
        }
    }

    pub async fn decide_perubahan_master_tx(
        &self,
        id: i64,
        reviewer_id: Uuid,
        approve: bool,
        alasan_penolakan: Option<&str>,
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        let row = sqlx::query(
            "SELECT entitas, entitas_id, status::text AS status, diajukan_oleh_id
               FROM perubahan_master WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(e.to_string()))?;

        let Some(r) = row else {
            return Err(KernelError::NotFound(format!("usulan perubahan '{id}' tidak ditemukan")));
        };
        let status: String = r.get("status");
        let pengaju_id: Option<Uuid> = r.get("diajukan_oleh_id");
        let entitas: String = r.get("entitas");
        let entitas_id: String = r.get::<Option<String>, _>("entitas_id").unwrap_or_default();

        if status != "MENUNGGU" {
            return Err(KernelError::Conflict("usulan perubahan sudah diproses sebelumnya".into()));
        }
        if pengaju_id == Some(reviewer_id) {
            return Err(KernelError::Forbidden(
                "pelanggaran SoD: pengaju tidak boleh menyetujui/menolak usulannya sendiri".into(),
            ));
        }

        if approve {
            sqlx::query(
                "UPDATE perubahan_master SET status = 'DISETUJUI', disetujui_oleh_id = $1, disetujui_pada = NOW() WHERE id = $2",
            )
            .bind(reviewer_id)
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;
        } else {
            sqlx::query(
                "UPDATE perubahan_master SET status = 'DITOLAK', ditolak_oleh_id = $1, ditolak_pada = NOW(), alasan_penolakan = $2 WHERE id = $3",
            )
            .bind(reviewer_id)
            .bind(alasan_penolakan.unwrap_or("ditolak peninjau"))
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(e.to_string()))?;
        }

        record_audit_tx(
            &mut tx,
            &AuditWriteEvent {
                aktor_id: Some(reviewer_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: if approve { "SETUJUI_PERUBAHAN_MASTER" } else { "TOLAK_PERUBAHAN_MASTER" }.into(),
                entitas,
                entitas_id,
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "perubahan_id": id, "status": if approve { "DISETUJUI" } else { "DITOLAK" } })),
                metadata: None,
            },
        )
        .await?;

        tx.commit().await.map_err(|e| KernelError::Internal(e.to_string()))?;
        Ok(())
    }
}

fn sha256_lower(s: &str) -> String {
    security::sha256_hex(s.trim().to_ascii_lowercase().as_bytes())
}

/// Whether `target` is the caller's own account, including the real actor behind an impersonated session.
fn is_own_account(principal: &Principal, target: Uuid) -> bool {
    let same = |id: &str| Uuid::parse_str(id).is_ok_and(|u| u == target);
    same(&principal.user_id) || principal.impersonation.as_ref().is_some_and(|imp| same(&imp.by.user_id))
}

async fn count_active_user_managers_tx(tx: &mut Transaction<'_, Postgres>) -> Result<usize, KernelError> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(DISTINCT p.id)
           FROM pengguna p
          WHERE p.status = 'AKTIF'
            AND (
                EXISTS (
                    SELECT 1 FROM role_permissions rp
                     WHERE rp.role_kunci = p.peran AND rp.permission_nama = $1
                )
                OR EXISTS (
                    SELECT 1 FROM user_permissions up
                     WHERE up.pengguna_id = p.id
                       AND up.permission_nama = $1
                       AND (up.berlaku_sampai IS NULL OR up.berlaku_sampai > NOW())
                )
            )",
    )
    .bind(MANAGE_USERS_PERMISSION)
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| KernelError::Internal(format!("cek pemegang terakhir pengguna.kelola: {e}")))?;
    Ok(count.max(0) as usize)
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if in_quotes => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            }
            '"' => in_quotes = true,
            ',' if !in_quotes => {
                fields.push(std::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    fields.push(cur);
    fields
}

fn csv_field(value: &str) -> String {
    let safe = sanitize_csv_cell(value);
    if safe.contains([',', '"', '\n']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

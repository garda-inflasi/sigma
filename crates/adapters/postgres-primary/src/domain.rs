//! Live SQLx repositories covering Auth/Profile/RBAC/Audit (G4), Core Domain (G2),
//! and EWS/Spasial/PolicyBrief/SumberData/ML Hot Serving (G3, ZERO MongoDB).

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

pub(crate) fn escape_like_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('%');
    for ch in raw.to_ascii_lowercase().chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

fn map_err(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Code-defined default permission matrix matching `apps/web/src/lib/rbac/permissions.ts` 1:1
/// so `GET /v1/roles` (`bawaan`) accurately drives the "Pulihkan bawaan" button in the RBAC matrix.
fn default_role_permissions(role: &str) -> Vec<&'static str> {
    match role {
        "STRATEGIS_FMIPA" | "STRATEGIS_BPS" => vec![
            "audit.lihat", "brief.lihat", "brief.setujui", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.lihat", "fiskal.lihat",
            "harga.ekspor", "harga.lihat", "intervensi.lihat", "intervensi.setujui",
            "kpi.lihat", "master.lihat", "master.setujui", "prediksi.lihat",
            "spasial.lihat", "sumber.lihat",
            "kalender.lihat", "kalender.setujui",
        ],
        "STRATEGIS_BI" => vec![
            "audit.lihat", "brief.lihat", "brief.setujui", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.lihat", "fiskal.lihat",
            "harga.ekspor", "harga.lihat", "intervensi.lihat", "intervensi.setujui",
            "kpi.lihat", "master.lihat", "prediksi.lihat", "spasial.lihat", "sumber.lihat",
            "kalender.lihat",
        ],
        "STRATEGIS_DJPB" => vec![
            "audit.lihat", "brief.lihat", "brief.setujui", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.lihat", "fiskal.lihat",
            "harga.ekspor", "harga.lihat", "intervensi.lihat", "intervensi.setujui",
            "intervensi.setujui_fiskal", "kpi.lihat", "master.lihat", "prediksi.lihat",
            "spasial.lihat", "sumber.lihat",
            "kalender.lihat",
        ],
        "MANAJER_PROGRAM" => vec![
            "audit.lihat", "brief.lihat", "brief.susun", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.akui", "ews.eskalasi",
            "ews.lihat", "fiskal.lihat", "harga.ekspor", "harga.lihat",
            "intervensi.kelola", "intervensi.lihat", "kpi.lihat", "logistik.kelola",
            "master.ajukan", "master.lihat", "prediksi.lihat", "spasial.lihat",
            "sumber.lihat", "tugas.kelola",
            "kalender.kelola", "kalender.lihat",
        ],
        "MANAJER_DATA" => vec![
            "audit.lihat", "brief.lihat", "dashboard.operasional", "ews.akui",
            "ews.atur_ambang", "ews.eskalasi", "ews.lihat", "harga.ekspor",
            "harga.lihat", "harga.publikasi", "intervensi.lihat", "kpi.lihat",
            "master.ajukan", "master.lihat", "model.kelola", "prediksi.lihat",
            "spasial.lihat", "sumber.kelola", "sumber.lihat",
            "kalender.kelola", "kalender.lihat",
        ],
        "MANAJER_KEBIJAKAN" => vec![
            "brief.lihat", "brief.susun", "dashboard.eksekutif", "dashboard.operasional",
            "ews.lihat", "fiskal.lihat", "harga.lihat", "intervensi.kelola",
            "intervensi.lihat", "kpi.lihat", "prediksi.lihat", "spasial.lihat",
            "kalender.lihat",
        ],
        "MANAJER_PEMBIAYAAN" => vec![
            "brief.lihat", "coldstorage.lihat", "dashboard.eksekutif",
            "dashboard.operasional", "fiskal.lihat", "harga.lihat", "intervensi.lihat",
            "kpi.lihat", "spasial.lihat",
            "kalender.lihat",
        ],
        "MANAJER_RISIKO" => vec![
            "audit.lihat", "coldstorage.lihat", "dashboard.operasional", "ews.akui",
            "ews.eskalasi", "ews.lihat", "harga.ekspor", "harga.lihat",
            "harga.publikasi", "intervensi.lihat", "kpi.lihat", "master.lihat",
            "kalender.lihat",
        ],
        "MANAJER_MUTU" => vec![
            "coldstorage.kelola", "coldstorage.lihat", "dashboard.operasional",
            "ews.lihat", "harga.lihat", "intervensi.kelola", "intervensi.lihat",
            "kpi.lihat", "prediksi.lihat",
            "kalender.lihat",
        ],
        "OPS_KOORDINATOR" => vec![
            "dashboard.operasional", "ews.akui", "ews.lihat", "harga.input",
            "harga.lihat", "harga.validasi", "intervensi.lihat", "master.lihat",
            "spasial.lihat", "tugas.kelola", "tugas.lihat_sendiri",
            "kalender.lihat",
        ],
        "OPS_AGREGATOR" => vec![
            "coldstorage.kelola", "coldstorage.lihat", "dashboard.operasional",
            "ews.lihat", "harga.input", "harga.lihat", "intervensi.lihat",
            "logistik.kelola", "tugas.lihat_sendiri",
            "kalender.lihat",
        ],
        "OPS_MAHASISWA" => vec!["harga.input", "tugas.lihat_sendiri"],
        "ADMIN_SISTEM" => vec![
            "audit.lihat", "brief.lihat", "brief.setujui", "brief.susun",
            "coldstorage.kelola", "coldstorage.lihat", "dashboard.eksekutif",
            "dashboard.operasional", "ews.akui", "ews.atur_ambang", "ews.eskalasi",
            "ews.lihat", "fiskal.lihat", "harga.ekspor", "harga.input", "harga.lihat",
            "harga.publikasi", "harga.validasi", "impersonasi.kelola", "intervensi.kelola",
            "intervensi.lihat", "intervensi.setujui", "intervensi.setujui_fiskal",
            "kpi.lihat", "logistik.kelola", "master.ajukan", "master.lihat",
            "master.setujui", "model.kelola", "pengguna.kelola", "prediksi.lihat",
            "spasial.lihat", "sumber.kelola", "sumber.lihat", "tugas.kelola",
            "tugas.lihat_sendiri",
            "kalender.kelola", "kalender.lihat", "kalender.setujui",
        ],
        _ => vec![],
    }
}

#[derive(Debug, Clone)]
pub struct LoginUserRecord {
    pub id: Uuid,
    pub nama: String,
    pub email: String,
    pub password_hash: String,
    pub role: String,
    pub wajib_ganti_password: bool,
    pub mfa_aktif: bool,
    pub mfa_wajib: bool,
    pub lembaga: Option<String>,
    pub kabupaten_kode: Option<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UserListQuery<'a> {
    pub search: Option<&'a str>,
    pub peran: Option<&'a str>,
    pub status: Option<&'a str>,
    pub lapis: Option<&'a str>,
    pub mfa: Option<&'a str>,
    pub terkunci: Option<&'a str>,
    pub sort: Option<&'a str>,
    pub arah: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Clone)]
pub struct PgDomainRepo {
    pool: PgPool,
}

impl PgDomainRepo {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    // ── Auth / Profile / Session Fallback ───────────────────────────────────

    pub async fn find_user_for_login(&self, email: &str) -> Result<Option<LoginUserRecord>, KernelError> {
        let row = sqlx::query(
            "SELECT id, nama, email, password_hash, peran::text AS peran,
                    wajib_ganti_password, mfa_aktif, mfa_wajib, lembaga, kabupaten_kode
               FROM pengguna
              WHERE LOWER(email) = LOWER($1) AND status = 'AKTIF'
              LIMIT 1",
        )
        .bind(email.trim())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_err("find_user_for_login", e))?;

        Ok(row.map(|r| LoginUserRecord {
            id: r.get("id"),
            nama: r.get("nama"),
            email: r.get("email"),
            password_hash: r.get("password_hash"),
            role: r.get("peran"),
            wajib_ganti_password: r.get("wajib_ganti_password"),
            mfa_aktif: r.get("mfa_aktif"),
            mfa_wajib: r.get("mfa_wajib"),
            lembaga: r.get("lembaga"),
            kabupaten_kode: r.get("kabupaten_kode"),
        }))
    }

    pub async fn effective_permissions(&self, user_id: Uuid, role: &str) -> Result<Vec<String>, KernelError> {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT DISTINCT rp.permission_nama
               FROM role_permissions rp
              WHERE rp.role_kunci::text = $1
             UNION
             SELECT DISTINCT up.permission_nama
               FROM user_permissions up
              WHERE up.pengguna_id = $2
                AND (up.berlaku_sampai IS NULL OR up.berlaku_sampai > NOW())
              ORDER BY 1",
        )
        .bind(role)
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("effective_permissions", e))?;
        Ok(rows)
    }

    /// Return `true` if the user has any temporary direct permission expiring within `window_secs`
    /// (prevents stale Redis permission cache from outliving a short-lived `berlaku_sampai`).
    pub async fn has_expiring_direct_permission(&self, user_id: Uuid, window_secs: i64) -> bool {
        let has: Option<bool> = sqlx::query_scalar(
            "SELECT EXISTS(
               SELECT 1 FROM user_permissions
                WHERE pengguna_id = $1
                  AND berlaku_sampai IS NOT NULL
                  AND berlaku_sampai > NOW() - INTERVAL '30 seconds'
                  AND berlaku_sampai <= NOW() + ($2::bigint * INTERVAL '1 second')
             )",
        )
        .bind(user_id)
        .bind(window_secs)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();
        has == Some(true)
    }

    /// Fallback DB revocation check (used when Redis is degraded/miss).
    pub async fn is_session_revoked_db(&self, family_id: &str) -> bool {
        let Ok(fid) = Uuid::parse_str(family_id) else {
            return false;
        };
        let active: Option<i64> = sqlx::query_scalar(
            "SELECT COUNT(*) FROM refresh_tokens
              WHERE family_id = $1 AND revoked_at IS NULL AND expires_at > NOW()",
        )
        .bind(fid)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten();
        active == Some(0)
    }

    pub async fn get_me(&self, user_id: &str) -> Result<Option<Value>, KernelError> {
        let uid = Uuid::parse_str(user_id)
            .map_err(|_| KernelError::Validation("user_id bukan UUID valid".into()))?;
        let row = sqlx::query(
            "SELECT id::text AS id, nama, email, peran::text AS role, lapis::text AS lapis,
                    lembaga, kabupaten_kode, mfa_aktif, mfa_wajib, wajib_ganti_password,
                    status::text AS status, telepon, terakhir_masuk
               FROM pengguna WHERE id = $1 LIMIT 1",
        )
        .bind(uid)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_err("get_me", e))?;

        Ok(row.map(|r| {
            json!({
                "id": r.get::<String, _>("id"),
                "nama": r.get::<String, _>("nama"),
                "email": r.get::<String, _>("email"),
                "role": r.get::<String, _>("role"),
                "lapis": r.get::<String, _>("lapis"),
                "lembaga": r.get::<Option<String>, _>("lembaga"),
                "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                "mfa_aktif": r.get::<bool, _>("mfa_aktif"),
                "mfa_wajib": r.get::<bool, _>("mfa_wajib"),
                "wajib_ganti_password": r.get::<bool, _>("wajib_ganti_password"),
                "status": r.get::<String, _>("status"),
                "telepon": r.get::<Option<String>, _>("telepon"),
                "terakhir_masuk": r.get::<Option<DateTime<Utc>>, _>("terakhir_masuk"),
            })
        }))
    }

    pub async fn list_my_sessions(&self, user_id: &str) -> Result<Vec<Value>, KernelError> {
        let uid = Uuid::parse_str(user_id)
            .map_err(|_| KernelError::Validation("user_id bukan UUID valid".into()))?;
        let rows = sqlx::query(
            "SELECT id, family_id::text AS family_id, device, ip, user_agent,
                    created_at, last_used_at, expires_at
               FROM refresh_tokens
              WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > NOW()
              ORDER BY created_at DESC LIMIT 50",
        )
        .bind(uid)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_my_sessions", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "family_id": r.get::<String, _>("family_id"),
                    "device": r.get::<Option<String>, _>("device"),
                    "ip": r.get::<Option<String>, _>("ip"),
                    "user_agent": r.get::<Option<String>, _>("user_agent"),
                    "created_at": r.get::<DateTime<Utc>, _>("created_at"),
                    "last_used_at": r.get::<Option<DateTime<Utc>>, _>("last_used_at"),
                    "expires_at": r.get::<DateTime<Utc>, _>("expires_at"),
                })
            })
            .collect())
    }

    pub async fn list_my_activity(&self, user_id: &str, limit: i64) -> Result<Vec<Value>, KernelError> {
        let uid = Uuid::parse_str(user_id)
            .map_err(|_| KernelError::Validation("user_id bukan UUID valid".into()))?;
        let rows = sqlx::query(
            "SELECT id, waktu, kode, aksi, entitas, entitas_id, hasil, ip
               FROM audit_log
              WHERE aktor_id = $1
              ORDER BY waktu DESC, id DESC LIMIT $2",
        )
        .bind(uid)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_my_activity", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "aksi": r.get::<String, _>("aksi"),
                    "entitas": r.get::<String, _>("entitas"),
                    "entitas_id": r.get::<String, _>("entitas_id"),
                    "hasil": r.get::<String, _>("hasil"),
                    "ip": r.get::<Option<String>, _>("ip"),
                })
            })
            .collect())
    }

    // ── Admin IAM & Audit ───────────────────────────────────────────────────

    pub async fn list_users(&self, limit: i64, offset: i64) -> Result<(Vec<Value>, i64), KernelError> {
        self.list_users_filtered(None, limit, offset).await
    }

    pub async fn list_users_filtered(
        &self,
        search: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        self.list_users_query(UserListQuery {
            search,
            peran: None,
            status: None,
            lapis: None,
            mfa: None,
            terkunci: None,
            sort: None,
            arah: None,
            limit,
            offset,
        })
        .await
    }

    /// Filterable, sortable user list matching Go `GET /v1/users` contract 1:1
    /// (includes active `kunci_login.terkunci_sampai` lockout timestamp).
    pub async fn list_users_query(
        &self,
        q: UserListQuery<'_>,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        let search_pat = q
            .search
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(escape_like_pattern);
        let peran = q.peran.map(str::trim).filter(|s| !s.is_empty());
        let status = q.status.map(str::trim).filter(|s| !s.is_empty());
        let lapis = q.lapis.map(str::trim).filter(|s| !s.is_empty());
        let mfa = q.mfa.and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });
        let terkunci = q.terkunci.and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        });

        let order_col = match q.sort.map(str::trim).unwrap_or("dibuat_pada") {
            "nama" => "p.nama",
            "email" => "p.email",
            "peran" => "p.peran::text",
            "lembaga" => "p.lembaga",
            "status" => "p.status::text",
            "terakhir_masuk" => "p.terakhir_masuk",
            _ => "p.dibuat_pada",
        };
        let order_dir = match q.arah.map(str::trim).unwrap_or("desc").to_ascii_lowercase().as_str() {
            "asc" => "ASC",
            _ => "DESC",
        };

        let where_sql = "
            FROM pengguna p
            LEFT JOIN kunci_login kl
              ON kl.email_hash = encode(sha256(convert_to(LOWER(TRIM(p.email)), 'UTF8')), 'hex')
             AND kl.terkunci_sampai > NOW()
           WHERE ($1::text IS NULL OR LOWER(p.email) LIKE $1 ESCAPE '\' OR LOWER(p.nama) LIKE $1 ESCAPE '\')
             AND ($2::text IS NULL OR p.peran::text = $2)
             AND ($3::text IS NULL OR p.status::text = $3)
             AND ($4::text IS NULL OR p.lapis::text = $4)
             AND ($5::bool IS NULL OR p.mfa_aktif = $5)
             AND ($6::bool IS NULL OR (kl.terkunci_sampai IS NOT NULL) = $6)";

        let count_sql = format!("SELECT COUNT(*) {where_sql}");
        let total: i64 = sqlx::query_scalar(&count_sql)
            .bind(&search_pat)
            .bind(peran)
            .bind(status)
            .bind(lapis)
            .bind(mfa)
            .bind(terkunci)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_err("count_users_q", e))?;

        let list_sql = format!(
            "SELECT p.id::text AS id, p.nama, p.email, p.peran::text AS peran, p.lapis::text AS lapis,
                    p.lembaga, p.kabupaten_kode, p.status::text AS status, p.mfa_aktif,
                    p.terakhir_masuk, p.dibuat_pada, kl.terkunci_sampai
             {where_sql}
             ORDER BY {order_col} {order_dir} NULLS LAST, p.id {order_dir}
             LIMIT $7 OFFSET $8"
        );
        let rows = sqlx::query(&list_sql)
            .bind(&search_pat)
            .bind(peran)
            .bind(status)
            .bind(lapis)
            .bind(mfa)
            .bind(terkunci)
            .bind(q.limit.clamp(1, 200))
            .bind(q.offset.max(0))
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_err("list_users_q", e))?;

        let items = rows
            .into_iter()
            .map(|r| {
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
                    "terakhir_masuk": r.get::<Option<DateTime<Utc>>, _>("terakhir_masuk"),
                    "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
                });
                if let Some(lock_until) = r.get::<Option<DateTime<Utc>>, _>("terkunci_sampai")
                    && let Some(m) = obj.as_object_mut()
                {
                    m.insert("terkunci_sampai".into(), json!(lock_until));
                }
                obj
            })
            .collect();
        Ok((items, total))
    }

    pub async fn list_roles(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT r.kunci::text AS kunci, r.label, r.lapis::text AS lapis, r.urutan, r.versi,
                    COALESCE(
                        (SELECT array_agg(rp.permission_nama ORDER BY rp.permission_nama)
                           FROM role_permissions rp WHERE rp.role_kunci = r.kunci),
                        ARRAY[]::varchar[]
                    ) AS permissions
               FROM roles r ORDER BY r.urutan, r.kunci",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_roles", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let kunci: String = r.get("kunci");
                let permissions: Vec<String> = r.get("permissions");
                let bawaan: Vec<&'static str> = default_role_permissions(&kunci);
                let bawaan_json = if bawaan.is_empty() {
                    json!(permissions)
                } else {
                    json!(bawaan)
                };
                json!({
                    "id": kunci,
                    "kunci": kunci,
                    "label": r.get::<String, _>("label"),
                    "lapis": r.get::<String, _>("lapis"),
                    "urutan": r.get::<i16, _>("urutan"),
                    "versi": r.get::<i64, _>("versi"),
                    "permissions": permissions,
                    "bawaan": bawaan_json,
                })
            })
            .collect())
    }

    pub async fn list_permissions(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT nama, deskripsi, kelompok FROM permissions ORDER BY kelompok, nama",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_permissions", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let nama: String = r.get("nama");
                json!({
                    "id": nama,
                    "nama": nama,
                    "deskripsi": r.get::<Option<String>, _>("deskripsi"),
                    "kelompok": r.get::<Option<String>, _>("kelompok"),
                })
            })
            .collect())
    }

    // ── Core Domain G2 / G3 Reads ───────────────────────────────────────────

    pub async fn list_my_tasks(&self, user_id: &str) -> Result<Vec<Value>, KernelError> {
        let uid = Uuid::parse_str(user_id)
            .map_err(|_| KernelError::Validation("user_id bukan UUID valid".into()))?;
        let rows = sqlx::query(
            "SELECT id, kode, judul, pasar_id, tipe::text AS tipe, status::text AS status,
                    target, jumlah_selesai, tenggat
               FROM tugas_lapangan
              WHERE petugas_id = $1
              ORDER BY tenggat ASC LIMIT 100",
        )
        .bind(uid)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_my_tasks", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "judul": r.get::<String, _>("judul"),
                    "pasar_id": r.get::<String, _>("pasar_id"),
                    "tipe": r.get::<String, _>("tipe"),
                    "status": r.get::<String, _>("status"),
                    "target": r.get::<i32, _>("target"),
                    "jumlah_selesai": r.get::<i32, _>("jumlah_selesai"),
                    "tenggat": r.get::<DateTime<Utc>, _>("tenggat"),
                })
            })
            .collect())
    }
}

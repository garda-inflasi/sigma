//! Live SQLx repositories covering Auth/Profile/RBAC/Audit (G4), Core Domain (G2),
//! and EWS/Spasial/PolicyBrief/SumberData/ML Hot Serving (G3, ZERO MongoDB).

use chrono::{DateTime, NaiveDate, Utc};
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

fn escape_like_pattern(raw: &str) -> String {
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
        ],
        "STRATEGIS_BI" => vec![
            "audit.lihat", "brief.lihat", "brief.setujui", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.lihat", "fiskal.lihat",
            "harga.ekspor", "harga.lihat", "intervensi.lihat", "intervensi.setujui",
            "kpi.lihat", "master.lihat", "prediksi.lihat", "spasial.lihat", "sumber.lihat",
        ],
        "STRATEGIS_DJPB" => vec![
            "audit.lihat", "brief.lihat", "brief.setujui", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.lihat", "fiskal.lihat",
            "harga.ekspor", "harga.lihat", "intervensi.lihat", "intervensi.setujui",
            "intervensi.setujui_fiskal", "kpi.lihat", "master.lihat", "prediksi.lihat",
            "spasial.lihat", "sumber.lihat",
        ],
        "MANAJER_PROGRAM" => vec![
            "audit.lihat", "brief.lihat", "brief.susun", "coldstorage.lihat",
            "dashboard.eksekutif", "dashboard.operasional", "ews.akui", "ews.eskalasi",
            "ews.lihat", "fiskal.lihat", "harga.ekspor", "harga.lihat",
            "intervensi.kelola", "intervensi.lihat", "kpi.lihat", "logistik.kelola",
            "master.ajukan", "master.lihat", "prediksi.lihat", "spasial.lihat",
            "sumber.lihat", "tugas.kelola",
        ],
        "MANAJER_DATA" => vec![
            "audit.lihat", "brief.lihat", "dashboard.operasional", "ews.akui",
            "ews.atur_ambang", "ews.eskalasi", "ews.lihat", "harga.ekspor",
            "harga.lihat", "harga.publikasi", "intervensi.lihat", "kpi.lihat",
            "master.ajukan", "master.lihat", "model.kelola", "prediksi.lihat",
            "spasial.lihat", "sumber.kelola", "sumber.lihat",
        ],
        "MANAJER_KEBIJAKAN" => vec![
            "brief.lihat", "brief.susun", "dashboard.eksekutif", "dashboard.operasional",
            "ews.lihat", "fiskal.lihat", "harga.lihat", "intervensi.kelola",
            "intervensi.lihat", "kpi.lihat", "prediksi.lihat", "spasial.lihat",
        ],
        "MANAJER_PEMBIAYAAN" => vec![
            "brief.lihat", "coldstorage.lihat", "dashboard.eksekutif",
            "dashboard.operasional", "fiskal.lihat", "harga.lihat", "intervensi.lihat",
            "kpi.lihat", "spasial.lihat",
        ],
        "MANAJER_RISIKO" => vec![
            "audit.lihat", "coldstorage.lihat", "dashboard.operasional", "ews.akui",
            "ews.eskalasi", "ews.lihat", "harga.ekspor", "harga.lihat",
            "harga.publikasi", "intervensi.lihat", "kpi.lihat", "master.lihat",
        ],
        "MANAJER_MUTU" => vec![
            "coldstorage.kelola", "coldstorage.lihat", "dashboard.operasional",
            "ews.lihat", "harga.lihat", "intervensi.kelola", "intervensi.lihat",
            "kpi.lihat", "prediksi.lihat",
        ],
        "OPS_KOORDINATOR" => vec![
            "dashboard.operasional", "ews.akui", "ews.lihat", "harga.input",
            "harga.lihat", "harga.validasi", "intervensi.lihat", "master.lihat",
            "spasial.lihat", "tugas.kelola", "tugas.lihat_sendiri",
        ],
        "OPS_AGREGATOR" => vec![
            "coldstorage.kelola", "coldstorage.lihat", "dashboard.operasional",
            "ews.lihat", "harga.input", "harga.lihat", "intervensi.lihat",
            "logistik.kelola", "tugas.lihat_sendiri",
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

#[derive(Debug, Clone, Copy, Default)]
pub struct AuditListQuery<'a> {
    pub entitas: Option<&'a str>,
    pub entitas_id: Option<&'a str>,
    pub aksi: Option<&'a str>,
    pub hasil: Option<&'a str>,
    pub aktor: Option<&'a str>,
    pub q: Option<&'a str>,
    pub cursor: Option<i64>,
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

    pub async fn list_audit(&self, limit: i64, offset: i64) -> Result<(Vec<Value>, i64), KernelError> {
        self.list_audit_query(AuditListQuery {
            limit,
            offset,
            ..AuditListQuery::default()
        })
        .await
    }

    pub async fn list_audit_query(
        &self,
        q: AuditListQuery<'_>,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        let entitas = q.entitas.map(str::trim).filter(|s| !s.is_empty());
        let entitas_id = q.entitas_id.map(str::trim).filter(|s| !s.is_empty());
        let aksi = q.aksi.map(str::trim).filter(|s| !s.is_empty());
        let hasil = q.hasil.map(str::trim).filter(|s| !s.is_empty());
        let aktor = q
            .aktor
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(escape_like_pattern);
        let search = q
            .q
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(escape_like_pattern);

        let where_sql = "
            FROM audit_log
           WHERE ($1::text IS NULL OR entitas = $1)
             AND ($2::text IS NULL OR entitas_id = $2)
             AND ($3::text IS NULL OR aksi = $3)
             AND ($4::text IS NULL OR hasil = $4)
             AND ($5::text IS NULL OR LOWER(COALESCE(aktor_email, '')) LIKE $5 ESCAPE '\' OR LOWER(COALESCE(aktor_nama, '')) LIKE $5 ESCAPE '\' OR COALESCE(aktor_id::text, '') LIKE $5 ESCAPE '\')
             AND ($6::text IS NULL OR LOWER(aksi) LIKE $6 ESCAPE '\' OR LOWER(entitas) LIKE $6 ESCAPE '\' OR LOWER(entitas_id) LIKE $6 ESCAPE '\' OR LOWER(COALESCE(aktor_email, '')) LIKE $6 ESCAPE '\')
             AND ($7::bigint IS NULL OR id < $7)";

        let count_sql = format!("SELECT COUNT(*) {where_sql}");
        let total: i64 = sqlx::query_scalar(&count_sql)
            .bind(entitas)
            .bind(entitas_id)
            .bind(aksi)
            .bind(hasil)
            .bind(&aktor)
            .bind(&search)
            .bind(q.cursor)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_err("count_audit", e))?;

        let list_sql = format!(
            "SELECT id, waktu, kode, aktor_nama, aktor_email, aktor_peran, aksi, entitas, entitas_id, hasil, ip
             {where_sql}
             ORDER BY id DESC
             LIMIT $8 OFFSET $9"
        );
        let rows = sqlx::query(&list_sql)
            .bind(entitas)
            .bind(entitas_id)
            .bind(aksi)
            .bind(hasil)
            .bind(&aktor)
            .bind(&search)
            .bind(q.cursor)
            .bind(q.limit.clamp(1, 200))
            .bind(q.offset.max(0))
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_err("list_audit", e))?;

        let items = rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "aktor_nama": r.get::<Option<String>, _>("aktor_nama"),
                    "aktor_email": r.get::<Option<String>, _>("aktor_email"),
                    "aktor_peran": r.get::<Option<String>, _>("aktor_peran"),
                    "aksi": r.get::<String, _>("aksi"),
                    "entitas": r.get::<String, _>("entitas"),
                    "entitas_id": r.get::<String, _>("entitas_id"),
                    "hasil": r.get::<String, _>("hasil"),
                    "ip": r.get::<Option<String>, _>("ip"),
                })
            })
            .collect();
        Ok((items, total))
    }

    pub async fn get_audit(&self, id: i64) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id, waktu, kode, aktor_nama, aktor_email, aktor_peran, aksi, entitas, entitas_id,
                    hasil, ip, user_agent, correlation_id, sebelum, sesudah, metadata
               FROM audit_log WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_err("get_audit", e))?;

        Ok(row.map(|r| {
            json!({
                "id": r.get::<i64, _>("id").to_string(),
                "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                "kode": r.get::<Option<String>, _>("kode"),
                "aktor_nama": r.get::<Option<String>, _>("aktor_nama"),
                "aktor_email": r.get::<Option<String>, _>("aktor_email"),
                "aktor_peran": r.get::<Option<String>, _>("aktor_peran"),
                "aksi": r.get::<String, _>("aksi"),
                "entitas": r.get::<String, _>("entitas"),
                "entitas_id": r.get::<String, _>("entitas_id"),
                "hasil": r.get::<String, _>("hasil"),
                "ip": r.get::<Option<String>, _>("ip"),
                "user_agent": r.get::<Option<String>, _>("user_agent"),
                "correlation_id": r.get::<Option<String>, _>("correlation_id"),
                "sebelum": r.get::<Option<Value>, _>("sebelum"),
                "sesudah": r.get::<Option<Value>, _>("sesudah"),
                "metadata": r.get::<Option<Value>, _>("metadata"),
            })
        }))
    }

    // ── Core Domain G2 / G3 Reads ───────────────────────────────────────────

    pub async fn list_harga(&self, limit: i64, offset: i64) -> Result<(Vec<Value>, i64), KernelError> {
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM entri_harga")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_err("count_harga", e))?;

        let rows = sqlx::query(
            "SELECT id, kode, komoditas_kode, pasar_id, tipe::text AS tipe, harga, satuan,
                    status::text AS status, sumber::text AS sumber, dicatat_pada
               FROM entri_harga ORDER BY dicatat_pada DESC, id DESC LIMIT $1 OFFSET $2",
        )
        .bind(limit.clamp(1, 200))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_harga", e))?;

        let items = rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "pasar_id": r.get::<String, _>("pasar_id"),
                    "tipe": r.get::<String, _>("tipe"),
                    "harga": r.get::<i32, _>("harga"),
                    "satuan": r.get::<String, _>("satuan"),
                    "status": r.get::<String, _>("status"),
                    "sumber": r.get::<String, _>("sumber"),
                    "dicatat_pada": r.get::<DateTime<Utc>, _>("dicatat_pada"),
                })
            })
            .collect();
        Ok((items, total))
    }

    pub async fn list_ews(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, severity::text AS severity, jenis::text AS jenis, judul,
                    komoditas_kode, kabupaten_kode, nilai, status::text AS status, dibuat_pada
               FROM ews_alert ORDER BY dibuat_pada DESC, id DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_ews", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "severity": r.get::<String, _>("severity"),
                    "jenis": r.get::<String, _>("jenis"),
                    "judul": r.get::<String, _>("judul"),
                    "komoditas_kode": r.get::<Option<String>, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                    "nilai": r.get::<Option<f64>, _>("nilai"),
                    "status": r.get::<String, _>("status"),
                    "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
                })
            })
            .collect())
    }

    pub async fn list_cold_storage(&self) -> Result<Value, KernelError> {
        let fas_rows = sqlx::query(
            "SELECT cs.id::text AS id, cs.kode, cs.nama, cs.kabupaten_kode,
                    COALESCE(k.nama, cs.kabupaten_kode) AS kabupaten_nama,
                    cs.lat, cs.lng, cs.kapasitas_ton,
                    COALESCE(SUM(CASE WHEN s.status <> 'HABIS' THEN s.volume_ton ELSE 0 END), 0)::double precision AS terisi_ton,
                    cs.suhu_target_c, cs.suhu_aktual_c, cs.suhu_min_c, cs.suhu_maks_c,
                    cs.kelembapan_aktual_pct, cs.telemetri_pada, cs.status::text AS status
               FROM cold_storage cs
               LEFT JOIN kabupaten k ON k.kode = cs.kabupaten_kode
               LEFT JOIN stok_cold_storage s ON s.cold_storage_id = cs.id
              GROUP BY cs.id, k.nama
              ORDER BY cs.nama ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_cold_storage", e))?;

        let fasilitas: Vec<Value> = fas_rows
            .into_iter()
            .map(|r| {
                let kap: i32 = r.get("kapasitas_ton");
                let terisi: f64 = r.get("terisi_ton");
                let min_c: Option<f64> = r.get("suhu_min_c");
                let maks_c: Option<f64> = r.get("suhu_maks_c");
                let aktual: Option<f64> = r.get("suhu_aktual_c");
                let alarm = match (aktual, min_c, maks_c) {
                    (Some(a), Some(mn), _) if a < mn => true,
                    (Some(a), _, Some(mx)) if a > mx => true,
                    _ => false,
                };
                let util = if kap > 0 { (terisi / kap as f64) * 100.0 } else { 0.0 };
                json!({
                    "id": r.get::<String, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "kabupaten_nama": r.get::<String, _>("kabupaten_nama"),
                    "lat": r.get::<f64, _>("lat"),
                    "lng": r.get::<f64, _>("lng"),
                    "kapasitas_ton": kap,
                    "terisi_ton": (terisi * 100.0).round() / 100.0,
                    "utilisasi_persen": (util * 10.0).round() / 10.0,
                    "suhu_target_c": r.get::<Option<f64>, _>("suhu_target_c"),
                    "suhu_aktual_c": aktual,
                    "batas_min_c": min_c,
                    "batas_maks_c": maks_c,
                    "alarm_suhu": alarm,
                    "kelembapan_aktual_pct": r.get::<Option<f64>, _>("kelembapan_aktual_pct"),
                    "telemetri_pada": r.get::<Option<DateTime<Utc>>, _>("telemetri_pada"),
                    "status": r.get::<String, _>("status"),
                })
            })
            .collect();

        let stok_rows = sqlx::query(
            "SELECT s.id::text AS id, s.kode, s.cold_storage_id::text AS cold_storage_id,
                    cs.nama AS cold_storage_nama, s.komoditas_kode,
                    COALESCE(km.nama, s.komoditas_kode) AS komoditas_nama,
                    s.volume_ton, s.masuk_pada, s.kedaluwarsa_pada,
                    GREATEST(0, EXTRACT(DAY FROM (s.kedaluwarsa_pada - NOW()))::int) AS sisa_hari,
                    s.risiko_food_loss, s.pemilik, s.status
               FROM stok_cold_storage s
               JOIN cold_storage cs ON cs.id = s.cold_storage_id
               LEFT JOIN komoditas km ON km.kode = s.komoditas_kode
              WHERE s.status <> 'HABIS'
              ORDER BY s.risiko_food_loss DESC, s.kedaluwarsa_pada ASC
              LIMIT 100",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_cold_storage_stok", e))?;

        let mut total_vol = 0.0_f64;
        let mut risiko_lot = 0_i64;
        let mut risiko_ton = 0.0_f64;
        let stok: Vec<Value> = stok_rows
            .into_iter()
            .map(|r| {
                let vol: f64 = r.get("volume_ton");
                let risiko: f64 = r.get("risiko_food_loss");
                total_vol += vol;
                if risiko >= 0.7 {
                    risiko_lot += 1;
                    risiko_ton += vol;
                }
                json!({
                    "id": r.get::<String, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "cold_storage_id": r.get::<String, _>("cold_storage_id"),
                    "cold_storage_nama": r.get::<String, _>("cold_storage_nama"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "komoditas_nama": r.get::<String, _>("komoditas_nama"),
                    "volume_ton": vol,
                    "masuk_pada": r.get::<DateTime<Utc>, _>("masuk_pada"),
                    "kedaluwarsa_pada": r.get::<DateTime<Utc>, _>("kedaluwarsa_pada"),
                    "sisa_masa_simpan_hari": r.get::<i32, _>("sisa_hari"),
                    "risiko_food_loss": risiko,
                    "pemilik": r.get::<String, _>("pemilik"),
                    "status": r.get::<String, _>("status"),
                })
            })
            .collect();

        let total = stok.len() as i64;
        Ok(json!({
            "fasilitas": fasilitas,
            "stok": stok,
            "meta": {
                "page": 1,
                "limit": 100,
                "total": total,
                "total_pages": 1,
                "volume_hasil_ton": (total_vol * 100.0).round() / 100.0,
            },
            "ringkasan": {
                "total_lot": total,
                "total_volume_ton": (total_vol * 100.0).round() / 100.0,
                "risiko_tinggi_lot": risiko_lot,
                "risiko_tinggi_ton": (risiko_ton * 100.0).round() / 100.0,
                "ambang_risiko_tinggi": 0.7,
            }
        }))
    }

    /// Snapshot-consistent cold-storage stock snapshot using `REPEATABLE READ READ ONLY`.
    pub async fn dashboard_stok_snapshot(&self) -> Result<Vec<Value>, KernelError> {
        let mut tx = crate::begin_repeatable_read_ro(&self.pool).await?;
        let rows = sqlx::query(
            "SELECT id::text AS id, nama, kabupaten_kode, kapasitas_ton, suhu_aktual_c, status::text AS status
               FROM cold_storage ORDER BY nama ASC",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_err("dashboard_stok_snapshot", e))?;
        let _ = tx.commit().await;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<String, _>("id"),
                    "nama": r.get::<String, _>("nama"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "kapasitas_ton": r.get::<i32, _>("kapasitas_ton"),
                    "suhu_aktual_c": r.get::<Option<f64>, _>("suhu_aktual_c"),
                    "status": r.get::<String, _>("status"),
                })
            })
            .collect())
    }

    pub async fn list_intervensi(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT i.id::text AS id, i.kode, i.siklus::text AS siklus, i.tahap, i.judul,
                    i.deskripsi, i.komoditas_kode, i.kabupaten_kode,
                    i.prioritas::text AS prioritas, i.tenggat, i.rekomendasi_ai,
                    i.checklist_selesai, i.checklist_total,
                    i.ews_alert_id, i.versi, i.dibuat_pada, i.selesai_pada, i.dieskalasi_pada,
                    COALESCE(
                        (SELECT json_agg(json_build_object('id', p.id::text, 'nama', p.nama))
                           FROM intervensi_pj ipj
                           JOIN pengguna p ON p.id = ipj.pengguna_id
                          WHERE ipj.intervensi_id = i.id),
                        '[]'::json
                    ) AS pj_json
               FROM intervensi i ORDER BY i.dibuat_pada DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_intervensi", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<String, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "siklus": r.get::<String, _>("siklus"),
                    "tahap": r.get::<String, _>("tahap"),
                    "judul": r.get::<String, _>("judul"),
                    "deskripsi": r.get::<String, _>("deskripsi"),
                    "komoditas_kode": r.get::<Option<String>, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                    "prioritas": r.get::<String, _>("prioritas"),
                    "tenggat": r.get::<DateTime<Utc>, _>("tenggat"),
                    "rekomendasi_ai": r.get::<bool, _>("rekomendasi_ai"),
                    "progres": {
                        "selesai": r.get::<i32, _>("checklist_selesai"),
                        "total": r.get::<i32, _>("checklist_total"),
                    },
                    "penanggung_jawab": r.get::<Value, _>("pj_json"),
                    "ews_alert_id": r.get::<Option<i64>, _>("ews_alert_id").map(|n| n.to_string()),
                    "versi": r.get::<i32, _>("versi"),
                    "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
                    "selesai_pada": r.get::<Option<DateTime<Utc>>, _>("selesai_pada"),
                    "dieskalasi_pada": r.get::<Option<DateTime<Utc>>, _>("dieskalasi_pada"),
                })
            })
            .collect())
    }

    pub async fn list_policy_brief(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT pb.id::text AS id, pb.kode, pb.periode, pb.judul, pb.status::text AS status,
                    pb.ringkasan, COALESCE(pb.halaman, 1) AS halaman,
                    u.nama AS disusun_oleh,
                    COALESCE(jsonb_array_length(pb.rekomendasi), 0)::int AS jumlah_rekomendasi,
                    pb.sumber_narasi, pb.dibuat_pada, pb.diperbarui
               FROM policy_brief pb
               JOIN pengguna u ON u.id = pb.disusun_oleh_id
              ORDER BY pb.kode DESC, pb.dibuat_pada DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_policy_brief", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let sumber_narasi = r.get::<Option<String>, _>("sumber_narasi");
                let label_draf = match sumber_narasi.as_deref() {
                    Some("LLM") => "Draf AI — wajib ditelaah manusia",
                    Some("DEMO") => "Data demo — bukan brief resmi",
                    _ => "Draf otomatis dari templat — wajib ditelaah manusia",
                };
                let dibuat = r.get::<DateTime<Utc>, _>("dibuat_pada");
                let diperbarui = r
                    .get::<Option<DateTime<Utc>>, _>("diperbarui")
                    .unwrap_or(dibuat);
                json!({
                    "id": r.get::<String, _>("id"),
                    "kode": r.get::<String, _>("kode"),
                    "periode": r.get::<String, _>("periode"),
                    "judul": r.get::<String, _>("judul"),
                    "status": r.get::<String, _>("status"),
                    "ringkasan": r.get::<Option<String>, _>("ringkasan").unwrap_or_default(),
                    "disusun_oleh": r.get::<String, _>("disusun_oleh"),
                    "jumlah_rekomendasi": r.get::<i32, _>("jumlah_rekomendasi"),
                    "halaman": r.get::<i32, _>("halaman"),
                    "sumber_narasi": sumber_narasi.unwrap_or_else(|| "TEMPLAT".into()),
                    "label_draf": label_draf,
                    "dibuat_pada": dibuat.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                    "diperbarui": diperbarui.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                })
            })
            .collect())
    }

    pub async fn list_sumber_data(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id::text AS id, kode, nama, penyedia, jenis::text AS jenis,
                    status::text AS status, jadwal_cron, terakhir_jalan, keberhasilan_7h
               FROM sumber_data ORDER BY kode ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_sumber_data", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<String, _>("id"),
                    "kode": r.get::<String, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "penyedia": r.get::<String, _>("penyedia"),
                    "jenis": r.get::<String, _>("jenis"),
                    "status": r.get::<String, _>("status"),
                    "jadwal_cron": r.get::<Option<String>, _>("jadwal_cron"),
                    "terakhir_jalan": r.get::<Option<DateTime<Utc>>, _>("terakhir_jalan"),
                    "keberhasilan_7h": r.get::<Option<f64>, _>("keberhasilan_7h"),
                })
            })
            .collect())
    }

    pub async fn list_prediksi(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari,
                    nilai, bawah, atas, model_versi, sumber
               FROM prediksi_harga ORDER BY tanggal_target DESC, id DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_prediksi", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let t: NaiveDate = r.get("tanggal_target");
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "tanggal_target": t.format("%Y-%m-%d").to_string(),
                    "horizon_hari": r.get::<i32, _>("horizon_hari"),
                    "nilai": r.get::<i32, _>("nilai"),
                    "bawah": r.get::<i32, _>("bawah"),
                    "atas": r.get::<i32, _>("atas"),
                    "model_versi": r.get::<String, _>("model_versi"),
                    "sumber": r.get::<String, _>("sumber"),
                })
            })
            .collect())
    }

    pub async fn list_model_registry(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, komoditas_kode, nama, versi, mape, drift,
                    status::text AS status, algorithm, dilatih_pada
               FROM model_registry ORDER BY dilatih_pada DESC NULLS LAST, id DESC LIMIT 100",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_model_registry", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "nama": r.get::<String, _>("nama"),
                    "versi": r.get::<String, _>("versi"),
                    "mape": r.get::<Option<f64>, _>("mape"),
                    "drift": r.get::<Option<f64>, _>("drift"),
                    "status": r.get::<String, _>("status"),
                    "algorithm": r.get::<Option<String>, _>("algorithm"),
                    "dilatih_pada": r.get::<Option<DateTime<Utc>>, _>("dilatih_pada"),
                })
            })
            .collect())
    }

    pub async fn list_gangguan_jalan(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id::text AS id, kode, judul, jenis, tingkat, kabupaten_kode,
                    ruas_jalan, lat, lng, radius_m, aktif
               FROM gangguan_jalan ORDER BY dibuat_pada DESC LIMIT 200",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_gangguan_jalan", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<String, _>("id"),
                    "kode": r.get::<String, _>("kode"),
                    "judul": r.get::<String, _>("judul"),
                    "jenis": r.get::<String, _>("jenis"),
                    "tingkat": r.get::<String, _>("tingkat"),
                    "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                    "ruas_jalan": r.get::<Option<String>, _>("ruas_jalan"),
                    "lat": r.get::<f64, _>("lat"),
                    "lng": r.get::<f64, _>("lng"),
                    "radius_m": r.get::<i32, _>("radius_m"),
                    "aktif": r.get::<bool, _>("aktif"),
                })
            })
            .collect())
    }

    pub async fn list_ml_cycles(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT cycle_id, cycle_timestamp, data_cutoff, duration_ms, status, pesan,
                    versi_kode, s3_serving_prefix, manifest_uri, is_synthetic, run_origin
               FROM ml_training_cycles
              WHERE NOT is_synthetic
              ORDER BY cycle_timestamp DESC LIMIT $1",
        )
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_ml_cycles", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let cutoff: Option<NaiveDate> = r.get("data_cutoff");
                json!({
                    "cycle_id": r.get::<String, _>("cycle_id"),
                    "cycle_timestamp": r.get::<DateTime<Utc>, _>("cycle_timestamp"),
                    "data_cutoff": cutoff.map(|d| d.format("%Y-%m-%d").to_string()),
                    "duration_ms": r.get::<Option<i64>, _>("duration_ms"),
                    "status": r.get::<String, _>("status"),
                    "pesan": r.get::<Option<String>, _>("pesan"),
                    "versi_kode": r.get::<Option<String>, _>("versi_kode"),
                    "s3_serving_prefix": r.get::<Option<String>, _>("s3_serving_prefix"),
                    "manifest_uri": r.get::<Option<String>, _>("manifest_uri"),
                    "is_synthetic": r.get::<bool, _>("is_synthetic"),
                    "run_origin": r.get::<String, _>("run_origin"),
                })
            })
            .collect())
    }

    pub async fn list_ml_freshness(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT DISTINCT ON (sumber) run_id, crawler, sumber, dataset, crawl_date,
                    status, jumlah_baru, last_available_date, s3_prefix, selesai
               FROM crawl_runs
              ORDER BY sumber, (status = 'SKIPPED'), selesai DESC NULLS LAST, created_at DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_err("list_ml_freshness", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let cd: Option<NaiveDate> = r.get("crawl_date");
                let lad: Option<NaiveDate> = r.get("last_available_date");
                json!({
                    "run_id": r.get::<String, _>("run_id"),
                    "crawler": r.get::<String, _>("crawler"),
                    "sumber": r.get::<String, _>("sumber"),
                    "dataset": r.get::<Option<String>, _>("dataset"),
                    "crawl_date": cd.map(|d| d.format("%Y-%m-%d").to_string()),
                    "status": r.get::<String, _>("status"),
                    "jumlah_baru": r.get::<Option<i32>, _>("jumlah_baru"),
                    "last_available_date": lad.map(|d| d.format("%Y-%m-%d").to_string()),
                    "s3_prefix": r.get::<Option<String>, _>("s3_prefix"),
                    "selesai": r.get::<Option<DateTime<Utc>>, _>("selesai"),
                })
            })
            .collect())
    }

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

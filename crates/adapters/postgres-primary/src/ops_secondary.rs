//! Live SQLx operations for secondary mutations & fail-closed `CakupanPeran` row-level scoping:
//! - `04` Master Data details, proposals, cancel, bulk, safe pasar delete, & emergency direct CRUD (`ETag`/`If-Match`)
//! - `06` Harga & `08` Dashboard Operasional fail-closed `CakupanPeran` loaded live from PostgreSQL
//! - `13` Cold Storage patch facility, bulk, & `Idempotency-Key` stock transactions
//! - `14` Intervensi create (w/ advisory-lock anti-duplicate `ews_alert_id` guard), submit approval, & bulk

use chrono::{DateTime, Duration, Utc};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

// ── Fail-Closed Row Scope (`CakupanPeran`, verbatim Go `harga/domain/cakupan.go`) ──

const PROVINCE_WIDE_ROLES: &[&str] = &[
    "STRATEGIS_FMIPA",
    "STRATEGIS_BI",
    "STRATEGIS_BPS",
    "STRATEGIS_DJPB",
    "MANAJER_PROGRAM",
    "MANAJER_DATA",
    "MANAJER_KEBIJAKAN",
    "MANAJER_PEMBIAYAAN",
    "MANAJER_RISIKO",
    "MANAJER_MUTU",
    "ADMIN_SISTEM",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CakupanPeran {
    pub semua: bool,
    pub kabupaten_kode: Option<String>,
    pub pemilik_id: Option<Uuid>,
}

impl CakupanPeran {
    /// Derive least-privilege row scope purely from role & DB-assigned `kabupaten_kode`.
    /// Unknown roles or coordinators without `kabupaten_kode` ALWAYS fail closed to own rows only.
    pub fn from_role(role: &str, kabupaten_kode: Option<String>, user_id: Uuid) -> Self {
        let kab = kabupaten_kode.filter(|s| !s.trim().is_empty());
        match role {
            "OPS_KOORDINATOR" | "OPS_AGREGATOR" => Self {
                semua: false,
                kabupaten_kode: kab,
                pemilik_id: Some(user_id),
            },
            "OPS_MAHASISWA" => Self {
                semua: false,
                kabupaten_kode: None,
                pemilik_id: Some(user_id),
            },
            r if PROVINCE_WIDE_ROLES.contains(&r) => Self {
                semua: true,
                kabupaten_kode: None,
                pemilik_id: Some(user_id),
            },
            _ => Self {
                semua: false,
                kabupaten_kode: None,
                pemilik_id: Some(user_id),
            },
        }
    }

    pub fn closed() -> Self {
        Self {
            semua: false,
            kabupaten_kode: None,
            pemilik_id: None,
        }
    }

    pub fn allows_entry(&self, kab: Option<&str>, owner: Option<Uuid>) -> bool {
        if self.semua {
            return true;
        }
        if let (Some(my_kab), Some(entry_kab)) = (&self.kabupaten_kode, kab)
            && my_kab == entry_kab
        {
            return true;
        }
        self.pemilik_id.is_some() && owner.is_some() && self.pemilik_id == owner
    }

    /// Two-endpoint logistics route scope check: allowed when either origin or destination matches.
    pub fn allows_two_endpoints(&self, asal_kab: &str, tujuan_kab: &str) -> bool {
        if self.semua {
            return true;
        }
        match &self.kabupaten_kode {
            Some(my_kab) => asal_kab == my_kab || tujuan_kab == my_kab,
            None => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PgSecondaryOps {
    pool: PgPool,
}

impl PgSecondaryOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Load fresh `CakupanPeran` directly from `pengguna` (never trusts stale JWT `kab` claim).
    /// Non-existent or inactive users fail closed to `CakupanPeran::closed()`.
    pub async fn load_cakupan_from_db(&self, user_id: Uuid) -> Result<CakupanPeran, KernelError> {
        let row = sqlx::query(
            "SELECT peran::text AS peran, kabupaten_kode FROM pengguna WHERE id = $1 AND status = 'AKTIF' LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("load_cakupan_from_db", e))?;
        Ok(match row {
            Some(r) => {
                let role: String = r.get("peran");
                let kab: Option<String> = r.get("kabupaten_kode");
                CakupanPeran::from_role(&role, kab, user_id)
            }
            None => CakupanPeran::closed(),
        })
    }

    // ── 04: Master Data Details, Proposals, Cancel, Bulk & Emergency Direct CRUD ──

    pub async fn get_wilayah_detail(&self, kode: &str) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT kode, nama, provinsi_kode, jenis, ibukota, lat, lng
               FROM kabupaten WHERE kode = $1 LIMIT 1",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_wilayah_detail", e))?;
        Ok(row.map(|r| {
            json!({
                "kode": r.get::<String, _>("kode"),
                "nama": r.get::<String, _>("nama"),
                "provinsi_kode": r.get::<String, _>("provinsi_kode"),
                "jenis": r.get::<String, _>("jenis"),
                "ibukota": r.get::<String, _>("ibukota"),
                "lat": r.get::<f64, _>("lat"),
                "lng": r.get::<f64, _>("lng"),
            })
        }))
    }

    pub async fn get_pasar_detail(&self, kode: &str) -> Result<Option<(Value, i32)>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, nama, kabupaten_kode, kecamatan_kode, lat, lng, radius_meter, aktif, versi
               FROM pasar WHERE kode = $1 LIMIT 1",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_pasar_detail", e))?;
        Ok(row.map(|r| {
            let versi: i32 = r.get("versi");
            (
                json!({
                    "id": r.get::<i64, _>("id"),
                    "kode": r.get::<String, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "kecamatan_kode": r.get::<Option<String>, _>("kecamatan_kode"),
                    "lat": r.get::<f64, _>("lat"),
                    "lng": r.get::<f64, _>("lng"),
                    "radius_meter": r.get::<i32, _>("radius_meter"),
                    "aktif": r.get::<bool, _>("aktif"),
                    "versi": versi,
                }),
                versi,
            )
        }))
    }

    pub async fn get_kecamatan_detail(&self, kode: &str) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, nama, kabupaten_kode, kode_dagri
               FROM kecamatan WHERE kode = $1 LIMIT 1",
        )
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_kecamatan_detail", e))?;
        Ok(row.map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "kode": r.get::<String, _>("kode"),
                "nama": r.get::<String, _>("nama"),
                "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                "kode_dagri": r.get::<Option<String>, _>("kode_dagri"),
            })
        }))
    }

    pub async fn get_perubahan_detail(&self, id: i64) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, entitas, entitas_id, jenis, versi, status::text AS status,
                    perubahan, sebelum, alasan, alasan_penolakan,
                    diajukan_oleh_id::text AS diajukan_oleh_id,
                    disetujui_oleh_id::text AS disetujui_oleh_id,
                    dibuat_pada, disetujui_pada, ditolak_pada
               FROM perubahan_master WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_perubahan_detail", e))?;
        Ok(row.map(|r| {
            json!({
                "id": r.get::<i64, _>("id").to_string(),
                "kode": r.get::<Option<String>, _>("kode"),
                "entitas": r.get::<String, _>("entitas"),
                "entitas_id": r.get::<String, _>("entitas_id"),
                "jenis": r.get::<String, _>("jenis"),
                "versi": r.get::<i32, _>("versi"),
                "status": r.get::<String, _>("status"),
                "perubahan": r.get::<Value, _>("perubahan"),
                "sebelum": r.get::<Value, _>("sebelum"),
                "alasan": r.get::<Option<String>, _>("alasan"),
                "alasan_penolakan": r.get::<Option<String>, _>("alasan_penolakan"),
                "diajukan_oleh_id": r.get::<Option<String>, _>("diajukan_oleh_id"),
                "disetujui_oleh_id": r.get::<Option<String>, _>("disetujui_oleh_id"),
                "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
                "disetujui_pada": r.get::<Option<DateTime<Utc>>, _>("disetujui_pada"),
                "ditolak_pada": r.get::<Option<DateTime<Utc>>, _>("ditolak_pada"),
            })
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_perubahan_master_tx(
        &self,
        entitas: &str,
        entitas_id: &str,
        jenis: &str,
        perubahan: &Value,
        alasan: Option<&str>,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<i64, KernelError> {
        let jenis_u = jenis.trim().to_ascii_uppercase();
        if !matches!(jenis_u.as_str(), "TAMBAH" | "UBAH" | "TINJAU") {
            return Err(KernelError::Validation("jenis perubahan harus TAMBAH, UBAH, atau TINJAU".into()));
        }
        if !perubahan.is_object() {
            return Err(KernelError::Validation("field perubahan harus berupa objek JSON".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("cr_perub_begin", e))?;
        let next_v: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(versi), 0) + 1 FROM perubahan_master WHERE entitas = $1 AND entitas_id = $2",
        )
        .bind(entitas)
        .bind(entitas_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(1);

        let id: i64 = sqlx::query_scalar(
            "INSERT INTO perubahan_master (entitas, entitas_id, jenis, versi, perubahan, alasan, diajukan_oleh_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             RETURNING id",
        )
        .bind(entitas)
        .bind(entitas_id)
        .bind(&jenis_u)
        .bind(next_v)
        .bind(perubahan)
        .bind(alasan)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                KernelError::Conflict("masih ada usulan MENUNGGU untuk entitas ini".into())
            }
            _ => map_db("cr_perub_insert", e),
        })?;

        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "AJUKAN_PERUBAHAN_MASTER".into(),
            entitas: entitas.to_string(),
            entitas_id: entitas_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "perubahan_id": id, "jenis": jenis_u })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cr_perub_commit", e))?;
        Ok(id)
    }

    pub async fn cancel_perubahan_master_tx(
        &self,
        id: i64,
        caller_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("cancel_perub_begin", e))?;
        let row = sqlx::query(
            "SELECT entitas, entitas_id, status::text AS status, diajukan_oleh_id
               FROM perubahan_master WHERE id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("cancel_perub_lock", e))?;
        let Some(r) = row else {
            return Err(KernelError::NotFound("usulan perubahan tidak ditemukan".into()));
        };
        let status: String = r.get("status");
        let owner: Uuid = r.get("diajukan_oleh_id");
        let entitas: String = r.get("entitas");
        let entitas_id: String = r.get("entitas_id");
        if status != "MENUNGGU" {
            return Err(KernelError::Conflict("hanya usulan berstatus MENUNGGU yang dapat dibatalkan".into()));
        }
        if owner != caller_id {
            return Err(KernelError::Forbidden("hanya pengaju asli yang dapat membatalkan usulan ini".into()));
        }
        sqlx::query("DELETE FROM perubahan_master WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("cancel_perub_del", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(caller_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BATALKAN_PERUBAHAN_MASTER".into(),
            entitas,
            entitas_id,
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "perubahan_id": id, "status": "MENUNGGU" })),
            sesudah: None,
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cancel_perub_commit", e))?;
        Ok(())
    }

    pub async fn delete_pasar_safe(
        &self,
        kode: &str,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("del_pasar_begin", e))?;
        let res = sqlx::query("DELETE FROM pasar WHERE kode = $1")
            .bind(kode)
            .execute(&mut *tx)
            .await;
        match res {
            Ok(done) => {
                if done.rows_affected() > 0 {
                    let event = AuditWriteEvent {
                        aktor_id: None,
                        aktor_nama: None,
                        aktor_email: None,
                        aktor_peran: None,
                        aksi: "HAPUS_PASAR".into(),
                        entitas: "pasar".into(),
                        entitas_id: kode.to_string(),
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
                }
                tx.commit().await.map_err(|e| map_db("del_pasar_commit", e))?;
                Ok(done.rows_affected() > 0)
            }
            Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23503") => {
                Err(KernelError::Conflict(format!(
                    "pasar '{kode}' tidak dapat dihapus karena masih dirujuk data lain"
                )))
            }
            Err(e) => Err(map_db("del_pasar_exec", e)),
        }
    }

    pub async fn bulk_komoditas_proposal_tx(
        &self,
        kodes: &[String],
        alasan: Option<&str>,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_kom_begin", e))?;
        let mut created = 0u64;
        for kode in kodes {
            let res = sqlx::query(
                "INSERT INTO perubahan_master (entitas, entitas_id, jenis, versi, perubahan, alasan, diajukan_oleh_id)
                 VALUES ('komoditas', $1, 'TINJAU', 1, $2, $3, $4)
                 ON CONFLICT DO NOTHING",
            )
            .bind(kode)
            .bind(json!({ "kode": kode, "tindakan": "tinjau_bulk" }))
            .bind(alasan)
            .bind(actor_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_kom_ins", e))?;
            created += res.rows_affected();
        }
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_USULAN_KOMODITAS".into(),
            entitas: "komoditas".into(),
            entitas_id: format!("bulk:{created}"),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "jumlah_usulan": created })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_kom_commit", e))?;
        Ok(created)
    }

    /// Go-parity `POST /v1/master/komoditas/bulk` (`ajukan_perubahan` | `setujui` | `arsipkan`):
    /// evaluates each unique code independently and returns `{ berhasil, gagal, rincian }`.
    pub async fn bulk_komoditas_action_tx(
        &self,
        kodes: &[String],
        action: &str,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<Value, KernelError> {
        let (allowed_from, target_status, bump_version, syarat) = match action {
            "ajukan_perubahan" => (
                &["AKTIF"][..],
                "MENUNGGU_PERSETUJUAN",
                false,
                "hanya komoditas berstatus Aktif yang dapat diajukan",
            ),
            "setujui" => (
                &["MENUNGGU_PERSETUJUAN"][..],
                "AKTIF",
                true,
                "hanya komoditas yang menunggu persetujuan yang dapat disetujui",
            ),
            "arsipkan" => (
                &["AKTIF", "MENUNGGU_PERSETUJUAN"][..],
                "DIARSIPKAN",
                false,
                "hanya komoditas Aktif atau menunggu persetujuan yang dapat diarsipkan",
            ),
            _ => return Err(KernelError::Validation("Aksi tidak valid".into())),
        };

        let mut seen = std::collections::HashSet::new();
        let mut unik = Vec::new();
        for k in kodes {
            let trimmed = k.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                unik.push(trimmed.to_string());
            }
        }
        if unik.is_empty() {
            return Err(KernelError::Validation("Daftar kode komoditas wajib diisi".into()));
        }

        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_kom_act_begin", e))?;
        let mut berhasil_kodes = Vec::new();
        let mut gagal_kodes = Vec::new();
        let mut rincian = Vec::with_capacity(unik.len());

        for kode in &unik {
            let status_opt: Option<String> = sqlx::query_scalar(
                "SELECT status::text FROM komoditas WHERE kode = $1 FOR UPDATE",
            )
            .bind(kode)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_kom_act_lock", e))?;

            let Some(cur_status) = status_opt else {
                gagal_kodes.push(kode.clone());
                rincian.push(json!({ "kode": kode, "berhasil": false, "pesan": "Komoditas tidak ditemukan" }));
                continue;
            };
            if !allowed_from.contains(&cur_status.as_str()) {
                gagal_kodes.push(kode.clone());
                rincian.push(json!({
                    "kode": kode,
                    "berhasil": false,
                    "pesan": format!("Status {cur_status} tidak sesuai: {syarat}"),
                }));
                continue;
            }

            let done = if bump_version {
                sqlx::query(
                    "UPDATE komoditas SET status = $2::status_master, versi = versi + 1 WHERE kode = $1 AND status = $3::status_master",
                )
                .bind(kode)
                .bind(target_status)
                .bind(&cur_status)
                .execute(&mut *tx)
                .await
            } else {
                sqlx::query(
                    "UPDATE komoditas SET status = $2::status_master WHERE kode = $1 AND status = $3::status_master",
                )
                .bind(kode)
                .bind(target_status)
                .bind(&cur_status)
                .execute(&mut *tx)
                .await
            }
            .map_err(|e| map_db("bulk_kom_act_upd", e))?;

            if done.rows_affected() == 0 {
                gagal_kodes.push(kode.clone());
                rincian.push(json!({
                    "kode": kode,
                    "berhasil": false,
                    "pesan": "Status berubah saat diproses; muat ulang lalu coba lagi",
                }));
                continue;
            }

            if action == "ajukan_perubahan" {
                let _ = sqlx::query(
                    "INSERT INTO perubahan_master (entitas, entitas_id, jenis, versi, perubahan, alasan, diajukan_oleh_id)
                     VALUES ('komoditas', $1, 'TINJAU', 1, '{}'::jsonb, 'Diajukan lewat aksi massal', $2)
                     ON CONFLICT DO NOTHING",
                )
                .bind(kode)
                .bind(actor_id)
                .execute(&mut *tx)
                .await;
            } else if action == "setujui" {
                sqlx::query(
                    "UPDATE perubahan_master
                        SET status = 'DISETUJUI'::status_persetujuan, disetujui_oleh_id = $2, disetujui_pada = NOW()
                      WHERE entitas = 'komoditas' AND entitas_id = $1 AND status = 'MENUNGGU'::status_persetujuan",
                )
                .bind(kode)
                .bind(actor_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("bulk_kom_act_approve_pm", e))?;
            }

            berhasil_kodes.push(kode.clone());
            rincian.push(json!({ "kode": kode, "berhasil": true, "pesan": "" }));
        }

        let berhasil = berhasil_kodes.len();
        let gagal = gagal_kodes.len();
        if berhasil > 0 {
            let event = AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: format!("BULK_{action}"),
                entitas: "komoditas".into(),
                entitas_id: format!("{berhasil} komoditas"),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: None,
                metadata: Some(json!({ "kode": berhasil_kodes, "gagal": gagal_kodes })),
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("bulk_kom_act_commit", e))?;
        Ok(json!({
            "berhasil": berhasil,
            "gagal": gagal,
            "rincian": rincian,
        }))
    }

    pub async fn direct_master_create_tx(
        &self,
        entitas: &str,
        body: &Value,
        principal: Option<&Principal>,
    ) -> Result<(String, i32), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("dir_m_cr_begin", e))?;
        let (kode, versi) = match entitas {
            "pasar" => {
                let kode = body["kode"].as_str().ok_or_else(|| KernelError::Validation("kode wajib".into()))?;
                let nama = body["nama"].as_str().ok_or_else(|| KernelError::Validation("nama wajib".into()))?;
                let kab = body["kabupaten_kode"].as_str().ok_or_else(|| KernelError::Validation("kabupaten_kode wajib".into()))?;
                let lat = body["lat"].as_f64().unwrap_or(5.55);
                let lng = body["lng"].as_f64().unwrap_or(95.32);
                sqlx::query(
                    "INSERT INTO pasar (kode, nama, kabupaten_kode, lat, lng, aktif, versi)
                     VALUES ($1, $2, $3, $4, $5, true, 1)",
                )
                .bind(kode)
                .bind(nama)
                .bind(kab)
                .bind(lat)
                .bind(lng)
                .execute(&mut *tx)
                .await
                .map_err(|e| match &e {
                    sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                        KernelError::Conflict(format!("pasar '{kode}' sudah ada"))
                    }
                    _ => KernelError::Validation(format!("gagal tambah pasar: {e}")),
                })?;
                (kode.to_string(), 1)
            }
            "komoditas" => {
                let kode = body["kode"].as_str().ok_or_else(|| KernelError::Validation("kode wajib".into()))?;
                let nama = body["nama"].as_str().ok_or_else(|| KernelError::Validation("nama wajib".into()))?;
                let kategori = body["kategori"].as_str().unwrap_or("PANGAN");
                let satuan = body["satuan"].as_str().unwrap_or("kg");
                let harga_acuan = body["harga_acuan"].as_i64().unwrap_or(10_000) as i32;
                sqlx::query(
                    "INSERT INTO komoditas (kode, nama, kategori, satuan, harga_acuan, shelf_life_hari, pilot)
                     VALUES ($1, $2, $3, $4, $5, 7, false)",
                )
                .bind(kode)
                .bind(nama)
                .bind(kategori)
                .bind(satuan)
                .bind(harga_acuan)
                .execute(&mut *tx)
                .await
                .map_err(|e| match &e {
                    sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                        KernelError::Conflict(format!("komoditas '{kode}' sudah ada"))
                    }
                    _ => KernelError::Validation(format!("gagal tambah komoditas: {e}")),
                })?;
                (kode.to_string(), 1)
            }
            other => {
                return Err(KernelError::Validation(format!(
                    "entitas master langsung '{other}' tidak didukung (gunakan pasar|komoditas)"
                )));
            }
        };

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "MASTER_LANGSUNG_TAMBAH".into(),
            entitas: entitas.to_string(),
            entitas_id: kode.clone(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(body.clone()),
            metadata: Some(json!({ "darurat_superadmin": true })),
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("dir_m_cr_commit", e))?;
        Ok((kode, versi))
    }

    pub async fn direct_master_update_tx(
        &self,
        entitas: &str,
        kode: &str,
        body: &Value,
        expected_versi: Option<i32>,
        principal: Option<&Principal>,
    ) -> Result<i32, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("dir_m_up_begin", e))?;
        let new_versi = match entitas {
            "pasar" => {
                let cur_v: Option<i32> = sqlx::query_scalar("SELECT versi FROM pasar WHERE kode = $1 FOR UPDATE")
                    .bind(kode)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| map_db("dir_m_up_lock", e))?;
                let Some(cur_v) = cur_v else {
                    return Err(KernelError::NotFound(format!("pasar '{kode}' tidak ditemukan")));
                };
                if let Some(exp) = expected_versi
                    && exp != cur_v
                {
                    return Err(KernelError::Conflict(format!(
                        "konflik ETag/versi pasar (diharapkan {exp}, aktual {cur_v})"
                    )));
                }
                let nv = cur_v + 1;
                sqlx::query(
                    "UPDATE pasar
                        SET nama = COALESCE($2, nama),
                            aktif = COALESCE($3, aktif),
                            versi = $4
                      WHERE kode = $1",
                )
                .bind(kode)
                .bind(body["nama"].as_str())
                .bind(body["aktif"].as_bool())
                .bind(nv)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("dir_m_up_exec", e))?;
                nv
            }
            "komoditas" => {
                let res = sqlx::query(
                    "UPDATE komoditas
                        SET nama = COALESCE($2, nama),
                            harga_acuan = COALESCE($3, harga_acuan)
                      WHERE kode = $1",
                )
                .bind(kode)
                .bind(body["nama"].as_str())
                .bind(body["harga_acuan"].as_i64().map(|v| v as i32))
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("dir_m_up_kom", e))?;
                if res.rows_affected() == 0 {
                    return Err(KernelError::NotFound(format!("komoditas '{kode}' tidak ditemukan")));
                }
                1
            }
            other => {
                return Err(KernelError::Validation(format!(
                    "entitas master langsung '{other}' tidak didukung (gunakan pasar|komoditas)"
                )));
            }
        };

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "MASTER_LANGSUNG_UBAH".into(),
            entitas: entitas.to_string(),
            entitas_id: kode.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(body.clone()),
            metadata: Some(json!({ "darurat_superadmin": true, "versi": new_versi })),
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("dir_m_up_commit", e))?;
        Ok(new_versi)
    }

    pub async fn direct_master_delete_tx(
        &self,
        entitas: &str,
        kode: &str,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        match entitas {
            "pasar" => self.delete_pasar_safe(kode, principal).await,
            "komoditas" => {
                let mut tx = self.pool.begin().await.map_err(|e| map_db("dir_m_del_begin", e))?;
                let res = sqlx::query("DELETE FROM komoditas WHERE kode = $1")
                    .bind(kode)
                    .execute(&mut *tx)
                    .await;
                match res {
                    Ok(done) => {
                        if done.rows_affected() > 0 {
                            let event = AuditWriteEvent {
                                aktor_id: None,
                                aktor_nama: None,
                                aktor_email: None,
                                aktor_peran: None,
                                aksi: "MASTER_LANGSUNG_HAPUS".into(),
                                entitas: "komoditas".into(),
                                entitas_id: kode.to_string(),
                                hasil: "BERHASIL".into(),
                                ip: None,
                                user_agent: None,
                                correlation_id: None,
                                sebelum: None,
                                sesudah: None,
                                metadata: Some(json!({ "darurat_superadmin": true })),
                            }
                            .with_principal(principal);
                            record_audit_tx(&mut tx, &event).await?;
                        }
                        tx.commit().await.map_err(|e| map_db("dir_m_del_commit", e))?;
                        Ok(done.rows_affected() > 0)
                    }
                    Err(sqlx::Error::Database(db)) if db.code().as_deref() == Some("23503") => {
                        Err(KernelError::Conflict(format!("komoditas '{kode}' masih dirujuk data lain")))
                    }
                    Err(e) => Err(map_db("dir_m_del_exec", e)),
                }
            }
            other => Err(KernelError::Validation(format!(
                "entitas master langsung '{other}' tidak didukung (gunakan pasar|komoditas)"
            ))),
        }
    }

    // ── 06: Scoped Harga Helpers ────────────────────────────────────────────

    pub async fn list_harga_scoped(
        &self,
        cakupan: &CakupanPeran,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        if !cakupan.semua && cakupan.kabupaten_kode.is_none() && cakupan.pemilik_id.is_none() {
            return Ok((vec![], 0));
        }
        let total: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)
               FROM entri_harga e
               JOIN pasar p ON p.kode = e.pasar_id
              WHERE ($1::bool OR ($2::text IS NOT NULL AND p.kabupaten_kode = $2) OR ($3::uuid IS NOT NULL AND e.petugas_id = $3))",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("count_harga_scoped", e))?;

        let rows = sqlx::query(
            "SELECT e.id, e.kode, e.komoditas_kode, e.pasar_id, p.kabupaten_kode,
                    e.tipe::text AS tipe, e.harga, e.satuan, e.status::text AS status,
                    e.sumber::text AS sumber, e.dicatat_pada
               FROM entri_harga e
               JOIN pasar p ON p.kode = e.pasar_id
              WHERE ($1::bool OR ($2::text IS NOT NULL AND p.kabupaten_kode = $2) OR ($3::uuid IS NOT NULL AND e.petugas_id = $3))
              ORDER BY e.dicatat_pada DESC, e.id DESC
              LIMIT $4 OFFSET $5",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(cakupan.pemilik_id)
        .bind(limit.clamp(1, 200))
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_harga_scoped", e))?;

        let items = rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "pasar_id": r.get::<String, _>("pasar_id"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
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

    pub async fn get_harga_scope_owner(&self, id: i64) -> Result<Option<(String, Option<Uuid>)>, KernelError> {
        let row = sqlx::query(
            "SELECT p.kabupaten_kode, e.petugas_id
               FROM entri_harga e
               JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_harga_scope_owner", e))?;
        Ok(row.map(|r| (r.get("kabupaten_kode"), r.get("petugas_id"))))
    }

    // ── 08: Scoped Logistics & Stok Helpers ─────────────────────────────────

    pub async fn dashboard_logistik_scoped(&self, cakupan: &CakupanPeran) -> Result<Value, KernelError> {
        let mut tx = crate::begin_repeatable_read_ro(&self.pool).await?;
        let today = Utc::now().date_naive();
        let dari = today - chrono::Duration::days(6);

        let rute_rows = sqlx::query(
            "SELECT r.id, COALESCE(r.kode, r.id::text) AS kode,
                    r.asal_kode, COALESCE(ka.nama, r.asal_kode) AS asal,
                    r.tujuan_kode, COALESCE(kt.nama, r.tujuan_kode) AS tujuan,
                    r.komoditas_kode, COALESCE(ko.nama, r.komoditas_kode) AS komoditas_nama,
                    r.volume_ton::float8 AS volume_ton, r.jarak_km,
                    r.jam_tempuh::float8 AS jam_tempuh, r.biaya, r.status, r.sumber, r.dibuat_pada
               FROM rute_distribusi r
               LEFT JOIN kabupaten ka ON ka.kode = r.asal_kode
               LEFT JOIN kabupaten kt ON kt.kode = r.tujuan_kode
               LEFT JOIN komoditas ko ON ko.kode = r.komoditas_kode
              WHERE ($1::bool OR ($2::text IS NOT NULL AND (r.asal_kode = $2 OR r.tujuan_kode = $2)))
              ORDER BY r.volume_ton DESC, r.asal_kode, r.tujuan_kode
              LIMIT 200",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("dash_logistik_scoped", e))?;

        let mut total_vol = 0.0f64;
        let mut total_biaya = 0i64;
        let mut items = Vec::with_capacity(rute_rows.len());
        for r in rute_rows {
            let vol: f64 = r.get("volume_ton");
            let biaya: i64 = r.get("biaya");
            total_vol += vol;
            total_biaya += biaya;
            items.push(json!({
                "id": r.get::<i64, _>("id").to_string(),
                "kode": r.get::<String, _>("kode"),
                "asal_kode": r.get::<String, _>("asal_kode"),
                "asal": r.get::<String, _>("asal"),
                "tujuan_kode": r.get::<String, _>("tujuan_kode"),
                "tujuan": r.get::<String, _>("tujuan"),
                "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                "komoditas_nama": r.get::<String, _>("komoditas_nama"),
                "volume_ton": vol,
                "jarak_km": r.get::<i32, _>("jarak_km"),
                "jam_tempuh": r.get::<f64, _>("jam_tempuh"),
                "biaya": biaya,
                "status": r.get::<String, _>("status"),
                "sumber": r.get::<String, _>("sumber"),
                "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
            }));
        }

        // Aggregate 7-day stock movements (`transaksi_stok`) matching Go shape.
        let mov_rows = sqlx::query(
            "SELECT t.jenis, count(*)::bigint AS jumlah, COALESCE(sum(t.volume_ton), 0)::float8 AS vol
               FROM transaksi_stok t
               LEFT JOIN cold_storage ca ON ca.id = t.fasilitas_asal_id
               LEFT JOIN cold_storage ct ON ct.id = t.fasilitas_tujuan_id
              WHERE t.waktu >= $3::date::timestamptz
                AND ($1::bool OR ($2::text IS NOT NULL AND (ca.kabupaten_kode = $2 OR ct.kabupaten_kode = $2)))
              GROUP BY t.jenis",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .bind(dari)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("dash_logistik_mov", e))?;

        let (mut m_cnt, mut m_vol, mut k_cnt, mut k_vol, mut p_cnt, mut p_vol) =
            (0i64, 0.0f64, 0i64, 0.0f64, 0i64, 0.0f64);
        for r in mov_rows {
            let jenis: String = r.get("jenis");
            let cnt: i64 = r.get("jumlah");
            let vol: f64 = r.get("vol");
            match jenis.as_str() {
                "MASUK" => { m_cnt = cnt; m_vol = vol; }
                "KELUAR" => { k_cnt = cnt; k_vol = vol; }
                "PINDAH" => { p_cnt = cnt; p_vol = vol; }
                _ => {}
            }
        }

        let _ = tx.commit().await;
        Ok(json!({
            "dari": dari.format("%Y-%m-%d").to_string(),
            "sampai": today.format("%Y-%m-%d").to_string(),
            "ringkasan": {
                "masuk": { "jumlah": m_cnt, "volume_ton": m_vol },
                "keluar": { "jumlah": k_cnt, "volume_ton": k_vol },
                "pindah": { "jumlah": p_cnt, "volume_ton": p_vol },
            },
            "komoditas": [],
            "terbaru": [],
            "rute": {
                "jumlah": items.len(),
                "volume_ton": total_vol,
                "biaya": total_biaya,
                "items": items,
            }
        }))
    }

    pub async fn dashboard_stok_scoped(&self, cakupan: &CakupanPeran) -> Result<Value, KernelError> {
        let mut tx = crate::begin_repeatable_read_ro(&self.pool).await?;
        let today = Utc::now().date_naive();

        let (kapasitas_ton, fasilitas_operasional): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(sum(kapasitas_ton), 0)::bigint, count(*)::bigint
               FROM cold_storage
              WHERE status::text = 'OPERASIONAL'
                AND ($1::bool OR ($2::text IS NOT NULL AND kabupaten_kode = $2))",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("dash_stok_fas", e))?;

        let kom_rows = sqlx::query(
            "SELECT s.komoditas_kode, COALESCE(ko.nama, s.komoditas_kode) AS komoditas_nama,
                    COALESCE(sum(s.volume_ton), 0)::float8 AS total_ton,
                    count(*)::bigint AS jumlah_lot,
                    count(DISTINCT s.cold_storage_id)::bigint AS jumlah_fasilitas,
                    COALESCE(sum(CASE WHEN s.kedaluwarsa_pada <= NOW() + INTERVAL '7 days' AND s.kedaluwarsa_pada > NOW() THEN s.volume_ton ELSE 0 END), 0)::float8 AS mendekati_kedaluwarsa_ton,
                    COALESCE(sum(CASE WHEN s.risiko_food_loss >= 0.6 THEN s.volume_ton ELSE 0 END), 0)::float8 AS risiko_tinggi_ton
               FROM stok_cold_storage s
               JOIN cold_storage c ON c.id = s.cold_storage_id
               LEFT JOIN komoditas ko ON ko.kode = s.komoditas_kode
              WHERE s.status <> 'HABIS'
                AND s.kedaluwarsa_pada > NOW()
                AND c.status::text = 'OPERASIONAL'
                AND ($1::bool OR ($2::text IS NOT NULL AND c.kabupaten_kode = $2))
              GROUP BY s.komoditas_kode, ko.nama
              ORDER BY total_ton DESC",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("dash_stok_kom", e))?;

        let (mut total_ton, mut jumlah_lot, mut mendekati_ton, mut risiko_ton) =
            (0.0f64, 0i64, 0.0f64, 0.0f64);
        let mut komoditas = Vec::with_capacity(kom_rows.len());
        for r in kom_rows {
            let tt: f64 = r.get("total_ton");
            let jl: i64 = r.get("jumlah_lot");
            let mt: f64 = r.get("mendekati_kedaluwarsa_ton");
            let rt: f64 = r.get("risiko_tinggi_ton");
            total_ton += tt;
            jumlah_lot += jl;
            mendekati_ton += mt;
            risiko_ton += rt;
            komoditas.push(json!({
                "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                "komoditas_nama": r.get::<String, _>("komoditas_nama"),
                "total_ton": (tt * 10.0).round() / 10.0,
                "jumlah_lot": jl,
                "jumlah_fasilitas": r.get::<i64, _>("jumlah_fasilitas"),
                "mendekati_kedaluwarsa_ton": (mt * 10.0).round() / 10.0,
                "risiko_tinggi_ton": (rt * 10.0).round() / 10.0,
            }));
        }

        let (kedaluwarsa_lot, kedaluwarsa_ton): (i64, f64) = sqlx::query_as(
            "SELECT count(*)::bigint, COALESCE(sum(s.volume_ton), 0)::float8
               FROM stok_cold_storage s
               JOIN cold_storage c ON c.id = s.cold_storage_id
              WHERE s.status <> 'HABIS' AND s.kedaluwarsa_pada <= NOW()
                AND c.status::text = 'OPERASIONAL'
                AND ($1::bool OR ($2::text IS NOT NULL AND c.kabupaten_kode = $2))",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("dash_stok_exp", e))?;

        let (jumlah_fasilitas, di_luar_operasional_ton): (i64, f64) = sqlx::query_as(
            "SELECT count(DISTINCT CASE WHEN c.status::text = 'OPERASIONAL' AND s.kedaluwarsa_pada > NOW() THEN s.cold_storage_id END)::bigint,
                    COALESCE(sum(CASE WHEN c.status::text <> 'OPERASIONAL' THEN s.volume_ton ELSE 0 END), 0)::float8
               FROM stok_cold_storage s
               JOIN cold_storage c ON c.id = s.cold_storage_id
              WHERE s.status <> 'HABIS'
                AND ($1::bool OR ($2::text IS NOT NULL AND c.kabupaten_kode = $2))",
        )
        .bind(cakupan.semua)
        .bind(cakupan.kabupaten_kode.as_deref())
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("dash_stok_nonop", e))?;

        let _ = tx.commit().await;
        let utilisasi_pct = if kapasitas_ton > 0 {
            ((total_ton / kapasitas_ton as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        Ok(json!({
            "tanggal": today.format("%Y-%m-%d").to_string(),
            "ambang_kedaluwarsa_hari": 7,
            "ambang_risiko": 0.6,
            "ringkasan": {
                "total_ton": (total_ton * 10.0).round() / 10.0,
                "jumlah_lot": jumlah_lot,
                "jumlah_fasilitas": jumlah_fasilitas,
                "kapasitas_ton": kapasitas_ton,
                "fasilitas_operasional": fasilitas_operasional,
                "utilisasi_pct": utilisasi_pct,
                "mendekati_kedaluwarsa_ton": (mendekati_ton * 10.0).round() / 10.0,
                "risiko_tinggi_ton": (risiko_ton * 10.0).round() / 10.0,
                "kedaluwarsa_lot": kedaluwarsa_lot,
                "kedaluwarsa_ton": (kedaluwarsa_ton * 10.0).round() / 10.0,
                "di_luar_operasional_ton": (di_luar_operasional_ton * 10.0).round() / 10.0,
            },
            "komoditas": komoditas,
        }))
    }

    // ── 13: Cold Storage Patch, Bulk & Idempotency-Key Transactions ─────────

    #[allow(clippy::too_many_arguments)]
    pub async fn update_cold_storage_fasilitas_tx(
        &self,
        id: Uuid,
        nama: Option<&str>,
        kapasitas_ton: Option<i32>,
        suhu_target_c: Option<f64>,
        suhu_min_c: Option<f64>,
        suhu_maks_c: Option<f64>,
        status: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        if let Some(k) = kapasitas_ton
            && k <= 0
        {
            return Err(KernelError::Validation("kapasitas_ton harus lebih dari 0".into()));
        }
        if let (Some(mn), Some(mx)) = (suhu_min_c, suhu_maks_c)
            && mn >= mx
        {
            return Err(KernelError::Validation("suhu_min_c harus lebih kecil dari suhu_maks_c".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("upd_cs_begin", e))?;
        let done = sqlx::query(
            "UPDATE cold_storage
                SET nama = COALESCE($2, nama),
                    kapasitas_ton = COALESCE($3, kapasitas_ton),
                    suhu_target_c = COALESCE($4, suhu_target_c),
                    suhu_min_c = COALESCE($5, suhu_min_c),
                    suhu_maks_c = COALESCE($6, suhu_maks_c),
                    status = COALESCE($7::status_fasilitas, status)
              WHERE id = $1",
        )
        .bind(id)
        .bind(nama)
        .bind(kapasitas_ton)
        .bind(suhu_target_c)
        .bind(suhu_min_c)
        .bind(suhu_maks_c)
        .bind(status)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Validation(format!("gagal ubah fasilitas cold storage: {e}")))?;

        if done.rows_affected() > 0 {
            let event = AuditWriteEvent {
                aktor_id: None,
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "UBAH_COLD_STORAGE".into(),
                entitas: "cold_storage".into(),
                entitas_id: id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "nama": nama, "suhu_target_c": suhu_target_c, "status": status })),
                metadata: None,
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("upd_cs_commit", e))?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn bulk_cold_storage_tx(
        &self,
        ids: &[Uuid],
        status: &str,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let st = status.trim().to_ascii_uppercase();
        if !matches!(st.as_str(), "OPERASIONAL" | "PERAWATAN" | "RENCANA") {
            return Err(KernelError::Validation("status fasilitas harus OPERASIONAL, PERAWATAN, atau RENCANA".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_cs_begin", e))?;
        let done = sqlx::query(
            "UPDATE cold_storage SET status = $2::status_fasilitas WHERE id = ANY($1)",
        )
        .bind(ids)
        .bind(&st)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("bulk_cs_exec", e))?;

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_COLD_STORAGE".into(),
            entitas: "cold_storage".into(),
            entitas_id: format!("bulk:{}", done.rows_affected()),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "status": st, "affected": done.rows_affected() })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_cs_commit", e))?;
        Ok(done.rows_affected())
    }

    /// Atomic stock transaction with `SELECT ... FOR UPDATE` AND PG-backed `Idempotency-Key`
    /// stored in unique `transaksi_stok.kode` (`idemp:<sha256_prefix>`) — safe even when Redis is down.
    #[allow(clippy::too_many_arguments)]
    pub async fn transaksi_stok_idempotent_tx(
        &self,
        lot_id: i64,
        jenis: &str,
        volume_ton: f64,
        actor_id: Uuid,
        alasan: Option<&str>,
        idempotency_key: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<(f64, bool), KernelError> {
        if volume_ton <= 0.0 || !volume_ton.is_finite() {
            return Err(KernelError::Validation("volume_ton harus lebih dari 0".into()));
        }
        let kode_opt = idempotency_key
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|k| format!("idemp:{}", &security::sha256_hex(k.as_bytes())[..40]));

        let mut tx = self.pool.begin().await.map_err(|e| map_db("tx_stok_id_begin", e))?;

        // Check existing idempotency key first before mutating balance.
        if let Some(ref kode) = kode_opt {
            let exists: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM transaksi_stok WHERE kode = $1 LIMIT 1",
            )
            .bind(kode)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("tx_stok_id_chk", e))?;
            if exists.is_some() {
                let cur: f64 = sqlx::query_scalar("SELECT volume_ton FROM stok_cold_storage WHERE id = $1")
                    .bind(lot_id)
                    .fetch_optional(&mut *tx)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or(0.0);
                return Ok((cur, true));
            }
        }

        let row = sqlx::query("SELECT volume_ton, cold_storage_id FROM stok_cold_storage WHERE id = $1 FOR UPDATE")
            .bind(lot_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("tx_stok_id_lock", e))?;
        let Some(r) = row else {
            return Err(KernelError::NotFound("lot stok tidak ditemukan".into()));
        };
        let cur: f64 = r.get("volume_ton");
        let fas_id: Uuid = r.get("cold_storage_id");
        let jenis_u = jenis.to_ascii_uppercase();
        let is_out = matches!(jenis_u.as_str(), "KELUAR" | "RUSAK" | "PINDAH_STOK");
        let next = if is_out { cur - volume_ton } else { cur + volume_ton };
        if next < 0.0 {
            return Err(KernelError::Conflict(format!(
                "stok tidak mencukupi (tersedia {cur:.2} ton, diminta {volume_ton:.2} ton)"
            )));
        }

        sqlx::query("UPDATE stok_cold_storage SET volume_ton = $2 WHERE id = $1")
            .bind(lot_id)
            .bind(next)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("tx_stok_id_upd", e))?;

        let (asal, tujuan, db_jenis) = if is_out {
            (Some(fas_id), None, "KELUAR")
        } else {
            (None, Some(fas_id), "MASUK")
        };
        sqlx::query(
            "INSERT INTO transaksi_stok (kode, lot_id, jenis, volume_ton, fasilitas_asal_id, fasilitas_tujuan_id, oleh_id, alasan, sumber)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'APLIKASI')",
        )
        .bind(kode_opt.as_deref())
        .bind(lot_id)
        .bind(db_jenis)
        .bind(volume_ton)
        .bind(asal)
        .bind(tujuan)
        .bind(actor_id)
        .bind(alasan.unwrap_or(""))
        .execute(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                KernelError::Conflict("Idempotency-Key sedang diproses konkuren".into())
            }
            _ => map_db("tx_stok_id_ins", e),
        })?;

        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: format!("STOK_{jenis_u}"),
            entitas: "stok_cold_storage".into(),
            entitas_id: lot_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "volume_ton": cur })),
            sesudah: Some(json!({ "volume_ton": next })),
            metadata: kode_opt.as_ref().map(|k| json!({ "idempotency_kode": k })),
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("tx_stok_id_commit", e))?;
        Ok((next, false))
    }

    // ── 14: Intervensi Create (Anti-Duplicate EWS), Submit Approval & Bulk ──

    #[allow(clippy::too_many_arguments)]
    pub async fn create_intervensi_tx(
        &self,
        siklus: &str,
        tahap: &str,
        judul: &str,
        komoditas_kode: &str,
        kabupaten_kode: &str,
        prioritas: &str,
        ews_alert_id: Option<i64>,
        deskripsi: Option<&str>,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<Uuid, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("cr_int_begin", e))?;

        // Unique anti-duplicate guard when creating a card from an EWS alert (race-safe advisory lock).
        if let Some(alert_id) = ews_alert_id {
            sqlx::query("SELECT pg_advisory_xact_lock($1)")
                .bind(0x494E_5400_0000_0000_i64 ^ alert_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("cr_int_lock", e))?;
            let dup: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM intervensi WHERE ews_alert_id = $1 AND selesai_pada IS NULL LIMIT 1",
            )
            .bind(alert_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("cr_int_dup", e))?;
            if let Some(existing) = dup {
                return Err(KernelError::Conflict(format!(
                    "kartu intervensi aktif sudah ada untuk alert EWS #{alert_id} ({existing})"
                )));
            }
        }

        let id = Uuid::new_v4();
        let kode = format!("INT-{}", 1000 + (Utc::now().timestamp_micros().abs() % 900_000));
        let siklus_u = siklus.trim().to_ascii_uppercase();
        let prio_u = prioritas.trim().to_ascii_uppercase();
        let tenggat = Utc::now() + Duration::days(7);

        sqlx::query(
            "INSERT INTO intervensi
               (id, kode, siklus, tahap, judul, komoditas_kode, kabupaten_kode, prioritas, tenggat,
                ews_alert_id, deskripsi, dibuat_oleh_id, versi)
             VALUES ($1, $2, $3::siklus, $4, $5, $6, $7, $8::prioritas, $9, $10, $11, $12, 1)",
        )
        .bind(id)
        .bind(&kode)
        .bind(&siklus_u)
        .bind(tahap)
        .bind(judul.trim())
        .bind(komoditas_kode)
        .bind(kabupaten_kode)
        .bind(&prio_u)
        .bind(tenggat)
        .bind(ews_alert_id)
        .bind(deskripsi.unwrap_or(""))
        .bind(actor_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Validation(format!("gagal membuat kartu intervensi: {e}")))?;

        sqlx::query(
            "INSERT INTO intervensi_riwayat (intervensi_id, aksi, dari, ke, oleh, alasan)
             VALUES ($1, 'BUAT', NULL, $2, $3, 'Kartu dibuat')",
        )
        .bind(id)
        .bind(tahap)
        .bind(actor_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("gagal mencatat riwayat kartu intervensi: {e}")))?;

        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BUAT_INTERVENSI".into(),
            entitas: "intervensi".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "judul": judul, "tahap": tahap, "ews_alert_id": ews_alert_id })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("cr_int_commit", e))?;
        Ok(id)
    }

    pub async fn submit_intervensi_persetujuan_tx(
        &self,
        intervensi_id: Uuid,
        jenis: &str,
        tahap_tujuan: Option<&str>,
        catatan: Option<&str>,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<i64, KernelError> {
        let jenis_u = jenis.trim().to_ascii_uppercase();
        if !matches!(jenis_u.as_str(), "PINDAH_TAHAP" | "ESKALASI") {
            return Err(KernelError::Validation("jenis pengajuan harus PINDAH_TAHAP atau ESKALASI".into()));
        }
        if jenis_u == "PINDAH_TAHAP" && tahap_tujuan.is_none() {
            return Err(KernelError::Validation("tahap_tujuan wajib untuk PINDAH_TAHAP".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("sub_int_begin", e))?;
        let pid: i64 = sqlx::query_scalar(
            "INSERT INTO intervensi_persetujuan
               (intervensi_id, jenis, tahap_tujuan, status, langkah_kini, diajukan_oleh, catatan)
             VALUES ($1, $2, $3, 'MENUNGGU', 1, $4, $5)
             RETURNING id",
        )
        .bind(intervensi_id)
        .bind(&jenis_u)
        .bind(if jenis_u == "PINDAH_TAHAP" { tahap_tujuan } else { None })
        .bind(actor_id)
        .bind(catatan.unwrap_or(""))
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23505") => {
                KernelError::Conflict("masih ada pengajuan persetujuan MENUNGGU untuk kartu ini".into())
            }
            _ => map_db("sub_int_ins", e),
        })?;

        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "AJUKAN_PERSETUJUAN_INTERVENSI".into(),
            entitas: "intervensi".into(),
            entitas_id: intervensi_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "persetujuan_id": pid, "jenis": jenis_u })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("sub_int_commit", e))?;
        Ok(pid)
    }

    pub async fn bulk_intervensi_tx(
        &self,
        ids: &[Uuid],
        prioritas: Option<&str>,
        tahap: Option<&str>,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        if ids.is_empty() {
            return Err(KernelError::Validation("daftar ids tidak boleh kosong".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_int_begin", e))?;
        let done = sqlx::query(
            "UPDATE intervensi
                SET prioritas = COALESCE($2::prioritas, prioritas),
                    tahap = COALESCE($3, tahap),
                    versi = versi + 1
              WHERE id = ANY($1)",
        )
        .bind(ids)
        .bind(prioritas.map(|s| s.to_ascii_uppercase()))
        .bind(tahap)
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Validation(format!("bulk intervensi gagal: {e}")))?;

        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_INTERVENSI".into(),
            entitas: "intervensi".into(),
            entitas_id: format!("bulk:{}", done.rows_affected()),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "affected": done.rows_affected(), "prioritas": prioritas, "tahap": tahap })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_int_commit", e))?;
        Ok(done.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cakupan_peran_fails_closed_for_unknown_and_unassigned_coordinators() {
        let uid = Uuid::new_v4();
        let other = Uuid::new_v4();

        // Province-wide role sees everything.
        let admin = CakupanPeran::from_role("ADMIN_SISTEM", None, uid);
        assert!(admin.semua);
        assert!(admin.allows_entry(Some("1171"), Some(other)));
        assert!(admin.allows_two_endpoints("1101", "1171"));

        // Coordinator WITHOUT kabupaten_kode fails closed to own rows only!
        let koor_none = CakupanPeran::from_role("OPS_KOORDINATOR", None, uid);
        assert!(!koor_none.semua);
        assert!(!koor_none.allows_entry(Some("1171"), Some(other)));
        assert!(koor_none.allows_entry(Some("1171"), Some(uid)));
        assert!(!koor_none.allows_two_endpoints("1101", "1171"));

        // Coordinator WITH kabupaten_kode sees own kab + own rows, and 2-endpoint routes touching it.
        let koor = CakupanPeran::from_role("OPS_KOORDINATOR", Some("1171".into()), uid);
        assert!(koor.allows_entry(Some("1171"), Some(other)));
        assert!(!koor.allows_entry(Some("1101"), Some(other)));
        assert!(koor.allows_two_endpoints("1101", "1171"));
        assert!(!koor.allows_two_endpoints("1101", "1102"));

        // Student sees ONLY own rows.
        let mhs = CakupanPeran::from_role("OPS_MAHASISWA", Some("1171".into()), uid);
        assert!(!mhs.allows_entry(Some("1171"), Some(other)));
        assert!(mhs.allows_entry(Some("1171"), Some(uid)));

        // Unknown role fails closed to own rows ONLY.
        let unk = CakupanPeran::from_role("PERAN_ASING", None, uid);
        assert!(!unk.semua);
        assert!(!unk.allows_entry(Some("1171"), Some(other)));
        assert!(unk.allows_entry(Some("1171"), Some(uid)));
    }
}

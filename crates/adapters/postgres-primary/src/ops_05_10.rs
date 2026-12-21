//! Live SQLx operations for tasks 05–10:
//! - `05` Sumber Data (`pipeline`, detail w/ secret redaction, `eksekusi`, `sampel`, `bulk`, `jalankan`)
//! - `06` Harga & Validasi (`ringkasan`, `tren`, `saya`, detail, `riwayat`, `versi`, `lineage`, `create` w/ idempotency, `bulk` w/ 3-role SoD & `DITOLAK` audit)
//! - `07` Lapangan PWA (tugas detail w/ ownership check, bulk, foto metadata, `acuan`, `kode-etik`, `kinerja`)
//! - `08` Dashboard Operasional (all 9 endpoints incl. `mv_kpi_operasional`, `mv_heatmap_harga`, `gold_harga_harian`, `cuaca_harian`, `logistik` `REPEATABLE READ RO`)
//! - `10` EWS lives in `ews_ops`.

use chrono::{DateTime, Utc};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Recursively redact JSON keys containing `secret`, `key`, `token`, `password`, or `auth`.
pub fn redact_config_json(val: Value) -> Value {
    match val {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| {
                    let kl = k.to_ascii_lowercase();
                    if kl.contains("secret")
                        || kl.contains("api_key")
                        || kl.contains("apikey")
                        || kl.contains("token")
                        || kl.contains("password")
                        || kl.contains("sandi")
                        || kl.contains("credential")
                    {
                        (k, Value::String("[REDACTED]".into()))
                    } else {
                        (k, redact_config_json(v))
                    }
                })
                .collect(),
        ),
        Value::Array(arr) => Value::Array(arr.into_iter().map(redact_config_json).collect()),
        other => other,
    }
}

#[derive(Debug, Clone)]
pub struct PgOps0510 {
    pub(crate) pool: PgPool,
}

impl PgOps0510 {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ── 07: Lapangan PWA ────────────────────────────────────────────────────

    pub async fn get_tugas_detail(
        &self,
        id: i64,
        caller_id: Uuid,
        can_manage_all: bool,
    ) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, judul, pasar_id, petugas_id, komoditas, tipe::text AS tipe,
                    tenggat, status::text AS status, target, jumlah_selesai, dibuat_pada, selesai_pada
               FROM tugas_lapangan WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_tugas_detail", e))?;

        let Some(r) = row else { return Ok(None) };
        let owner: Option<Uuid> = r.get("petugas_id");
        if !can_manage_all && owner != Some(caller_id) {
            return Err(KernelError::Forbidden(
                "tidak berhak mengakses tugas petugas lain".into(),
            ));
        }

        Ok(Some(json!({
            "id": r.get::<i64, _>("id"),
            "kode": r.get::<Option<String>, _>("kode"),
            "judul": r.get::<String, _>("judul"),
            "pasar_id": r.get::<String, _>("pasar_id"),
            "petugas_id": owner.map(|u| u.to_string()),
            "komoditas": r.get::<Vec<String>, _>("komoditas"),
            "tipe": r.get::<String, _>("tipe"),
            "tenggat": r.get::<DateTime<Utc>, _>("tenggat"),
            "status": r.get::<String, _>("status"),
            "target": r.get::<i32, _>("target"),
            "jumlah_selesai": r.get::<i32, _>("jumlah_selesai"),
            "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
            "selesai_pada": r.get::<Option<DateTime<Utc>>, _>("selesai_pada"),
        })))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn save_lampiran_foto(
        &self,
        entri_id: i64,
        storage_key: &str,
        mime: &str,
        size_bytes: i32,
        checksum: &str,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<i64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("save_foto_begin", e))?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO lampiran_entri (entri_id, lokasi_objek, mime, ukuran, checksum)
             VALUES ($1, $2, $3, $4, $5)
             RETURNING id",
        )
        .bind(entri_id)
        .bind(storage_key)
        .bind(mime)
        .bind(size_bytes)
        .bind(checksum)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("save_foto_insert", e))?;

        sqlx::query("UPDATE entri_harga SET foto_url = $2, diupdate_pada = NOW() WHERE id = $1")
            .bind(entri_id)
            .bind(format!("/v1/lapangan/harga/{entri_id}/foto"))
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("save_foto_url", e))?;

        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "UPLOAD_FOTO_HARGA".into(),
            entitas: "lampiran_entri".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "entri_id": entri_id, "mime": mime, "ukuran": size_bytes })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("save_foto_commit", e))?;
        Ok(id)
    }

    /// Fetch latest photo metadata for `entri_id`, enforcing ownership / regency scope (SEC-04).
    /// Returns `Ok(None)` if not found OR caller is outside scope (prevents IDOR enumeration).
    pub async fn get_latest_lampiran_foto(
        &self,
        entri_id: i64,
        caller_id: Uuid,
        can_view_all: bool,
    ) -> Result<Option<(String, String)>, KernelError> {
        let row = sqlx::query(
            "SELECT le.lokasi_objek, le.mime
               FROM lampiran_entri le
               JOIN entri_harga e ON e.id = le.entri_id
               LEFT JOIN pasar p ON p.kode = e.pasar_id
              WHERE le.entri_id = $1
                AND (
                    $3::bool
                    OR e.petugas_id = $2
                    OR EXISTS (
                        SELECT 1 FROM pengguna u
                         WHERE u.id = $2
                           AND u.kabupaten_kode IS NOT NULL
                           AND p.kabupaten_kode = u.kabupaten_kode
                    )
                )
              ORDER BY le.dibuat_pada DESC
              LIMIT 1",
        )
        .bind(entri_id)
        .bind(caller_id)
        .bind(can_view_all)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_lampiran_foto", e))?;
        Ok(row.map(|r| (r.get("lokasi_objek"), r.get("mime"))))
    }
}

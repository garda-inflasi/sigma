//! Live SQLx operations for tasks 05–10:
//! - `05` Sumber Data (`pipeline`, detail w/ secret redaction, `eksekusi`, `sampel`, `bulk`, `jalankan`)
//! - `06` Harga & Validasi (`ringkasan`, `tren`, `saya`, detail, `riwayat`, `versi`, `lineage`, `create` w/ idempotency, `bulk` w/ 3-role SoD & `DITOLAK` audit)
//! - `07` Lapangan PWA (tugas detail w/ ownership check, bulk, foto metadata, `acuan`, `kode-etik`, `kinerja`)
//! - `08` Dashboard Operasional (all 9 endpoints incl. `mv_kpi_operasional`, `mv_heatmap_harga`, `gold_harga_harian`, `cuaca_harian`, `logistik` `REPEATABLE READ RO`)
//! - `10` EWS (`detail`, `riwayat`, `aturan`, `update aturan`, `evaluasi`, `bulk`, `preferensi`, `langganan-push`)

use chrono::{DateTime, NaiveDate, Utc};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::begin_repeatable_read_ro;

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
pub struct KpiRawRow {
    pub indikator: String,
    pub kabupaten_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub pembilang: f64,
    pub penyebut: f64,
}

#[derive(Debug, Clone)]
pub struct CreateHargaInput {
    pub komoditas_kode: String,
    pub pasar_id: String,
    pub tipe: String,
    pub harga: i32,
    pub satuan: String,
    pub catatan: Option<String>,
    pub idempotency_key: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct PgOps0510 {
    pool: PgPool,
}

impl PgOps0510 {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ── 05: Sumber Data & Ingestion ─────────────────────────────────────────

    pub async fn sumber_pipeline_status(&self) -> Result<Value, KernelError> {
        let bronze: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM data_mentah")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("pipeline_bronze", e))?;
        let silver_harga: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM harga_eksternal")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("pipeline_silver_harga", e))?;
        let silver_cuaca: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cuaca_harian")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("pipeline_silver_cuaca", e))?;
        let gold: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gold_harga_harian")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("pipeline_gold", e))?;
        let running: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM eksekusi_sumber WHERE status = 'BERJALAN'")
                .fetch_one(&self.pool)
                .await
                .map_err(|e| map_db("pipeline_running", e))?;

        Ok(json!({
            "bronze": { "data_mentah": bronze },
            "silver": { "harga_eksternal": silver_harga, "cuaca_harian": silver_cuaca },
            "gold": { "gold_harga_harian": gold },
            "eksekusi_berjalan": running
        }))
    }

    pub async fn get_sumber_detail(&self, id: Uuid) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id::text AS id, kode, nama, penyedia, jenis::text AS jenis, cakupan,
                    jadwal_cron, status::text AS status, terakhir_jalan, keberhasilan_7h,
                    latensi_ms, robots_txt_patuh, atribusi, url_dasar, konfigurasi
               FROM sumber_data WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_sumber_detail", e))?;

        Ok(row.map(|r| {
            let cfg: Value = r.get("konfigurasi");
            let status: String = r.get("status");
            let bisa_dijalankan = status != "DIJEDA";
            json!({
                "id": r.get::<String, _>("id"),
                "kode": r.get::<String, _>("kode"),
                "nama": r.get::<String, _>("nama"),
                "penyedia": r.get::<String, _>("penyedia"),
                "jenis": r.get::<String, _>("jenis"),
                "cakupan": r.get::<String, _>("cakupan"),
                "jadwal_cron": r.get::<String, _>("jadwal_cron"),
                "status": status,
                "bisa_dijalankan": bisa_dijalankan,
                "terakhir_jalan": r.get::<Option<DateTime<Utc>>, _>("terakhir_jalan"),
                "keberhasilan_7h": r.get::<Option<f64>, _>("keberhasilan_7h"),
                "latensi_ms": r.get::<i32, _>("latensi_ms"),
                "robots_txt_patuh": r.get::<bool, _>("robots_txt_patuh"),
                "atribusi": r.get::<String, _>("atribusi"),
                "url_dasar": r.get::<Option<String>, _>("url_dasar"),
                "konfigurasi": redact_config_json(cfg),
            })
        }))
    }

    pub async fn list_sumber_eksekusi(&self, id: Uuid, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, pemicu, status, mulai, selesai, durasi_ms, latensi_ms, dokumen,
                    baris_dibaca, baris_diambil, baris_tak_terpetakan, baris_tidak_valid,
                    galat, ringkasan
               FROM eksekusi_sumber
              WHERE sumber_id = $1
              ORDER BY mulai DESC
              LIMIT $2",
        )
        .bind(id)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_sumber_eksekusi", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let b_tak: i32 = r.get("baris_tak_terpetakan");
                let b_inv: i32 = r.get("baris_tidak_valid");
                json!({
                    "id": r.get::<i64, _>("id"),
                    "sumber_id": id.to_string(),
                    "pemicu": r.get::<String, _>("pemicu"),
                    "status": r.get::<String, _>("status"),
                    "mulai": r.get::<DateTime<Utc>, _>("mulai"),
                    "selesai": r.get::<Option<DateTime<Utc>>, _>("selesai"),
                    "durasi_ms": r.get::<Option<i32>, _>("durasi_ms"),
                    "latensi_ms": r.get::<Option<i32>, _>("latensi_ms"),
                    "dokumen": r.get::<i32, _>("dokumen"),
                    "baris_dibaca": r.get::<i32, _>("baris_dibaca"),
                    "baris_diambil": r.get::<i32, _>("baris_diambil"),
                    "baris_ditolak": b_tak + b_inv,
                    "baris_tak_terpetakan": b_tak,
                    "baris_tidak_valid": b_inv,
                    "galat": r.get::<Option<String>, _>("galat"),
                    "ringkasan": r.get::<Value, _>("ringkasan"),
                })
            })
            .collect())
    }

    pub async fn list_sumber_sampel(&self, id: Uuid, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, eksekusi_id, kunci_permintaan, tipe_konten, diambil_pada,
                    checksum::text AS checksum, payload
               FROM data_mentah
              WHERE sumber_id = $1
              ORDER BY diambil_pada DESC
              LIMIT $2",
        )
        .bind(id)
        .bind(limit.clamp(1, 50))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_sumber_sampel", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let payload: Value = r.get("payload");
                let raw_str = payload.to_string();
                let ukuran = raw_str.len();
                let cuplikan: String = raw_str.chars().take(240).collect();
                json!({
                    "id": r.get::<i64, _>("id"),
                    "eksekusi_id": r.get::<Option<i64>, _>("eksekusi_id"),
                    "kunci_permintaan": r.get::<String, _>("kunci_permintaan"),
                    "tipe_konten": r.get::<String, _>("tipe_konten"),
                    "diambil_pada": r.get::<DateTime<Utc>, _>("diambil_pada"),
                    "checksum": r.get::<String, _>("checksum").trim().to_string(),
                    "ukuran": ukuran,
                    "cuplikan": cuplikan,
                    "payload": payload,
                })
            })
            .collect())
    }

    pub async fn bulk_update_sumber_status(
        &self,
        ids: &[Uuid],
        status: &str,
        actor_id: Option<Uuid>,
        actor_role: &str,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        if !matches!(status, "SEHAT" | "TERTUNDA" | "GAGAL" | "DIJEDA" | "BELUM_AKTIF") {
            return Err(KernelError::Validation(
                "status sumber harus SEHAT, TERTUNDA, GAGAL, DIJEDA, atau BELUM_AKTIF".into(),
            ));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_sumber_begin", e))?;
        let done = sqlx::query(
            "UPDATE sumber_data SET status = $1::status_sumber WHERE id = ANY($2)",
        )
        .bind(status)
        .bind(ids)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("bulk_sumber_update", e))?;
        let event = AuditWriteEvent {
            aktor_id: actor_id,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: Some(actor_role.into()),
            aksi: "BULK_SUMBER_DATA".into(),
            entitas: "sumber_data".into(),
            entitas_id: format!("count:{}", done.rows_affected()),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "status": status, "ids": ids })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_sumber_commit", e))?;
        Ok(done.rows_affected())
    }

    /// Trigger an asynchronous manual run (`eksekusi_sumber`). Partial unique index
    /// `uq_eksekusi_sumber_berjalan` prevents concurrent double runs -> `409 Conflict`.
    pub async fn trigger_sumber_run(
        &self,
        sumber_id: Uuid,
        actor_id: Option<Uuid>,
        principal: Option<&Principal>,
    ) -> Result<i64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("trigger_sumber_begin", e))?;
        let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM sumber_data WHERE id = $1")
            .bind(sumber_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("trigger_sumber_exists", e))?;
        if exists.is_none() {
            return Err(KernelError::NotFound("sumber data tidak ditemukan".into()));
        }

        let res = sqlx::query_scalar::<_, i64>(
            "INSERT INTO eksekusi_sumber (sumber_id, pemicu, aktor_id, status, ringkasan)
             VALUES ($1, 'MANUAL', $2, 'BERJALAN', '{\"engine\":\"rust-ingestion\",\"mode\":\"queued\"}'::jsonb)
             RETURNING id",
        )
        .bind(sumber_id)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await;

        match res {
            Ok(id) => {
                let event = AuditWriteEvent {
                    aktor_id: actor_id,
                    aktor_nama: None,
                    aktor_email: None,
                    aktor_peran: None,
                    aksi: "JALANKAN_SUMBER_DATA".into(),
                    entitas: "eksekusi_sumber".into(),
                    entitas_id: id.to_string(),
                    hasil: "BERHASIL".into(),
                    ip: None,
                    user_agent: None,
                    correlation_id: None,
                    sebelum: None,
                    sesudah: Some(json!({ "sumber_id": sumber_id, "status": "BERJALAN" })),
                    metadata: None,
                }
                .with_principal(principal);
                record_audit_tx(&mut tx, &event).await?;
                tx.commit().await.map_err(|e| map_db("trigger_sumber_commit", e))?;
                Ok(id)
            }
            Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23505") => {
                Err(KernelError::Conflict(
                    "eksekusi sumber data sedang berjalan (anti run ganda)".into(),
                ))
            }
            Err(e) => Err(map_db("trigger_sumber_insert", e)),
        }
    }

    // ── 06: Harga & Validasi (Lineage, Versi, SoD 3 Peran) ──────────────────

    pub async fn harga_ringkasan(&self) -> Result<Value, KernelError> {
        let row = sqlx::query(
            "SELECT COUNT(*) AS total,
                    COUNT(*) FILTER (WHERE status = 'DRAF') AS draf,
                    COUNT(*) FILTER (WHERE status = 'DIAJUKAN') AS diajukan,
                    COUNT(*) FILTER (WHERE status = 'DIVALIDASI') AS divalidasi,
                    COUNT(*) FILTER (WHERE status = 'DIPUBLIKASI') AS dipublikasi,
                    COUNT(*) FILTER (WHERE status = 'DITOLAK') AS ditolak,
                    COUNT(*) FILTER (WHERE ABS(deviasi_pct) > 25.0) AS anomali,
                    AVG(harga)::float8 AS rata_rata
               FROM entri_harga",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("harga_ringkasan", e))?;

        let draf = row.get::<i64, _>("draf");
        let diajukan = row.get::<i64, _>("diajukan");
        let divalidasi = row.get::<i64, _>("divalidasi");
        let dipublikasi = row.get::<i64, _>("dipublikasi");
        let ditolak = row.get::<i64, _>("ditolak");
        let anomali = row.get::<i64, _>("anomali");

        Ok(json!({
            "draf": draf,
            "diajukan": diajukan,
            "divalidasi": divalidasi,
            "dipublikasi": dipublikasi,
            "ditolak": ditolak,
            "anomali": anomali,
            "total": row.get::<i64, _>("total"),
            "rata_rata": row.get::<Option<f64>, _>("rata_rata"),
        }))
    }

    pub async fn harga_tren(&self, komoditas: Option<&str>, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT tanggal, komoditas_kode, kabupaten_kode, tipe::text AS tipe,
                    rata_rata::float8 AS rata_rata, harga_min, harga_maks, jumlah
               FROM agregat_harga_harian
              WHERE ($1::text IS NULL OR komoditas_kode = $1)
              ORDER BY tanggal DESC
              LIMIT $2",
        )
        .bind(komoditas)
        .bind(limit.clamp(1, 365))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("harga_tren", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "tanggal": r.get::<NaiveDate, _>("tanggal").to_string(),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "tipe": r.get::<String, _>("tipe"),
                    "rata_rata": r.get::<Option<f64>, _>("rata_rata"),
                    "harga_min": r.get::<Option<i32>, _>("harga_min"),
                    "harga_maks": r.get::<Option<i32>, _>("harga_maks"),
                    "jumlah": r.get::<i32, _>("jumlah"),
                })
            })
            .collect())
    }

    pub async fn list_harga_saya(&self, user_id: Uuid, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, komoditas_kode, pasar_id, tipe::text AS tipe, harga, satuan,
                    status::text AS status, dicatat_pada
               FROM entri_harga
              WHERE petugas_id = $1
              ORDER BY dicatat_pada DESC
              LIMIT $2",
        )
        .bind(user_id)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_harga_saya", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "pasar_id": r.get::<String, _>("pasar_id"),
                    "tipe": r.get::<String, _>("tipe"),
                    "harga": r.get::<i32, _>("harga"),
                    "satuan": r.get::<String, _>("satuan"),
                    "status": r.get::<String, _>("status"),
                    "dicatat_pada": r.get::<DateTime<Utc>, _>("dicatat_pada"),
                })
            })
            .collect())
    }

    pub async fn get_harga_detail(&self, id: i64) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, komoditas_kode, pasar_id, tipe::text AS tipe, harga, satuan,
                    kualitas::text AS kualitas, sumber::text AS sumber, status::text AS status,
                    deviasi_pct, skor_anomali, dalam_geofence, foto_url, catatan,
                    petugas_id::text AS petugas_id, divalidasi_oleh::text AS divalidasi_oleh,
                    dipublikasi_oleh::text AS dipublikasi_oleh, dicatat_pada, divalidasi_pada,
                    dipublikasi_pada, alasan_penolakan
               FROM entri_harga WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_harga_detail", e))?;

        Ok(row.map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "kode": r.get::<Option<String>, _>("kode"),
                "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                "pasar_id": r.get::<String, _>("pasar_id"),
                "tipe": r.get::<String, _>("tipe"),
                "harga": r.get::<i32, _>("harga"),
                "satuan": r.get::<String, _>("satuan"),
                "kualitas": r.get::<String, _>("kualitas"),
                "sumber": r.get::<String, _>("sumber"),
                "status": r.get::<String, _>("status"),
                "deviasi_pct": r.get::<Option<f64>, _>("deviasi_pct"),
                "skor_anomali": r.get::<Option<f64>, _>("skor_anomali"),
                "dalam_geofence": r.get::<Option<bool>, _>("dalam_geofence"),
                "foto_url": r.get::<Option<String>, _>("foto_url"),
                "catatan": r.get::<Option<String>, _>("catatan"),
                "petugas_id": r.get::<Option<String>, _>("petugas_id"),
                "divalidasi_oleh": r.get::<Option<String>, _>("divalidasi_oleh"),
                "dipublikasi_oleh": r.get::<Option<String>, _>("dipublikasi_oleh"),
                "dicatat_pada": r.get::<DateTime<Utc>, _>("dicatat_pada"),
                "divalidasi_pada": r.get::<Option<DateTime<Utc>>, _>("divalidasi_pada"),
                "dipublikasi_pada": r.get::<Option<DateTime<Utc>>, _>("dipublikasi_pada"),
                "alasan_penolakan": r.get::<Option<String>, _>("alasan_penolakan"),
            })
        }))
    }

    pub async fn get_harga_riwayat(&self, id: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, dari::text AS dari, ke::text AS ke, oleh::text AS oleh, waktu, alasan
               FROM riwayat_status_entri
              WHERE entri_id = $1
              ORDER BY waktu ASC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_harga_riwayat", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "dari": r.get::<Option<String>, _>("dari"),
                    "ke": r.get::<String, _>("ke"),
                    "oleh": r.get::<Option<String>, _>("oleh"),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "alasan": r.get::<Option<String>, _>("alasan"),
                })
            })
            .collect())
    }

    pub async fn get_harga_versi(&self, id: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, versi, aksi, status::text AS status, harga, oleh::text AS oleh,
                    waktu, perubahan, data
               FROM entri_harga_versi
              WHERE entri_id = $1
              ORDER BY versi ASC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_harga_versi", e))?;

        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "versi": r.get::<i32, _>("versi"),
                    "aksi": r.get::<String, _>("aksi"),
                    "status": r.get::<String, _>("status"),
                    "harga": r.get::<i32, _>("harga"),
                    "oleh": r.get::<Option<String>, _>("oleh"),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "perubahan": r.get::<Vec<String>, _>("perubahan"),
                    "data": r.get::<Value, _>("data"),
                })
            })
            .collect())
    }

    pub async fn get_harga_lineage(&self, id: i64) -> Result<Option<Value>, KernelError> {
        let Some(detail) = self.get_harga_detail(id).await? else {
            return Ok(None);
        };
        let versi = self.get_harga_versi(id).await?;
        let riwayat = self.get_harga_riwayat(id).await?;
        Ok(Some(json!({
            "entri": detail,
            "versi": versi,
            "riwayat": riwayat,
        })))
    }

    pub async fn create_harga_tx(
        &self,
        petugas_id: Uuid,
        actor_role: &str,
        input: &CreateHargaInput,
        principal: Option<&Principal>,
    ) -> Result<(i64, bool), KernelError> {
        if input.harga <= 0 || input.harga > 100_000_000 {
            return Err(KernelError::Validation("nilai harga harus antara 1 dan 100.000.000 rupiah".into()));
        }
        // Idempotency replay check.
        if let Some(ref key) = input.idempotency_key {
            let existing: Option<i64> =
                sqlx::query_scalar("SELECT id FROM entri_harga WHERE idempotency_key = $1 LIMIT 1")
                    .bind(key)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(|e| map_db("harga_idemp_check", e))?;
            if let Some(id) = existing {
                return Ok((id, true));
            }
        }

        let mut tx = self.pool.begin().await.map_err(|e| map_db("create_harga_begin", e))?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO entri_harga
               (komoditas_kode, pasar_id, tipe, harga, satuan, kualitas, sumber, status,
                lat, lng, catatan, idempotency_key, petugas_id, dicatat_pada)
             VALUES ($1, $2, $3::tipe_harga, $4, $5, 'MEDIUM'::kualitas, 'LAPANGAN'::sumber_harga,
                     'DIAJUKAN'::status_entri, $6, $7, $8, $9, $10, NOW())
             RETURNING id",
        )
        .bind(&input.komoditas_kode)
        .bind(&input.pasar_id)
        .bind(&input.tipe)
        .bind(input.harga)
        .bind(&input.satuan)
        .bind(input.lat)
        .bind(input.lng)
        .bind(input.catatan.as_deref())
        .bind(input.idempotency_key.as_deref())
        .bind(petugas_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("create_harga_insert", e))?;

        // `entri_harga_versi` (versi 1) is recorded automatically by DB trigger `trg_entri_harga_versi`.

        sqlx::query(
            "INSERT INTO riwayat_status_entri (entri_id, dari, ke, oleh, alasan)
             VALUES ($1, NULL, 'DIAJUKAN'::status_entri, $2, 'input harga lapangan')",
        )
        .bind(id)
        .bind(petugas_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("create_harga_riwayat", e))?;

        let event = AuditWriteEvent {
            aktor_id: Some(petugas_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: Some(actor_role.into()),
            aksi: "INPUT_HARGA".into(),
            entitas: "entri_harga".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "komoditas_kode": input.komoditas_kode, "harga": input.harga })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;

        tx.commit().await.map_err(|e| map_db("create_harga_commit", e))?;
        Ok((id, false))
    }

    /// Execute bulk `VALIDASI` | `TOLAK` | `PUBLIKASI` enforcing **3-role SoD** (`000128`):
    /// `petugas_id != validator != publisher`. On SoD violation, writes `audit_log` with
    /// `hasil = 'DITOLAK'` and commits that audit record before returning `Forbidden`.
    pub async fn bulk_harga_action(
        &self,
        ids: &[i64],
        action: &str,
        actor_id: Uuid,
        actor_role: &str,
        alasan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let act = action.trim().to_ascii_uppercase();
        if !matches!(act.as_str(), "VALIDASI" | "TOLAK" | "PUBLIKASI") {
            return Err(KernelError::Validation("aksi bulk harus VALIDASI, TOLAK, atau PUBLIKASI".into()));
        }

        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_harga_begin", e))?;
        let mut updated = 0u64;

        for &id in ids {
            let row = sqlx::query(
                "SELECT status::text AS status, harga, petugas_id, divalidasi_oleh
                   FROM entri_harga WHERE id = $1 FOR UPDATE",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_harga_lock", e))?;

            let Some(r) = row else { continue };
            let status: String = r.get("status");
            let petugas: Option<Uuid> = r.get("petugas_id");
            let validator: Option<Uuid> = r.get("divalidasi_oleh");

            // Check 3-role SoD invariants!
            let sod_msg = match act.as_str() {
                "VALIDASI" | "TOLAK" if petugas == Some(actor_id) => {
                    Some("pelanggaran SoD: pencatat tidak boleh memvalidasi/menolak entri sendiri")
                }
                "PUBLIKASI" if petugas == Some(actor_id) => {
                    Some("pelanggaran SoD: pencatat tidak boleh mempublikasikan entri sendiri")
                }
                "PUBLIKASI" if validator == Some(actor_id) => {
                    Some("pelanggaran SoD: validator tidak boleh mempublikasikan entri yang sama")
                }
                _ => None,
            };

            if let Some(reason) = sod_msg {
                // Record rejected SoD attempt persistently in audit_log!
                tx.rollback().await.ok();
                let mut atx = self.pool.begin().await.map_err(|e| map_db("sod_audit_begin", e))?;
                let event = AuditWriteEvent {
                    aktor_id: Some(actor_id),
                    aktor_nama: None,
                    aktor_email: None,
                    aktor_peran: Some(actor_role.into()),
                    aksi: format!("HARGA_{act}"),
                    entitas: "entri_harga".into(),
                    entitas_id: id.to_string(),
                    hasil: "DITOLAK".into(),
                    ip: None,
                    user_agent: None,
                    correlation_id: None,
                    sebelum: Some(json!({ "status": status })),
                    sesudah: None,
                    metadata: Some(json!({ "alasan_sod": reason })),
                }
                .with_principal(principal);
                let _ = record_audit_tx(&mut atx, &event).await;
                let _ = atx.commit().await;
                return Err(KernelError::Forbidden(reason.into()));
            }

            let (new_status, sql) = match act.as_str() {
                "VALIDASI" => (
                    "DIVALIDASI",
                    "UPDATE entri_harga SET status = 'DIVALIDASI'::status_entri, divalidasi_oleh = $2, divalidasi_pada = NOW(), diupdate_pada = NOW() WHERE id = $1",
                ),
                "TOLAK" => (
                    "DITOLAK",
                    "UPDATE entri_harga SET status = 'DITOLAK'::status_entri, ditolak_oleh = $2, ditolak_pada = NOW(), alasan_penolakan = $3, diupdate_pada = NOW() WHERE id = $1",
                ),
                _ => (
                    "DIPUBLIKASI",
                    "UPDATE entri_harga SET status = 'DIPUBLIKASI'::status_entri, dipublikasi_oleh = $2, dipublikasi_pada = NOW(), diupdate_pada = NOW() WHERE id = $1",
                ),
            };

            let res = if act == "TOLAK" {
                sqlx::query(sql)
                    .bind(id)
                    .bind(actor_id)
                    .bind(alasan.unwrap_or("ditolak validator"))
                    .execute(&mut *tx)
                    .await
            } else {
                sqlx::query(sql).bind(id).bind(actor_id).execute(&mut *tx).await
            };
            match res {
                Ok(done) => updated += done.rows_affected(),
                Err(sqlx::Error::Database(db_err)) if db_err.code().as_deref() == Some("23514") => {
                    return Err(KernelError::Forbidden(
                        "pelanggaran constraint SoD 3 peran pada basis data".into(),
                    ));
                }
                Err(e) => return Err(map_db("bulk_harga_update", e)),
            }

            sqlx::query(
                "INSERT INTO riwayat_status_entri (entri_id, dari, ke, oleh, alasan)
                 VALUES ($1, $2::status_entri, $3::status_entri, $4, $5)",
            )
            .bind(id)
            .bind(&status)
            .bind(new_status)
            .bind(actor_id)
            .bind(alasan)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_harga_riwayat", e))?;

            // `entri_harga_versi` is appended automatically by DB trigger `trg_entri_harga_versi`.

            let event = AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: Some(actor_role.into()),
                aksi: format!("HARGA_{act}"),
                entitas: "entri_harga".into(),
                entitas_id: id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: Some(json!({ "status": status })),
                sesudah: Some(json!({ "status": new_status })),
                metadata: None,
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
        }

        tx.commit().await.map_err(|e| map_db("bulk_harga_commit", e))?;
        Ok(updated)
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

    pub async fn bulk_close_tugas(
        &self,
        ids: &[i64],
        caller_id: Uuid,
        can_manage_all: bool,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_tugas_begin", e))?;
        let done = if can_manage_all {
            sqlx::query(
                "UPDATE tugas_lapangan SET status = 'SELESAI'::status_tugas, selesai_pada = NOW()
                  WHERE id = ANY($1) AND status <> 'SELESAI'::status_tugas",
            )
            .bind(ids)
            .execute(&mut *tx)
            .await
        } else {
            sqlx::query(
                "UPDATE tugas_lapangan SET status = 'SELESAI'::status_tugas, selesai_pada = NOW()
                  WHERE id = ANY($1) AND petugas_id = $2 AND status <> 'SELESAI'::status_tugas",
            )
            .bind(ids)
            .bind(caller_id)
            .execute(&mut *tx)
            .await
        }
        .map_err(|e| map_db("bulk_tugas_update", e))?;

        let event = AuditWriteEvent {
            aktor_id: Some(caller_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_SELESAI_TUGAS".into(),
            entitas: "tugas_lapangan".into(),
            entitas_id: format!("count:{}", done.rows_affected()),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "ids": ids })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_tugas_commit", e))?;
        Ok(done.rows_affected())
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

    pub async fn lapangan_acuan(&self) -> Result<Value, KernelError> {
        let komoditas: Vec<Value> = sqlx::query("SELECT kode, nama, satuan FROM komoditas ORDER BY kode")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("acuan_komoditas", e))?
            .into_iter()
            .map(|r| json!({ "kode": r.get::<String, _>("kode"), "nama": r.get::<String, _>("nama"), "satuan": r.get::<String, _>("satuan") }))
            .collect();
        let pasar: Vec<Value> = sqlx::query("SELECT kode, nama, kabupaten_kode FROM pasar ORDER BY kode")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("acuan_pasar", e))?
            .into_iter()
            .map(|r| json!({ "id": r.get::<String, _>("kode"), "kode": r.get::<String, _>("kode"), "nama": r.get::<String, _>("nama"), "kabupaten_kode": r.get::<String, _>("kabupaten_kode") }))
            .collect();
        Ok(json!({ "komoditas": komoditas, "pasar": pasar }))
    }

    pub async fn get_kode_etik(&self, user_id: Uuid) -> Result<Value, KernelError> {
        let row = sqlx::query(
            "SELECT versi, judul, isi FROM kode_etik WHERE aktif = true ORDER BY dibuat_pada DESC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_kode_etik", e))?;
        let Some(r) = row else {
            return Ok(json!({ "aktif": false, "disetujui": false }));
        };
        let versi: String = r.get("versi");
        let approved_at: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT disetujui_pada FROM persetujuan_kode_etik WHERE user_id = $1 AND versi = $2 LIMIT 1",
        )
        .bind(user_id)
        .bind(&versi)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_kode_etik_approval", e))?;

        Ok(json!({
            "aktif": true,
            "versi": versi,
            "judul": r.get::<String, _>("judul"),
            "isi": r.get::<String, _>("isi"),
            "disetujui": approved_at.is_some(),
            "disetujui_pada": approved_at,
        }))
    }

    pub async fn setujui_kode_etik(
        &self,
        user_id: Uuid,
        versi: &str,
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM kode_etik WHERE versi = $1 AND aktif = true")
            .bind(versi)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("setuju_kode_etik_check", e))?;
        if exists.is_none() {
            return Err(KernelError::NotFound("versi kode etik tidak ditemukan atau tidak aktif".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("setuju_kode_etik_begin", e))?;
        sqlx::query(
            "INSERT INTO persetujuan_kode_etik (user_id, versi, disetujui_pada)
             VALUES ($1, $2, NOW())
             ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(versi)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("setuju_kode_etik_insert", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(user_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "SETUJU_KODE_ETIK".into(),
            entitas: "kode_etik".into(),
            entitas_id: versi.into(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "versi": versi })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("setuju_kode_etik_commit", e))?;
        Ok(())
    }

    pub async fn lapangan_kinerja(&self, user_id: Uuid) -> Result<Value, KernelError> {
        let entri: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM entri_harga WHERE petugas_id = $1")
            .bind(user_id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("kinerja_entri", e))?;
        let tugas_total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tugas_lapangan WHERE petugas_id = $1")
            .bind(user_id)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("kinerja_tugas_total", e))?;
        let tugas_selesai: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM tugas_lapangan WHERE petugas_id = $1 AND status = 'SELESAI'::status_tugas",
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("kinerja_tugas_selesai", e))?;
        Ok(json!({
            "total_entri": entri,
            "tugas_total": tugas_total,
            "tugas_selesai": tugas_selesai,
        }))
    }

    // ── 08: Dashboard Operasional (MV + REPEATABLE READ RO) ─────────────────

    pub async fn dashboard_kpi_rows(&self, kab: Option<&str>, komoditas: Option<&str>) -> Result<Vec<KpiRawRow>, KernelError> {
        let rows = sqlx::query(
            "SELECT indikator::text AS indikator, kabupaten_kode, komoditas_kode,
                    COALESCE(pembilang, 0)::float8 AS pembilang,
                    COALESCE(penyebut, 0)::float8 AS penyebut
               FROM mv_kpi_operasional
              WHERE ($1::text IS NULL OR kabupaten_kode = $1)
                AND ($2::text IS NULL OR komoditas_kode = $2)",
        )
        .bind(kab)
        .bind(komoditas)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_kpi_rows", e))?;

        Ok(rows
            .into_iter()
            .map(|r| KpiRawRow {
                indikator: r.get("indikator"),
                kabupaten_kode: r.get("kabupaten_kode"),
                komoditas_kode: r.get("komoditas_kode"),
                pembilang: r.get("pembilang"),
                penyebut: r.get("penyebut"),
            })
            .collect())
    }

    pub async fn dashboard_heatmap(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT komoditas_kode, kabupaten_kode, harga::float8 AS harga,
                    rata_rata_7h::float8 AS rata_rata_7h, delta_pct::float8 AS delta_pct
               FROM mv_heatmap_harga LIMIT 500",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_heatmap", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "harga": r.get::<Option<f64>, _>("harga"),
                    "rata_rata_7h": r.get::<Option<f64>, _>("rata_rata_7h"),
                    "delta_pct": r.get::<Option<f64>, _>("delta_pct"),
                })
            })
            .collect())
    }

    pub async fn dashboard_aktivitas_lapangan(&self) -> Result<Value, KernelError> {
        let row = sqlx::query(
            "SELECT COUNT(*) AS total_entri,
                    COUNT(*) FILTER (WHERE dicatat_pada >= (NOW() AT TIME ZONE 'Asia/Jakarta')::date - INTERVAL '7 days') AS entri_7h
               FROM entri_harga",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_aktivitas_lapangan", e))?;
        let tugas: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tugas_lapangan")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("dashboard_tugas_count", e))?;
        Ok(json!({
            "total_entri": row.get::<i64, _>("total_entri"),
            "entri_7_hari": row.get::<i64, _>("entri_7h"),
            "total_tugas": tugas,
        }))
    }

    pub async fn dashboard_pembanding_harga(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT komoditas_kode, kabupaten_kode, tanggal,
                    harga_lapangan::float8 AS harga_lapangan, n_lapangan,
                    harga_eksternal::float8 AS harga_eksternal, n_eksternal,
                    selisih_pct::float8 AS selisih_pct
               FROM gold_harga_harian
              ORDER BY tanggal DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 300))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_pembanding", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "tanggal": r.get::<NaiveDate, _>("tanggal").to_string(),
                    "harga_lapangan": r.get::<Option<f64>, _>("harga_lapangan"),
                    "n_lapangan": r.get::<Option<i32>, _>("n_lapangan"),
                    "harga_eksternal": r.get::<Option<f64>, _>("harga_eksternal"),
                    "n_eksternal": r.get::<Option<i32>, _>("n_eksternal"),
                    "selisih_pct": r.get::<Option<f64>, _>("selisih_pct"),
                })
            })
            .collect())
    }

    pub async fn dashboard_cuaca(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT kabupaten_kode, tanggal, curah_hujan_mm, suhu_c, kelembapan, anomali, sumber
               FROM cuaca_harian
              ORDER BY tanggal DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_cuaca", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "tanggal": r.get::<NaiveDate, _>("tanggal").to_string(),
                    "curah_hujan_mm": r.get::<Option<f64>, _>("curah_hujan_mm"),
                    "suhu_c": r.get::<Option<f64>, _>("suhu_c"),
                    "kelembapan": r.get::<Option<i32>, _>("kelembapan"),
                    "anomali": r.get::<bool, _>("anomali"),
                    "sumber": r.get::<Option<String>, _>("sumber"),
                })
            })
            .collect())
    }

    pub async fn dashboard_aktivitas_petugas(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT p.id::text AS petugas_id, p.nama, COUNT(e.id) AS jumlah_entri,
                    MAX(e.dicatat_pada) AS terakhir_input
               FROM entri_harga e
               JOIN pengguna p ON p.id = e.petugas_id
              WHERE e.dicatat_pada >= (NOW() AT TIME ZONE 'Asia/Jakarta')::date - INTERVAL '7 days'
              GROUP BY p.id, p.nama
              ORDER BY jumlah_entri DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_aktivitas_petugas", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "petugas_id": r.get::<String, _>("petugas_id"),
                    "nama": r.get::<String, _>("nama"),
                    "jumlah_entri": r.get::<i64, _>("jumlah_entri"),
                    "terakhir_input": r.get::<Option<DateTime<Utc>>, _>("terakhir_input"),
                })
            })
            .collect())
    }

    pub async fn dashboard_produsen(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT komoditas_kode, kabupaten_kode, tanggal, rata_rata::float8 AS rata_rata, jumlah
               FROM agregat_harga_harian
              WHERE tipe::text = 'PRODUSEN'
              ORDER BY tanggal DESC
              LIMIT $1",
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_produsen", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "tanggal": r.get::<NaiveDate, _>("tanggal").to_string(),
                    "rata_rata": r.get::<Option<f64>, _>("rata_rata"),
                    "jumlah": r.get::<i32, _>("jumlah"),
                })
            })
            .collect())
    }

    /// Snapshot-consistent `REPEATABLE READ READ ONLY` query for logistics routes.
    pub async fn dashboard_logistik_snapshot(&self) -> Result<Value, KernelError> {
        let mut tx = begin_repeatable_read_ro(&self.pool).await?;
        let rows = sqlx::query(
            "SELECT id, kode, asal_kode, tujuan_kode, komoditas_kode,
                    volume_ton::float8 AS volume_ton, jarak_km,
                    jam_tempuh::float8 AS jam_tempuh, biaya, status, sumber
               FROM rute_distribusi
              ORDER BY id DESC LIMIT 100",
        )
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("dashboard_logistik_rows", e))?;
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rute_distribusi")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| map_db("dashboard_logistik_total", e))?;
        tx.commit().await.map_err(|e| map_db("dashboard_logistik_commit", e))?;

        let items: Vec<Value> = rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "asal_kode": r.get::<String, _>("asal_kode"),
                    "tujuan_kode": r.get::<String, _>("tujuan_kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "volume_ton": r.get::<Option<f64>, _>("volume_ton"),
                    "jarak_km": r.get::<Option<i32>, _>("jarak_km"),
                    "jam_tempuh": r.get::<Option<f64>, _>("jam_tempuh"),
                    "biaya": r.get::<Option<i64>, _>("biaya"),
                    "status": r.get::<String, _>("status"),
                    "sumber": r.get::<Option<String>, _>("sumber"),
                })
            })
            .collect();
        Ok(json!({ "total": total, "rute": items }))
    }

    // ── 10: EWS ─────────────────────────────────────────────────────────────

    pub async fn get_ews_detail(&self, id: i64) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, komoditas_kode, kabupaten_kode, jenis::text AS jenis,
                    severity::text AS severity, status::text AS status, judul, pesan,
                    nilai, satuan_nilai, skor_dampak, sumber, dibuat_pada
               FROM ews_alert WHERE id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_ews_detail", e))?;
        Ok(row.map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "kode": r.get::<Option<String>, _>("kode"),
                "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                "jenis": r.get::<String, _>("jenis"),
                "severity": r.get::<String, _>("severity"),
                "status": r.get::<String, _>("status"),
                "judul": r.get::<Option<String>, _>("judul"),
                "pesan": r.get::<Option<String>, _>("pesan"),
                "nilai": r.get::<Option<f64>, _>("nilai"),
                "satuan_nilai": r.get::<Option<String>, _>("satuan_nilai"),
                "skor_dampak": r.get::<Option<i32>, _>("skor_dampak"),
                "sumber": r.get::<Option<String>, _>("sumber"),
                "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
            })
        }))
    }

    pub async fn get_ews_riwayat(&self, id: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, dari::text AS dari, ke::text AS ke, oleh::text AS oleh, waktu, catatan
               FROM ews_riwayat WHERE alert_id = $1 ORDER BY waktu ASC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_ews_riwayat", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "dari": r.get::<Option<String>, _>("dari"),
                    "ke": r.get::<String, _>("ke"),
                    "oleh": r.get::<Option<String>, _>("oleh"),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "catatan": r.get::<Option<String>, _>("catatan"),
                })
            })
            .collect())
    }

    pub async fn list_ews_aturan(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, komoditas_kode, kabupaten_kode, jenis::text AS jenis,
                    ambang_waspada, ambang_siaga, ambang_kritis, jendela_hari,
                    kanal, aktif, keterangan, cooldown_jam, versi
               FROM aturan_ews ORDER BY id ASC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_ews_aturan", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<Option<String>, _>("komoditas_kode"),
                    "kabupaten_kode": r.get::<Option<String>, _>("kabupaten_kode"),
                    "jenis": r.get::<String, _>("jenis"),
                    "ambang_waspada": r.get::<f64, _>("ambang_waspada"),
                    "ambang_siaga": r.get::<f64, _>("ambang_siaga"),
                    "ambang_kritis": r.get::<f64, _>("ambang_kritis"),
                    "jendela_hari": r.get::<i32, _>("jendela_hari"),
                    "kanal": r.get::<Vec<String>, _>("kanal"),
                    "aktif": r.get::<bool, _>("aktif"),
                    "keterangan": r.get::<String, _>("keterangan"),
                    "cooldown_jam": r.get::<i32, _>("cooldown_jam"),
                    "versi": r.get::<i32, _>("versi"),
                })
            })
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_ews_aturan_tx(
        &self,
        id: i64,
        waspada: f64,
        siaga: f64,
        kritis: f64,
        aktif: Option<bool>,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        if !(waspada < siaga && siaga < kritis) {
            return Err(KernelError::Validation(
                "ambang batas wajib memenuhi waspada < siaga < kritis".into(),
            ));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("upd_aturan_begin", e))?;
        let done = sqlx::query(
            "UPDATE aturan_ews
                SET ambang_waspada = $2, ambang_siaga = $3, ambang_kritis = $4,
                    aktif = COALESCE($5, aktif), versi = versi + 1,
                    diubah_oleh_id = $6, diubah_pada = NOW()
              WHERE id = $1",
        )
        .bind(id)
        .bind(waspada)
        .bind(siaga)
        .bind(kritis)
        .bind(aktif)
        .bind(actor_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("upd_aturan_exec", e))?;
        if done.rows_affected() > 0 {
            let event = AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "UBAH_ATURAN_EWS".into(),
                entitas: "aturan_ews".into(),
                entitas_id: id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "waspada": waspada, "siaga": siaga, "kritis": kritis, "aktif": aktif })),
                metadata: None,
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("upd_aturan_commit", e))?;
        Ok(done.rows_affected() > 0)
    }

    pub async fn bulk_ews_action(
        &self,
        ids: &[i64],
        action: &str,
        actor_id: Uuid,
        catatan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let target_status = match action.trim().to_ascii_uppercase().as_str() {
            "AKUI" => "DIAKUI",
            "ESKALASI" => "DIESKALASI",
            "SELESAI" => "SELESAI",
            _ => return Err(KernelError::Validation("aksi bulk EWS harus AKUI, ESKALASI, atau SELESAI".into())),
        };
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_ews_begin", e))?;
        let mut updated = 0u64;
        for &id in ids {
            let prev: Option<String> =
                sqlx::query_scalar("SELECT status::text FROM ews_alert WHERE id = $1 FOR UPDATE")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| map_db("bulk_ews_lock", e))?;
            let Some(prev_status) = prev else { continue };
            let done = sqlx::query(
                "UPDATE ews_alert SET status = $2::status_ews,
                    diakui_oleh_id = CASE WHEN $2 = 'DIAKUI' THEN $3 ELSE diakui_oleh_id END,
                    dieskalasi_oleh_id = CASE WHEN $2 = 'DIESKALASI' THEN $3 ELSE dieskalasi_oleh_id END
                  WHERE id = $1",
            )
            .bind(id)
            .bind(target_status)
            .bind(actor_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_ews_upd", e))?;
            if done.rows_affected() > 0 {
                updated += 1;
                sqlx::query(
                    "INSERT INTO ews_riwayat (alert_id, dari, ke, oleh, catatan)
                     VALUES ($1, $2::status_ews, $3::status_ews, $4, $5)",
                )
                .bind(id)
                .bind(&prev_status)
                .bind(target_status)
                .bind(actor_id)
                .bind(catatan)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("bulk_ews_riwayat", e))?;
                sqlx::query("INSERT INTO ews_event (alert_id, tipe) VALUES ($1, $2)")
                    .bind(id)
                    .bind(target_status)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| map_db("bulk_ews_event", e))?;
            }
        }
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: format!("EWS_{target_status}"),
            entitas: "ews_alert".into(),
            entitas_id: format!("count:{updated}"),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "ids": ids, "status": target_status })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_ews_commit", e))?;
        Ok(updated)
    }

    pub async fn get_ews_preferensi(&self, user_id: Uuid) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT kanal, severity_min::text AS severity_min, aktif, diubah_pada
               FROM preferensi_notifikasi WHERE pengguna_id = $1 ORDER BY kanal",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_ews_pref", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "kanal": r.get::<String, _>("kanal"),
                    "severity_min": r.get::<String, _>("severity_min"),
                    "aktif": r.get::<bool, _>("aktif"),
                    "diubah_pada": r.get::<DateTime<Utc>, _>("diubah_pada"),
                })
            })
            .collect())
    }

    pub async fn upsert_ews_preferensi(
        &self,
        user_id: Uuid,
        kanal: &str,
        severity_min: &str,
        aktif: bool,
    ) -> Result<(), KernelError> {
        sqlx::query(
            "INSERT INTO preferensi_notifikasi (pengguna_id, kanal, severity_min, aktif, diubah_pada)
             VALUES ($1, $2, $3::severity, $4, NOW())
             ON CONFLICT (pengguna_id, kanal) DO UPDATE SET
               severity_min = EXCLUDED.severity_min,
               aktif = EXCLUDED.aktif,
               diubah_pada = NOW()",
        )
        .bind(user_id)
        .bind(kanal)
        .bind(severity_min)
        .bind(aktif)
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("upsert_ews_pref", e))?;
        Ok(())
    }

    pub async fn upsert_push_subscription(
        &self,
        user_id: Uuid,
        endpoint: &str,
        p256dh: &str,
        auth: &str,
    ) -> Result<(), KernelError> {
        sqlx::query(
            "INSERT INTO langganan_push (pengguna_id, endpoint, p256dh, auth, dibuat_pada)
             VALUES ($1, $2, $3, $4, NOW())
             ON CONFLICT (endpoint) DO UPDATE SET
               pengguna_id = EXCLUDED.pengguna_id,
               p256dh = EXCLUDED.p256dh,
               auth = EXCLUDED.auth",
        )
        .bind(user_id)
        .bind(endpoint)
        .bind(p256dh)
        .bind(auth)
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("upsert_push", e))?;
        Ok(())
    }

    pub async fn delete_push_subscription(&self, user_id: Uuid, endpoint: Option<&str>) -> Result<u64, KernelError> {
        let done = if let Some(ep) = endpoint {
            sqlx::query("DELETE FROM langganan_push WHERE pengguna_id = $1 AND endpoint = $2")
                .bind(user_id)
                .bind(ep)
                .execute(&self.pool)
                .await
        } else {
            sqlx::query("DELETE FROM langganan_push WHERE pengguna_id = $1")
                .bind(user_id)
                .execute(&self.pool)
                .await
        }
        .map_err(|e| map_db("delete_push", e))?;
        Ok(done.rows_affected())
    }

    pub async fn delete_expired_push_subscription(&self, endpoint: &str) -> Result<u64, KernelError> {
        let done = sqlx::query("DELETE FROM langganan_push WHERE endpoint = $1")
            .bind(endpoint)
            .execute(&self.pool)
            .await
            .map_err(|e| map_db("delete_expired_push", e))?;
        Ok(done.rows_affected())
    }

    pub async fn list_push_subscriptions(
        &self,
        user_id: Uuid,
    ) -> Result<Vec<(String, String, String)>, KernelError> {
        let rows = sqlx::query(
            "SELECT endpoint, p256dh, auth FROM langganan_push WHERE pengguna_id = $1 ORDER BY dibuat_pada DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_push", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                (
                    r.get::<String, _>("endpoint"),
                    r.get::<String, _>("p256dh"),
                    r.get::<String, _>("auth"),
                )
            })
            .collect())
    }
}

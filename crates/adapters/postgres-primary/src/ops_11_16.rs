//! Regions and road closures of the spatial map, and the reference data of interventions.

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

#[derive(Debug, Clone)]
pub struct GangguanInput {
    pub judul: String,
    pub jenis: String,
    pub tingkat: String,
    pub kabupaten_kode: Option<String>,
    pub ruas_jalan: Option<String>,
    pub lat: f64,
    pub lng: f64,
    pub radius_m: i32,
    pub keterangan: Option<String>,
    pub aktif: bool,
    /// When it began; `None` is now. A past disruption may be recorded with its real start.
    pub mulai: Option<DateTime<Utc>>,
    pub perkiraan_selesai: Option<DateTime<Utc>>,
    /// `kalender_bencana` row that caused it.
    pub bencana_id: Option<Uuid>,
}

/// A `bencana_id` that does not exist is the caller's mistake, not ours.
pub(crate) fn map_gangguan(ctx: &str, e: sqlx::Error) -> KernelError {
    let bencana = e.as_database_error().and_then(|d| d.constraint()) == Some("gangguan_jalan_bencana_id_fkey");
    if bencana {
        return KernelError::Validation("bencana_id tidak ditemukan di Kalender Aceh".into());
    }
    map_db(ctx, e)
}

#[derive(Debug, Clone)]
pub struct PgOps1116 {
    pub(crate) pool: PgPool,
}

impl PgOps1116 {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Registry models, projections and simulations on the same pool.
    pub fn prediksi(&self) -> crate::PgPrediksiOps {
        crate::PgPrediksiOps::new(self.pool.clone())
    }

    /// Results published by the ML cycles on the same pool.
    pub fn ml_terbit(&self) -> crate::PgMlTerbitOps {
        crate::PgMlTerbitOps::new(self.pool.clone())
    }

    /// Accuracy of the published price forecasts.
    pub fn ml_evaluasi(&self) -> crate::PgMlEvaluasiOps {
        crate::PgMlEvaluasiOps::new(self.pool.clone())
    }

    /// Training runs and crawls in one history.
    pub fn riwayat(&self) -> crate::riwayat_ops::PgRiwayatOps {
        crate::riwayat_ops::PgRiwayatOps::new(self.pool.clone())
    }

    // ── 12: Peta Spasial ────────────────────────────────────────────────────

    /// Regencies with the commodity of the largest price change in the newest balance; with `tanpa_demo` seed
    /// balances are not read.
    pub async fn spasial_wilayah(&self, tanpa_demo: bool) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT w.kode, w.nama, w.level, w.lat, w.lng,
                    n.delta_harga_pct::float8 AS delta,
                    COALESCE(k.nama, '') AS komoditas,
                    EXISTS (SELECT 1 FROM pasar p WHERE p.kabupaten_kode = w.kode AND p.aktif) AS punya_pasar,
                    g.min_lat, g.min_lng, g.max_lat, g.max_lng
               FROM wilayah w
               LEFT JOIN LATERAL (
                    SELECT komoditas_kode, delta_harga_pct
                      FROM neraca_wilayah
                     WHERE kabupaten_kode = w.kode AND NOT ($1 AND sumber = 'DEMO')
                       AND periode = (SELECT MAX(periode) FROM neraca_wilayah WHERE NOT ($1 AND sumber = 'DEMO'))
                     ORDER BY ABS(delta_harga_pct) DESC, komoditas_kode
                     LIMIT 1
               ) n ON true
               LEFT JOIN komoditas k ON k.kode = n.komoditas_kode
               LEFT JOIN wilayah_geometri g ON g.kabupaten_kode = w.kode
              ORDER BY w.kode",
        )
        .bind(tanpa_demo)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("spasial_wilayah", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                // Without a balance for the period the state is unknown, which is not the same as stable.
                let delta = r.get::<Option<f64>, _>("delta");
                let status = spasial::kelas_perubahan_harga(delta);
                json!({
                    "kode": r.get::<String, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "level": r.get::<String, _>("level"),
                    "lat": r.get::<f64, _>("lat"),
                    "lng": r.get::<f64, _>("lng"),
                    "delta": delta.unwrap_or(0.0),
                    "komoditas": r.get::<String, _>("komoditas"),
                    "status": status,
                    "punya_pasar": r.get::<bool, _>("punya_pasar"),
                    "bbox": {
                        "min_lat": r.get::<Option<f64>, _>("min_lat"),
                        "min_lng": r.get::<Option<f64>, _>("min_lng"),
                        "max_lat": r.get::<Option<f64>, _>("max_lat"),
                        "max_lng": r.get::<Option<f64>, _>("max_lng"),
                    }
                })
            })
            .collect())
    }

    pub async fn create_gangguan_tx(
        &self,
        g: &GangguanInput,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<(Uuid, String), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("create_gangguan_begin", e))?;
        let kode = format!("GJ-{}", Uuid::new_v4().simple().to_string()[..12].to_ascii_uppercase());
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO gangguan_jalan
               (kode, judul, jenis, tingkat, kabupaten_kode, ruas_jalan, lat, lng, radius_m, keterangan, aktif, mulai,
                perkiraan_selesai, bencana_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, COALESCE($13, NOW()), $12, $14)
             RETURNING id",
        )
        .bind(&kode)
        .bind(&g.judul)
        .bind(&g.jenis)
        .bind(&g.tingkat)
        .bind(g.kabupaten_kode.as_deref())
        .bind(g.ruas_jalan.as_deref().unwrap_or(""))
        .bind(g.lat)
        .bind(g.lng)
        .bind(g.radius_m)
        .bind(g.keterangan.as_deref().unwrap_or(""))
        .bind(g.aktif)
        .bind(g.perkiraan_selesai)
        .bind(g.mulai)
        .bind(g.bencana_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_gangguan("create_gangguan_insert", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "TAMBAH_GANGGUAN_JALAN".into(),
            entitas: "gangguan_jalan".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "judul": g.judul, "tingkat": g.tingkat, "mulai": g.mulai, "bencana_id": g.bencana_id })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("create_gangguan_commit", e))?;
        Ok((id, kode))
    }

    pub async fn delete_gangguan_tx(
        &self,
        id: Uuid,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("del_gangguan_begin", e))?;
        let done = sqlx::query("DELETE FROM gangguan_jalan WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("del_gangguan_exec", e))?;
        if done.rows_affected() > 0 {
            let event = AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "HAPUS_GANGGUAN_JALAN".into(),
                entitas: "gangguan_jalan".into(),
                entitas_id: id.to_string(),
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
        tx.commit().await.map_err(|e| map_db("del_gangguan_commit", e))?;
        Ok(done.rows_affected() > 0)
    }

    // ── 14: Intervensi ──────────────────────────────────────────────────────

    pub async fn list_intervensi_tahap(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT siklus::text AS siklus, kode_tahap, urutan, label, petunjuk,
                    izin_dibutuhkan, sla_hari
               FROM tahap_intervensi_def
              ORDER BY siklus, urutan",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_tahap", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "siklus": r.get::<String, _>("siklus"),
                    "kode_tahap": r.get::<String, _>("kode_tahap"),
                    "urutan": r.get::<i32, _>("urutan"),
                    "label": r.get::<String, _>("label"),
                    "petunjuk": r.get::<Option<String>, _>("petunjuk"),
                    "izin_dibutuhkan": r.get::<Option<String>, _>("izin_dibutuhkan"),
                    "sla_hari": r.get::<Option<i32>, _>("sla_hari"),
                })
            })
            .collect())
    }

    pub async fn list_intervensi_alur(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT kode, nama, jenis, siklus::text AS siklus, tahap_tujuan, aktif
               FROM alur_persetujuan ORDER BY kode",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_alur", e))?;
        let step_rows = sqlx::query(
            "SELECT alur_kode, urutan, label, izin_dibutuhkan
               FROM alur_persetujuan_langkah
              ORDER BY alur_kode, urutan",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_alur_langkah", e))?;
        let mut steps_map: std::collections::HashMap<String, Vec<Value>> =
            std::collections::HashMap::new();
        for sr in step_rows {
            let kode: String = sr.get("alur_kode");
            steps_map.entry(kode).or_default().push(json!({
                "urutan": sr.get::<i32, _>("urutan"),
                "label": sr.get::<String, _>("label"),
                "izin_dibutuhkan": sr.get::<String, _>("izin_dibutuhkan"),
            }));
        }
        Ok(rows
            .into_iter()
            .map(|r| {
                let kode: String = r.get("kode");
                let langkah = steps_map.remove(&kode).unwrap_or_default();
                json!({
                    "kode": kode,
                    "nama": r.get::<String, _>("nama"),
                    "jenis": r.get::<String, _>("jenis"),
                    "siklus": r.get::<Option<String>, _>("siklus"),
                    "tahap_tujuan": r.get::<Option<String>, _>("tahap_tujuan"),
                    "aktif": r.get::<bool, _>("aktif"),
                    "langkah": langkah,
                })
            })
            .collect())
    }

    pub async fn resolve_intervensi_id(&self, id_or_kode: &str) -> Result<Option<Uuid>, KernelError> {
        match Uuid::parse_str(id_or_kode) {
            Ok(uuid) => sqlx::query_scalar("SELECT id FROM intervensi WHERE id = $1 LIMIT 1")
                .bind(uuid)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| map_db("resolve_intervensi_uuid", e)),
            Err(_) => sqlx::query_scalar("SELECT id FROM intervensi WHERE kode = $1 LIMIT 1")
                .bind(id_or_kode)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| map_db("resolve_intervensi_id", e)),
        }
    }
}

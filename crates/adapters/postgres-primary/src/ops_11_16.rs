//! Live SQLx operations for tasks 11–15:
//! - `11` Prediksi & XAI (`promosi`, detail, CSV export, `ml` status, `registri/bulk`)
//! - `12` Spasial (`wilayah`, `neraca`, `rute`, `kandidat-cold-storage`, `geometri`, `lokasi`, `titik-desa`, `gangguan-jalan` CRUD, `optimasi-rute`)
//! - `13` Cold Storage (`fasilitas/{id}` detail & patch, `telemetri` single & batch `UNNEST`, `transaksi` `FOR UPDATE` anti-negative, `bulk`)
//! - `14` Intervensi (`tahap`, `alur`, `persetujuan`, `riwayat`, create, submit, decide w/ SoD & `DITOLAK` audit, `PATCH tahap` optimistic lock, `bulk`)
//! - `15` Policy Brief (detail, `generate` persistence outside LLM call, `bulk`)

use backoffice::sanitize_csv_cell;
use chrono::{DateTime, NaiveDate, Utc};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn csv_cell(v: &str) -> String {
    let s = sanitize_csv_cell(v);
    if s.contains([',', '"', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

#[derive(Debug, Clone)]
pub struct TelemetriBatchItem {
    pub fasilitas_id: Uuid,
    pub waktu: DateTime<Utc>,
    pub suhu_c: f64,
    pub kelembapan_pct: Option<f64>,
    pub sumber: String,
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
}

#[derive(Debug, Clone)]
pub struct PgOps1116 {
    pool: PgPool,
}

impl PgOps1116 {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ── 11: Prediksi & XAI ──────────────────────────────────────────────────

    pub async fn list_model_promosi(&self, model_id: i64) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, model_id, komoditas_kode, aksi, status_lama, status_baru,
                    model_digantikan_id, oleh::text AS oleh, waktu
               FROM model_promosi
              WHERE model_id = $1
              ORDER BY waktu DESC",
        )
        .bind(model_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_model_promosi", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "model_id": r.get::<i64, _>("model_id"),
                    "komoditas_kode": r.get::<Option<String>, _>("komoditas_kode"),
                    "aksi": r.get::<String, _>("aksi"),
                    "status_lama": r.get::<Option<String>, _>("status_lama"),
                    "status_baru": r.get::<Option<String>, _>("status_baru"),
                    "model_digantikan_id": r.get::<Option<i64>, _>("model_digantikan_id"),
                    "oleh": r.get::<Option<String>, _>("oleh"),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                })
            })
            .collect())
    }

    pub async fn get_prediksi_by_kode(&self, kode_or_id: &str) -> Result<Option<Value>, KernelError> {
        let num_id = kode_or_id.parse::<i64>().ok();
        let row = sqlx::query(
            "SELECT id, kode, komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari,
                    nilai, bawah, atas, harga_dasar, model_versi, model_id, faktor, sumber, dibuat_pada
               FROM prediksi_harga
              WHERE kode = $1 OR ($2::bigint IS NOT NULL AND id = $2)
              LIMIT 1",
        )
        .bind(kode_or_id)
        .bind(num_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_prediksi_by_kode", e))?;
        Ok(row.map(|r| {
            json!({
                "id": r.get::<i64, _>("id"),
                "kode": r.get::<Option<String>, _>("kode"),
                "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                "tanggal_target": r.get::<NaiveDate, _>("tanggal_target").to_string(),
                "horizon_hari": r.get::<i32, _>("horizon_hari"),
                "nilai": r.get::<i32, _>("nilai"),
                "bawah": r.get::<Option<i32>, _>("bawah"),
                "atas": r.get::<Option<i32>, _>("atas"),
                "harga_dasar": r.get::<Option<i32>, _>("harga_dasar"),
                "model_versi": r.get::<Option<String>, _>("model_versi"),
                "model_id": r.get::<Option<i64>, _>("model_id"),
                "xai_faktor": r.get::<Option<Value>, _>("faktor"),
                "sumber": r.get::<Option<String>, _>("sumber"),
                "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
            })
        }))
    }

    /// Full projection parity for `GET /v1/prediksi/{kode}?kabupaten=1171&horizon=14`
    /// matching Go `apps/api/internal/prediksi/{repository,usecase,dto}`.
    pub async fn get_prediksi_proyeksi(
        &self,
        kode: &str,
        kabupaten: &str,
        horizon: i32,
    ) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT p.id, p.model_id, p.komoditas_kode, k.nama AS komoditas_nama,
                    p.kabupaten_kode, kb.nama AS kabupaten_nama, p.tanggal_target,
                    p.horizon_hari, p.nilai, p.bawah, p.atas, p.harga_dasar, p.faktor,
                    p.sumber, m.versi AS model_versi, m.nama AS model_nama,
                    m.mape::float8 AS model_mape, m.dilatih_pada AS model_dilatih
               FROM prediksi_harga p
               JOIN komoditas k ON k.kode = p.komoditas_kode
               JOIN kabupaten kb ON kb.kode = p.kabupaten_kode
               JOIN model_registry m ON m.id = p.model_id
              WHERE m.status::text = 'PRODUKSI'
                AND p.komoditas_kode = $1
                AND p.kabupaten_kode = $2
                AND p.horizon_hari = $3
              ORDER BY p.tanggal_target DESC
              LIMIT 1",
        )
        .bind(kode)
        .bind(kabupaten)
        .bind(horizon)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_prediksi_proyeksi", e))?;

        let Some(r) = row else {
            return Ok(None);
        };

        let model_id: i64 = r.get("model_id");
        let komoditas_kode: String = r.get("komoditas_kode");
        let komoditas_nama: String = r.get("komoditas_nama");
        let kabupaten_kode: String = r.get("kabupaten_kode");
        let kabupaten_nama: String = r.get("kabupaten_nama");
        let tanggal_target: NaiveDate = r.get("tanggal_target");
        let horizon_hari: i32 = r.get("horizon_hari");
        let nilai: i32 = r.get("nilai");
        let bawah: i32 = r.get::<Option<i32>, _>("bawah").unwrap_or(nilai);
        let atas: i32 = r.get::<Option<i32>, _>("atas").unwrap_or(nilai);
        let harga_dasar: i32 = r.get::<Option<i32>, _>("harga_dasar").unwrap_or(nilai);
        let faktor_val = r
            .get::<Option<Value>, _>("faktor")
            .unwrap_or_else(|| json!([]));
        let sumber: String = r
            .get::<Option<String>, _>("sumber")
            .unwrap_or_else(|| "MODEL".into());
        let model_versi: String = r.get("model_versi");
        let model_nama: String = r.get("model_nama");
        let model_mape: f64 = r.get::<Option<f64>, _>("model_mape").unwrap_or(0.0);
        let model_dilatih: DateTime<Utc> = r.get("model_dilatih");

        let dasar = tanggal_target - chrono::Duration::days(i64::from(horizon_hari));
        let dari = dasar - chrono::Duration::days(30);

        let riwayat_rows = sqlx::query(
            "SELECT e.dicatat_pada::date AS tanggal, ROUND(AVG(e.harga))::int AS harga
               FROM entri_harga e
               JOIN pasar ps ON ps.kode = e.pasar_id
              WHERE e.komoditas_kode = $1
                AND ps.kabupaten_kode = $2
                AND e.tipe = 'KONSUMEN'
                AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                AND e.dicatat_pada >= $3::date
                AND e.dicatat_pada < $4::date
              GROUP BY e.dicatat_pada::date
              ORDER BY tanggal",
        )
        .bind(&komoditas_kode)
        .bind(&kabupaten_kode)
        .bind(dari)
        .bind(dasar)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_prediksi_riwayat", e))?;

        let jalur_rows = sqlx::query(
            "SELECT tanggal_target, horizon_hari, nilai, bawah, atas
               FROM prediksi_harga
              WHERE komoditas_kode = $1
                AND kabupaten_kode = $2
                AND model_id = $3
                AND horizon_hari <= $4
                AND tanggal_target - horizon_hari = $5::date
              ORDER BY horizon_hari",
        )
        .bind(&komoditas_kode)
        .bind(&kabupaten_kode)
        .bind(model_id)
        .bind(horizon_hari)
        .bind(dasar)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_prediksi_jalur", e))?;

        let mut seri = Vec::with_capacity(riwayat_rows.len() + jalur_rows.len() + 1);
        for rr in riwayat_rows {
            seri.push(json!({
                "tanggal": rr.get::<NaiveDate, _>("tanggal").format("%Y-%m-%d").to_string(),
                "aktual": rr.get::<i32, _>("harga"),
            }));
        }
        seri.push(json!({
            "tanggal": dasar.format("%Y-%m-%d").to_string(),
            "aktual": harga_dasar,
            "proyeksi": harga_dasar,
            "bawah": harga_dasar,
            "atas": harga_dasar,
        }));
        for jr in jalur_rows {
            let j_nilai: i32 = jr.get("nilai");
            seri.push(json!({
                "tanggal": jr.get::<NaiveDate, _>("tanggal_target").format("%Y-%m-%d").to_string(),
                "proyeksi": j_nilai,
                "bawah": jr.get::<Option<i32>, _>("bawah").unwrap_or(j_nilai),
                "atas": jr.get::<Option<i32>, _>("atas").unwrap_or(j_nilai),
            }));
        }

        let pct = |v: i32| -> f64 {
            if harga_dasar <= 0 {
                0.0
            } else {
                (((f64::from(v - harga_dasar)) / f64::from(harga_dasar)) * 1000.0).round() / 10.0
            }
        };
        let perubahan_pct = pct(nilai);
        let bawah_pct = pct(bawah);
        let atas_pct = pct(atas);
        let arah = if perubahan_pct < 0.0 { "turun" } else { "naik" };
        let pct_txt = format!("{:.1}", perubahan_pct.abs()).replace('.', ",");
        let kab_label = kabupaten_nama
            .split_whitespace()
            .map(|w| {
                let low = w.to_ascii_lowercase();
                let mut chars = low.chars();
                match chars.next() {
                    Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let base_narasi = format!(
            "{komoditas_nama} di {kab_label} diproyeksi {arah} {pct_txt}% dalam {horizon_hari} hari."
        );
        let narasi = faktor_val
            .as_array()
            .and_then(|arr| {
                arr.iter().max_by(|a, b| {
                    let ak = a.get("kontribusi").and_then(Value::as_f64).unwrap_or(0.0).abs();
                    let bk = b.get("kontribusi").and_then(Value::as_f64).unwrap_or(0.0).abs();
                    ak.total_cmp(&bk)
                })
            })
            .and_then(|top| {
                let nama = top.get("nama").and_then(Value::as_str)?;
                let detail = top.get("detail").and_then(Value::as_str).unwrap_or("");
                Some(format!(
                    "{base_narasi} Faktor paling berpengaruh: {} ({}).",
                    nama.to_lowercase(),
                    detail.to_lowercase()
                ))
            })
            .unwrap_or(base_narasi);
        let rekomendasi: Vec<String> = if perubahan_pct > 5.0 {
            vec![
                format!(
                    "Siapkan operasi pasar {} di {kab_label}",
                    komoditas_nama.to_lowercase()
                ),
                "Petakan pasokan alternatif dari sentra terdekat".into(),
                "Ajukan dukungan subsidi ongkos angkut ke Kanwil DJPb".into(),
            ]
        } else if perubahan_pct < -3.0 {
            vec![
                "Arahkan surplus ke cold storage terdekat".into(),
                "Hubungkan agregator dengan pembeli antardaerah".into(),
            ]
        } else {
            vec![
                "Lanjutkan pemantauan rutin".into(),
                "Verifikasi silang dengan rilis BPS mingguan".into(),
            ]
        };

        Ok(Some(json!({
            "komoditas_kode": komoditas_kode,
            "komoditas_nama": komoditas_nama,
            "kabupaten_kode": kabupaten_kode,
            "kabupaten_nama": kabupaten_nama,
            "horizon_hari": horizon_hari,
            "harga_kini": harga_dasar,
            "perubahan_pct": perubahan_pct,
            "bawah_pct": bawah_pct,
            "atas_pct": atas_pct,
            "seri": seri,
            "faktor": faktor_val,
            "narasi": narasi,
            "model": {
                "nama": model_nama,
                "versi": model_versi,
                "mape": model_mape,
                "dilatih": model_dilatih.format("%Y-%m-%d").to_string(),
            },
            "rekomendasi": rekomendasi,
            "sumber": sumber,
        })))
    }

    pub async fn export_prediksi_csv(&self, kode_or_id: &str) -> Result<Option<String>, KernelError> {
        let Some(p) = self.get_prediksi_by_kode(kode_or_id).await? else {
            return Ok(None);
        };
        let mut out = String::from(
            "id,kode,komoditas_kode,kabupaten_kode,tanggal_target,horizon_hari,nilai,bawah,atas,model_versi\n",
        );
        let row = [
            p["id"].to_string(),
            p["kode"].as_str().unwrap_or_default().to_string(),
            p["komoditas_kode"].as_str().unwrap_or_default().to_string(),
            p["kabupaten_kode"].as_str().unwrap_or_default().to_string(),
            p["tanggal_target"].as_str().unwrap_or_default().to_string(),
            p["horizon_hari"].to_string(),
            p["nilai"].to_string(),
            p["bawah"].as_i64().map(|v| v.to_string()).unwrap_or_default(),
            p["atas"].as_i64().map(|v| v.to_string()).unwrap_or_default(),
            p["model_versi"].as_str().unwrap_or_default().to_string(),
        ];
        out.push_str(&row.iter().map(|c| csv_cell(c)).collect::<Vec<_>>().join(","));
        out.push('\n');
        Ok(Some(out))
    }

    pub async fn prediksi_ml_status(&self) -> Result<Value, KernelError> {
        let models: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM model_registry")
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("ml_status_models", e))?;
        let prod: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM model_registry WHERE status = 'PRODUKSI'::status_model",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("ml_status_prod", e))?;
        let configured = std::env::var("ML_SERVICE_URL").ok().filter(|s| !s.is_empty()).is_some();
        Ok(json!({
            "tersedia": configured || prod > 0,
            "ml_service_configured": configured,
            "total_models": models,
            "production_models": prod,
            "status": if prod > 0 { "ready" } else { "degraded" }
        }))
    }

    pub async fn bulk_model_registry(
        &self,
        ids: &[i64],
        status: &str,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let target = status.trim().to_ascii_uppercase();
        if !matches!(target.as_str(), "PRODUKSI" | "KANDIDAT" | "ARSIP") {
            return Err(KernelError::Validation("status model harus PRODUKSI, KANDIDAT, atau ARSIP".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_model_begin", e))?;
        let mut updated = 0u64;
        for &id in ids {
            let prev: Option<(String, Option<String>)> = sqlx::query(
                "SELECT status::text AS status, komoditas_kode FROM model_registry WHERE id = $1 FOR UPDATE",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_model_lock", e))?
            .map(|r| (r.get("status"), r.get("komoditas_kode")));
            let Some((old_status, kom)) = prev else { continue };
            let done = sqlx::query(
                "UPDATE model_registry SET status = $2::status_model,
                    dipromosikan_oleh = CASE WHEN $2 = 'PRODUKSI' THEN $3 ELSE dipromosikan_oleh END,
                    dipromosikan_pada = CASE WHEN $2 = 'PRODUKSI' THEN NOW() ELSE dipromosikan_pada END
                  WHERE id = $1",
            )
            .bind(id)
            .bind(&target)
            .bind(actor_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_model_upd", e))?;
            if done.rows_affected() > 0 {
                updated += 1;
                sqlx::query(
                    "INSERT INTO model_promosi (model_id, komoditas_kode, aksi, status_lama, status_baru, oleh)
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(id)
                .bind(kom)
                .bind(if target == "PRODUKSI" { "PROMOSI" } else { "UBAH_STATUS" })
                .bind(old_status)
                .bind(&target)
                .bind(actor_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| map_db("bulk_model_promosi", e))?;
            }
        }
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_MODEL_REGISTRY".into(),
            entitas: "model_registry".into(),
            entitas_id: format!("count:{updated}"),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "ids": ids, "status": target })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_model_commit", e))?;
        Ok(updated)
    }

    /// Persist a `'KANDIDAT'` row in `model_registry` with atomic `audit_log` entry (Task 13).
    /// Must only be invoked AFTER `mlv2` (`POST /train`) returns HTTP 2xx outside any DB tx.
    #[allow(clippy::too_many_arguments)]
    pub async fn insert_model_registry_candidate_tx(
        &self,
        komoditas_kode: &str,
        versi: &str,
        mape: f64,
        drift: f64,
        algorithm: &str,
        actor_id: Option<Uuid>,
        principal: Option<&Principal>,
    ) -> Result<(i64, String), KernelError> {
        let kom = komoditas_kode.trim();
        let ver: String = versi.trim().chars().take(50).collect();
        if kom.is_empty() || ver.is_empty() {
            return Err(KernelError::Validation("komoditas_kode dan versi wajib diisi".into()));
        }
        let mape_safe = if mape.is_finite() && mape >= 0.0 {
            mape
        } else {
            return Err(KernelError::Validation("mape harus >= 0".into()));
        };
        let drift_safe = if drift.is_finite() { drift } else { 0.0 };
        let mut kode = format!("MDL-{kom}-{ver}");
        kode.truncate(64);
        let nama = format!("Model {kom} ({ver})");

        let mut tx = self.pool.begin().await.map_err(|e| map_db("ins_model_begin", e))?;
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO model_registry
                (kode, komoditas_kode, nama, versi, mape, drift, status, sumber, algorithm, dilatih_pada)
             VALUES ($1, $2, $3, $4, $5, $6, 'KANDIDAT'::status_model, 'MODEL', $7, NOW())
             RETURNING id",
        )
        .bind(&kode)
        .bind(kom)
        .bind(&nama)
        .bind(&ver)
        .bind(mape_safe)
        .bind(drift_safe)
        .bind(algorithm)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| match e {
            sqlx::Error::Database(ref db_err) if db_err.code().as_deref() == Some("23505") => {
                KernelError::Conflict(format!("model '{kode}' sudah terdaftar"))
            }
            other => map_db("ins_model_registry", other),
        })?;

        let event = AuditWriteEvent {
            aktor_id: actor_id,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "LATIH_MODEL_KANDIDAT".into(),
            entitas: "model_registry".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({
                "id": id,
                "kode": kode,
                "komoditas_kode": kom,
                "versi": ver,
                "mape": mape_safe,
                "status": "KANDIDAT",
            })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("ins_model_commit", e))?;
        Ok((id, kode))
    }

    // ── 12: Peta Spasial ────────────────────────────────────────────────────

    pub async fn spasial_wilayah(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT w.kode, w.nama, w.level, w.lat, w.lng,
                    COALESCE(n.delta_harga_pct, 0)::float8 AS delta,
                    COALESCE(k.nama, '') AS komoditas,
                    EXISTS (SELECT 1 FROM pasar p WHERE p.kabupaten_kode = w.kode AND p.aktif) AS punya_pasar,
                    g.min_lat, g.min_lng, g.max_lat, g.max_lng
               FROM wilayah w
               LEFT JOIN LATERAL (
                    SELECT komoditas_kode, delta_harga_pct
                      FROM neraca_wilayah
                     WHERE kabupaten_kode = w.kode
                       AND periode = (SELECT MAX(periode) FROM neraca_wilayah)
                     ORDER BY ABS(delta_harga_pct) DESC, komoditas_kode
                     LIMIT 1
               ) n ON true
               LEFT JOIN komoditas k ON k.kode = n.komoditas_kode
               LEFT JOIN wilayah_geometri g ON g.kabupaten_kode = w.kode
              ORDER BY w.kode",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("spasial_wilayah", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let delta = r.get::<f64, _>("delta");
                let status = if delta > 10.0 {
                    "defisit"
                } else if delta > 5.0 {
                    "waspada"
                } else if delta < -6.0 {
                    "surplus"
                } else {
                    "normal"
                };
                json!({
                    "kode": r.get::<String, _>("kode"),
                    "nama": r.get::<String, _>("nama"),
                    "level": r.get::<String, _>("level"),
                    "lat": r.get::<f64, _>("lat"),
                    "lng": r.get::<f64, _>("lng"),
                    "delta": delta,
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

    pub async fn spasial_neraca(&self, limit: i64) -> Result<Vec<Value>, KernelError> {
        self.spasial_neraca_filtered(limit, None).await
    }

    pub async fn spasial_neraca_filtered(
        &self,
        limit: i64,
        komoditas_kode: Option<&str>,
    ) -> Result<Vec<Value>, KernelError> {
        let rows = if let Some(kom) = komoditas_kode {
            sqlx::query(
                "SELECT n.id, n.komoditas_kode, k.nama AS komoditas_nama,
                        n.kabupaten_kode, w.nama AS wilayah, n.periode,
                        n.surplus_defisit_ton::float8 AS surplus_defisit_ton,
                        n.delta_harga_pct::float8 AS delta_harga_pct, n.sumber
                   FROM neraca_wilayah n
                   LEFT JOIN komoditas k ON k.kode = n.komoditas_kode
                   LEFT JOIN wilayah w ON w.kode = n.kabupaten_kode
                  WHERE n.periode = (SELECT MAX(periode) FROM neraca_wilayah)
                    AND UPPER(n.komoditas_kode) = UPPER($2)
                  ORDER BY n.kabupaten_kode ASC
                  LIMIT $1",
            )
            .bind(limit.clamp(1, 500))
            .bind(kom)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("spasial_neraca", e))?
        } else {
            sqlx::query(
                "SELECT n.id, n.komoditas_kode, k.nama AS komoditas_nama,
                        n.kabupaten_kode, w.nama AS wilayah, n.periode,
                        n.surplus_defisit_ton::float8 AS surplus_defisit_ton,
                        n.delta_harga_pct::float8 AS delta_harga_pct, n.sumber
                   FROM neraca_wilayah n
                   LEFT JOIN komoditas k ON k.kode = n.komoditas_kode
                   LEFT JOIN wilayah w ON w.kode = n.kabupaten_kode
                  WHERE n.periode = (SELECT MAX(periode) FROM neraca_wilayah)
                  ORDER BY n.komoditas_kode ASC, n.kabupaten_kode ASC
                  LIMIT $1",
            )
            .bind(limit.clamp(1, 500))
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("spasial_neraca", e))?
        };
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "komoditas_nama": r.get::<Option<String>, _>("komoditas_nama"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "wilayah": r.get::<Option<String>, _>("wilayah"),
                    "periode": r.get::<NaiveDate, _>("periode").to_string(),
                    "surplus_defisit_ton": r.get::<Option<f64>, _>("surplus_defisit_ton"),
                    "delta_harga_pct": r.get::<Option<f64>, _>("delta_harga_pct"),
                    "sumber": r.get::<Option<String>, _>("sumber"),
                })
            })
            .collect())
    }

    pub async fn spasial_rute(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, asal_kode, tujuan_kode, komoditas_kode,
                    volume_ton::float8 AS volume_ton, jarak_km,
                    jam_tempuh::float8 AS jam_tempuh, biaya, status, sumber
               FROM rute_distribusi ORDER BY id DESC LIMIT 200",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("spasial_rute", e))?;
        Ok(rows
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
            .collect())
    }

    pub async fn spasial_kandidat_cs(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, kabupaten_kode, lokasi, skor, komponen_skor, alasan, status, sumber
               FROM kandidat_cold_storage ORDER BY skor DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("spasial_kandidat_cs", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "lokasi": r.get::<String, _>("lokasi"),
                    "skor": r.get::<i32, _>("skor"),
                    "komponen_skor": r.get::<Option<Value>, _>("komponen_skor"),
                    "alasan": r.get::<Option<String>, _>("alasan"),
                    "status": r.get::<String, _>("status"),
                    "sumber": r.get::<Option<String>, _>("sumber"),
                })
            })
            .collect())
    }

    pub async fn spasial_geometri(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT kabupaten_kode, geojson, min_lat, min_lng, max_lat, max_lng, sumber
               FROM wilayah_geometri ORDER BY kabupaten_kode",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("spasial_geometri", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "geojson": r.get::<Value, _>("geojson"),
                    "bbox": [
                        r.get::<Option<f64>, _>("min_lng"),
                        r.get::<Option<f64>, _>("min_lat"),
                        r.get::<Option<f64>, _>("max_lng"),
                        r.get::<Option<f64>, _>("max_lat"),
                    ],
                    "sumber": r.get::<Option<String>, _>("sumber"),
                })
            })
            .collect())
    }

    pub async fn spasial_lokasi(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT kode, nama, kabupaten_kode, lat, lng, aktif FROM pasar WHERE aktif = true ORDER BY kode LIMIT 300",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("spasial_lokasi", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "kode": r.get::<String, _>("kode"),
                    "jenis": "PASAR",
                    "nama": r.get::<String, _>("nama"),
                    "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
                    "lat": r.get::<Option<f64>, _>("lat"),
                    "lng": r.get::<Option<f64>, _>("lng"),
                })
            })
            .collect())
    }

    /// Reverse-geocode `(lat, lng)` to the matching kabupaten (`di_dalam: true` when inside bbox).
    pub async fn spasial_lokasi_by_point(&self, lat: f64, lng: f64) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT k.kode, k.nama,
                    (g.min_lat <= $1 AND $1 <= g.max_lat AND g.min_lng <= $2 AND $2 <= g.max_lng) AS di_dalam,
                    ((k.lat - $1) * (k.lat - $1) + (k.lng - $2) * (k.lng - $2)) AS dist2
               FROM kabupaten k
               LEFT JOIN wilayah_geometri g ON g.kabupaten_kode = k.kode
              ORDER BY di_dalam DESC NULLS LAST, dist2 ASC NULLS LAST
              LIMIT 1",
        )
        .bind(lat)
        .bind(lng)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("spasial_lokasi_point", e))?;
        Ok(row.map(|r| {
            let di_dalam = r.get::<Option<bool>, _>("di_dalam").unwrap_or(false);
            let dist2 = r.get::<Option<f64>, _>("dist2").unwrap_or(0.0);
            let jarak_km = if di_dalam { 0.0 } else { (dist2.sqrt() * 111.0 * 10.0).round() / 10.0 };
            json!({
                "kode": r.get::<String, _>("kode"),
                "nama": r.get::<String, _>("nama"),
                "di_dalam": di_dalam,
                "jarak_pusat_km": jarak_km,
            })
        }))
    }

    pub async fn create_gangguan_tx(
        &self,
        g: &GangguanInput,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<Uuid, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("create_gangguan_begin", e))?;
        let kode = format!("GJ-{}", Uuid::new_v4().simple().to_string()[..12].to_ascii_uppercase());
        let tingkat = match g.tingkat.trim().to_ascii_uppercase().as_str() {
            "TUTUP_TOTAL" => "TUTUP_TOTAL",
            _ => "TERHAMBAT",
        };
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO gangguan_jalan
               (kode, judul, jenis, tingkat, kabupaten_kode, ruas_jalan, lat, lng, radius_m, keterangan, aktif, mulai)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, NOW())
             RETURNING id",
        )
        .bind(&kode)
        .bind(&g.judul)
        .bind(&g.jenis)
        .bind(tingkat)
        .bind(g.kabupaten_kode.as_deref())
        .bind(g.ruas_jalan.as_deref().unwrap_or(""))
        .bind(g.lat)
        .bind(g.lng)
        .bind(g.radius_m)
        .bind(g.keterangan.as_deref().unwrap_or(""))
        .bind(g.aktif)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("create_gangguan_insert", e))?;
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
            sesudah: Some(json!({ "judul": g.judul, "tingkat": g.tingkat })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("create_gangguan_commit", e))?;
        Ok(id)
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

    pub async fn list_optimasi_rute(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT o.id, o.kode, o.komoditas_kode, COALESCE(k.nama, o.komoditas_kode) AS komoditas_nama,
                    o.periode, o.total_volume_ton::float8 AS total_volume_ton,
                    o.total_biaya, o.belum_terpenuhi_ton::float8 AS belum_terpenuhi_ton,
                    o.biaya_pembanding, o.dibuat_pada
               FROM optimasi_rute o
               LEFT JOIN komoditas k ON k.kode = o.komoditas_kode
              ORDER BY o.dibuat_pada DESC LIMIT 50",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_optimasi_rute", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "kode": r.get::<Option<String>, _>("kode"),
                    "komoditas_kode": r.get::<String, _>("komoditas_kode"),
                    "komoditas_nama": r.get::<String, _>("komoditas_nama"),
                    "periode": r.get::<Option<NaiveDate>, _>("periode").map(|d| d.to_string()),
                    "total_volume_ton": r.get::<Option<f64>, _>("total_volume_ton"),
                    "total_biaya": r.get::<Option<i64>, _>("total_biaya"),
                    "belum_terpenuhi_ton": r.get::<Option<f64>, _>("belum_terpenuhi_ton"),
                    "biaya_pembanding": r.get::<Option<i64>, _>("biaya_pembanding"),
                    "dibuat_pada": r.get::<DateTime<Utc>, _>("dibuat_pada"),
                })
            })
            .collect())
    }

    // ── 13: Cold Storage ────────────────────────────────────────────────────

    pub async fn get_cold_storage_detail(&self, id: Uuid) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT cs.id::text AS id, cs.kode, cs.nama, cs.kabupaten_kode,
                    COALESCE(k.nama, cs.kabupaten_kode) AS kabupaten_nama,
                    cs.lat, cs.lng, cs.kapasitas_ton,
                    cs.suhu_target_c, cs.suhu_aktual_c, cs.suhu_min_c, cs.suhu_maks_c,
                    cs.kelembapan_aktual_pct, cs.status::text AS status, cs.telemetri_pada
               FROM cold_storage cs
               LEFT JOIN kabupaten k ON k.kode = cs.kabupaten_kode
              WHERE cs.id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_cs_detail", e))?;
        let Some(r) = row else { return Ok(None) };

        let lots: Vec<Value> = sqlx::query(
            "SELECT s.id, s.kode, s.komoditas_kode, COALESCE(km.nama, s.komoditas_kode) AS komoditas_nama,
                    s.volume_ton, s.masuk_pada, s.kedaluwarsa_pada,
                    GREATEST(0, EXTRACT(DAY FROM (s.kedaluwarsa_pada - NOW()))::int) AS sisa_hari,
                    s.pemilik, s.risiko_food_loss, s.status
               FROM stok_cold_storage s
               LEFT JOIN komoditas km ON km.kode = s.komoditas_kode
              WHERE s.cold_storage_id = $1
              ORDER BY s.masuk_pada DESC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_cs_lots", e))?
        .into_iter()
        .map(|l| json!({
            "id": l.get::<i64, _>("id").to_string(),
            "kode": l.get::<Option<String>, _>("kode"),
            "cold_storage_id": id.to_string(),
            "cold_storage_nama": r.get::<String, _>("nama"),
            "komoditas_kode": l.get::<String, _>("komoditas_kode"),
            "komoditas_nama": l.get::<String, _>("komoditas_nama"),
            "volume_ton": l.get::<f64, _>("volume_ton"),
            "masuk_pada": l.get::<DateTime<Utc>, _>("masuk_pada"),
            "kedaluwarsa_pada": l.get::<DateTime<Utc>, _>("kedaluwarsa_pada"),
            "sisa_masa_simpan_hari": l.get::<i32, _>("sisa_hari"),
            "pemilik": l.get::<Option<String>, _>("pemilik"),
            "risiko_food_loss": l.get::<Option<f64>, _>("risiko_food_loss"),
            "status": l.get::<String, _>("status"),
        }))
        .collect();

        let telemetry: Vec<Value> = sqlx::query(
            "SELECT waktu, suhu_c, kelembapan_pct, sumber
               FROM (
                 SELECT waktu, suhu_c, kelembapan_pct, sumber
                   FROM telemetri_suhu WHERE fasilitas_id = $1
                  ORDER BY waktu DESC LIMIT 48
               ) recent
              ORDER BY waktu ASC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_cs_telemetri", e))?
        .into_iter()
        .map(|t| {
            let suhu: f64 = t.get("suhu_c");
            let s_min_check: Option<f64> = r.get("suhu_min_c");
            let s_maks_check: Option<f64> = r.get("suhu_maks_c");
            let out = match (s_min_check, s_maks_check) {
                (Some(mn), _) if suhu < mn => true,
                (_, Some(mx)) if suhu > mx => true,
                _ => false,
            };
            json!({
                "waktu": t.get::<DateTime<Utc>, _>("waktu"),
                "suhu_c": suhu,
                "kelembapan_pct": t.get::<Option<f64>, _>("kelembapan_pct"),
                "sumber": t.get::<Option<String>, _>("sumber"),
                "di_luar_rentang": out,
            })
        })
        .collect();

        let transaksi: Vec<Value> = sqlx::query(
            "SELECT ts.id::text AS id, ts.kode, ts.lot_id::text AS lot_id,
                    ts.lot_baru_id::text AS lot_baru_id, ts.jenis, ts.volume_ton,
                    COALESCE(km.nama, s.komoditas_kode) AS komoditas_nama,
                    ts.fasilitas_asal_id::text AS fasilitas_asal_id,
                    fa.kode AS fasilitas_asal_kode,
                    ts.fasilitas_tujuan_id::text AS fasilitas_tujuan_id,
                    ft.kode AS fasilitas_tujuan_kode,
                    p.nama AS oleh_nama, ts.waktu, ts.alasan
               FROM transaksi_stok ts
               JOIN stok_cold_storage s ON s.id = ts.lot_id
               LEFT JOIN komoditas km ON km.kode = s.komoditas_kode
               LEFT JOIN cold_storage fa ON fa.id = ts.fasilitas_asal_id
               LEFT JOIN cold_storage ft ON ft.id = ts.fasilitas_tujuan_id
               LEFT JOIN pengguna p ON p.id = ts.oleh_id
              WHERE ts.fasilitas_asal_id = $1 OR ts.fasilitas_tujuan_id = $1
              ORDER BY ts.waktu DESC
              LIMIT 50",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("get_cs_transaksi", e))?
        .into_iter()
        .map(|t| json!({
            "id": t.get::<String, _>("id"),
            "kode": t.get::<Option<String>, _>("kode"),
            "lot_id": t.get::<String, _>("lot_id"),
            "lot_baru_id": t.get::<Option<String>, _>("lot_baru_id"),
            "jenis": t.get::<String, _>("jenis"),
            "volume_ton": t.get::<f64, _>("volume_ton"),
            "komoditas_nama": t.get::<String, _>("komoditas_nama"),
            "fasilitas_asal_id": t.get::<Option<String>, _>("fasilitas_asal_id"),
            "fasilitas_asal_kode": t.get::<Option<String>, _>("fasilitas_asal_kode"),
            "fasilitas_tujuan_id": t.get::<Option<String>, _>("fasilitas_tujuan_id"),
            "fasilitas_tujuan_kode": t.get::<Option<String>, _>("fasilitas_tujuan_kode"),
            "oleh_nama": t.get::<Option<String>, _>("oleh_nama"),
            "waktu": t.get::<DateTime<Utc>, _>("waktu"),
            "alasan": t.get::<String, _>("alasan"),
        }))
        .collect();

        let kap = r.get::<i32, _>("kapasitas_ton");
        let suhu_aktual: Option<f64> = r.get("suhu_aktual_c");
        let s_min: Option<f64> = r.get("suhu_min_c");
        let s_maks: Option<f64> = r.get("suhu_maks_c");
        let alarm_suhu = match (suhu_aktual, s_min, s_maks) {
            (Some(t), Some(lo), Some(hi)) => t < lo || t > hi,
            _ => false,
        };
        let terisi_ton: f64 = lots
            .iter()
            .filter_map(|l| l.get("volume_ton").and_then(|v| v.as_f64()))
            .sum();
        let utilisasi_persen = if kap > 0 {
            ((terisi_ton / f64::from(kap)) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let fasilitas = json!({
            "id": r.get::<String, _>("id"),
            "kode": r.get::<Option<String>, _>("kode"),
            "nama": r.get::<String, _>("nama"),
            "kabupaten_kode": r.get::<String, _>("kabupaten_kode"),
            "kabupaten_nama": r.get::<String, _>("kabupaten_nama"),
            "lat": r.get::<Option<f64>, _>("lat"),
            "lng": r.get::<Option<f64>, _>("lng"),
            "kapasitas_ton": kap,
            "terisi_ton": terisi_ton,
            "utilisasi_persen": utilisasi_persen,
            "suhu_target_c": r.get::<Option<f64>, _>("suhu_target_c"),
            "suhu_aktual_c": suhu_aktual,
            "suhu_min_c": s_min,
            "suhu_maks_c": s_maks,
            "batas_min_c": s_min,
            "batas_maks_c": s_maks,
            "alarm_suhu": alarm_suhu,
            "kelembapan_aktual_pct": r.get::<Option<f64>, _>("kelembapan_aktual_pct"),
            "status": r.get::<String, _>("status"),
            "telemetri_pada": r.get::<Option<DateTime<Utc>>, _>("telemetri_pada"),
        });
        Ok(Some(json!({
            "fasilitas": fasilitas,
            "lot": lots.clone(),
            "lot_stok": lots.clone(),
            "stok": lots,
            "telemetri": telemetry.clone(),
            "telemetri_terbaru": telemetry,
            "transaksi": transaksi,
        })))
    }

    /// Efficient batch insert into partitioned `telemetri_suhu` (`000127`) using PostgreSQL `UNNEST`.
    pub async fn ingest_telemetri_batch(&self, items: &[TelemetriBatchItem]) -> Result<u64, KernelError> {
        if items.is_empty() {
            return Ok(0);
        }
        let ids: Vec<Uuid> = items.iter().map(|i| i.fasilitas_id).collect();
        let times: Vec<DateTime<Utc>> = items.iter().map(|i| i.waktu).collect();
        let temps: Vec<f64> = items.iter().map(|i| i.suhu_c).collect();
        let hums: Vec<Option<f64>> = items.iter().map(|i| i.kelembapan_pct).collect();
        let srcs: Vec<String> = items.iter().map(|i| i.sumber.clone()).collect();

        let done = sqlx::query(
            "INSERT INTO telemetri_suhu (fasilitas_id, waktu, suhu_c, kelembapan_pct, sumber)
             SELECT * FROM UNNEST($1::uuid[], $2::timestamptz[], $3::float8[], $4::float8[], $5::varchar[])
             ON CONFLICT DO NOTHING",
        )
        .bind(&ids)
        .bind(&times)
        .bind(&temps)
        .bind(&hums)
        .bind(&srcs)
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("ingest_telemetri_batch", e))?;
        if done.rows_affected() > 0 {
            for item in items {
                let _ = sqlx::query(
                    "UPDATE cold_storage
                        SET suhu_aktual_c = $2,
                            kelembapan_aktual_pct = COALESCE($3, kelembapan_aktual_pct),
                            telemetri_pada = $4
                      WHERE id = $1
                        AND (telemetri_pada IS NULL OR telemetri_pada <= $4)",
                )
                .bind(item.fasilitas_id)
                .bind(item.suhu_c)
                .bind(item.kelembapan_pct)
                .bind(item.waktu)
                .execute(&self.pool)
                .await;
            }
        }
        Ok(done.rows_affected())
    }

    /// Atomic stock transaction guarded by `SELECT ... FOR UPDATE` (prevents negative stock).
    pub async fn transaksi_stok_tx(
        &self,
        lot_id: i64,
        jenis: &str,
        volume_ton: f64,
        actor_id: Uuid,
        alasan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<f64, KernelError> {
        if volume_ton <= 0.0 || !volume_ton.is_finite() {
            return Err(KernelError::Validation("volume_ton harus lebih dari 0".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("tx_stok_begin", e))?;
        let row = sqlx::query("SELECT volume_ton, cold_storage_id FROM stok_cold_storage WHERE id = $1 FOR UPDATE")
            .bind(lot_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("tx_stok_lock", e))?;
        let Some(r) = row else {
            return Err(KernelError::NotFound("lot stok tidak ditemukan".into()));
        };
        let cur: f64 = r.get("volume_ton");
        let fas_id: Uuid = r.get("cold_storage_id");
        let is_out = matches!(jenis.to_ascii_uppercase().as_str(), "KELUAR" | "RUSAK" | "PINDAH_STOK");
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
            .map_err(|e| map_db("tx_stok_upd", e))?;
        let jenis_upper = jenis.to_ascii_uppercase();
        let (asal_id, tujuan_id) = match jenis_upper.as_str() {
            "MASUK" => (None, Some(fas_id)),
            _ => (Some(fas_id), None),
        };
        sqlx::query(
            "INSERT INTO transaksi_stok (lot_id, jenis, volume_ton, fasilitas_asal_id, fasilitas_tujuan_id, oleh_id, alasan, sumber)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'APLIKASI')",
        )
        .bind(lot_id)
        .bind(&jenis_upper)
        .bind(volume_ton)
        .bind(asal_id)
        .bind(tujuan_id)
        .bind(actor_id)
        .bind(alasan.unwrap_or(""))
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("tx_stok_insert", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: format!("STOK_{}", jenis.to_ascii_uppercase()),
            entitas: "stok_cold_storage".into(),
            entitas_id: lot_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "volume_ton": cur })),
            sesudah: Some(json!({ "volume_ton": next })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("tx_stok_commit", e))?;
        Ok(next)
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

    pub async fn resolve_cold_storage_id(&self, id_or_kode: &str) -> Result<Option<Uuid>, KernelError> {
        match Uuid::parse_str(id_or_kode) {
            Ok(uuid) => Ok(Some(uuid)),
            Err(_) => sqlx::query_scalar("SELECT id FROM cold_storage WHERE kode = $1 LIMIT 1")
                .bind(id_or_kode)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| map_db("resolve_cold_storage_id", e)),
        }
    }

    pub async fn list_intervensi_persetujuan(&self) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, intervensi_id::text AS intervensi_id, alur_kode, jenis, tahap_tujuan,
                    status, langkah_kini, diajukan_oleh::text AS diajukan_oleh, diajukan_pada,
                    selesai_pada, catatan
               FROM intervensi_persetujuan ORDER BY diajukan_pada DESC LIMIT 100",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_persetujuan", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id"),
                    "intervensi_id": r.get::<String, _>("intervensi_id"),
                    "alur_kode": r.get::<Option<String>, _>("alur_kode"),
                    "jenis": r.get::<String, _>("jenis"),
                    "tahap_tujuan": r.get::<Option<String>, _>("tahap_tujuan"),
                    "status": r.get::<String, _>("status"),
                    "langkah_kini": r.get::<i32, _>("langkah_kini"),
                    "diajukan_oleh": r.get::<Option<String>, _>("diajukan_oleh"),
                    "diajukan_pada": r.get::<DateTime<Utc>, _>("diajukan_pada"),
                    "selesai_pada": r.get::<Option<DateTime<Utc>>, _>("selesai_pada"),
                    "catatan": r.get::<Option<String>, _>("catatan"),
                })
            })
            .collect())
    }

    pub async fn list_intervensi_riwayat(&self, id: Uuid) -> Result<Vec<Value>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, aksi, dari, ke, oleh::text AS oleh, waktu, alasan
               FROM intervensi_riwayat WHERE intervensi_id = $1 ORDER BY waktu ASC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_intervensi_riwayat", e))?;
        Ok(rows
            .into_iter()
            .map(|r| {
                json!({
                    "id": r.get::<i64, _>("id").to_string(),
                    "aksi": r.get::<String, _>("aksi"),
                    "dari": r.get::<Option<String>, _>("dari"),
                    "ke": r.get::<Option<String>, _>("ke"),
                    "oleh_id": r.get::<Option<String>, _>("oleh"),
                    "oleh": r.get::<Option<String>, _>("oleh"),
                    "waktu": r.get::<DateTime<Utc>, _>("waktu"),
                    "alasan": r.get::<Option<String>, _>("alasan"),
                })
            })
            .collect())
    }

    /// Optimistic-locking stage transition (`versi` check -> `409 Conflict`).
    pub async fn move_intervensi_tahap_tx(
        &self,
        id: Uuid,
        tahap_tujuan: &str,
        expected_versi: Option<i32>,
        actor_id: Uuid,
        alasan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<i32, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("move_tahap_begin", e))?;
        let row = sqlx::query("SELECT tahap, versi FROM intervensi WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| map_db("move_tahap_lock", e))?;
        let Some(r) = row else {
            return Err(KernelError::NotFound("kartu intervensi tidak ditemukan".into()));
        };
        let dari: String = r.get("tahap");
        let cur_v: i32 = r.get("versi");
        if let Some(exp) = expected_versi
            && exp != cur_v
        {
            return Err(KernelError::Conflict(format!(
                "konflik versi intervensi (diharapkan {exp}, aktual {cur_v})"
            )));
        }
        let next_v = cur_v + 1;
        sqlx::query("UPDATE intervensi SET tahap = $2, versi = $3, tahap_sejak = NOW() WHERE id = $1")
            .bind(id)
            .bind(tahap_tujuan)
            .bind(next_v)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("move_tahap_upd", e))?;
        sqlx::query(
            "INSERT INTO intervensi_riwayat (intervensi_id, aksi, dari, ke, oleh, alasan)
             VALUES ($1, 'PINDAH_TAHAP', $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(&dari)
        .bind(tahap_tujuan)
        .bind(actor_id)
        .bind(alasan)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("move_tahap_riwayat", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "PINDAH_TAHAP_INTERVENSI".into(),
            entitas: "intervensi".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "tahap": dari, "versi": cur_v })),
            sesudah: Some(json!({ "tahap": tahap_tujuan, "versi": next_v })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("move_tahap_commit", e))?;
        Ok(next_v)
    }

    /// Approval decision with in-transaction SoD check (`diajukan_oleh != actor_id`).
    pub async fn decide_intervensi_persetujuan_tx(
        &self,
        pid: i64,
        approve: bool,
        actor_id: Uuid,
        catatan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("decide_int_begin", e))?;
        let row = sqlx::query(
            "SELECT intervensi_id, status, diajukan_oleh FROM intervensi_persetujuan WHERE id = $1 FOR UPDATE",
        )
        .bind(pid)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("decide_int_lock", e))?;
        let Some(r) = row else {
            return Err(KernelError::NotFound("pengajuan persetujuan tidak ditemukan".into()));
        };
        let status: String = r.get("status");
        let pengaju: Option<Uuid> = r.get("diajukan_oleh");
        let int_id: Uuid = r.get("intervensi_id");
        if status != "MENUNGGU" {
            return Err(KernelError::Conflict("pengajuan persetujuan sudah diproses".into()));
        }
        if pengaju == Some(actor_id) {
            tx.rollback().await.ok();
            let mut atx = self.pool.begin().await.map_err(|e| map_db("sod_int_begin", e))?;
            let event = AuditWriteEvent {
                aktor_id: Some(actor_id),
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "KEPUTUSAN_PERSETUJUAN_INTERVENSI".into(),
                entitas: "intervensi_persetujuan".into(),
                entitas_id: pid.to_string(),
                hasil: "DITOLAK".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: Some(json!({ "status": status })),
                sesudah: None,
                metadata: Some(json!({ "alasan_sod": "pengaju tidak boleh menyetujui sendiri" })),
            }
            .with_principal(principal);
            let _ = record_audit_tx(&mut atx, &event).await;
            let _ = atx.commit().await;
            return Err(KernelError::Forbidden(
                "pelanggaran SoD: pengaju tidak boleh menyetujui pengajuannya sendiri".into(),
            ));
        }
        let (next, aksi_riwayat) = if approve { ("DISETUJUI", "SETUJU") } else { ("DITOLAK", "TOLAK") };
        sqlx::query(
            "UPDATE intervensi_persetujuan SET status = $2, selesai_pada = NOW(), catatan = $3 WHERE id = $1",
        )
        .bind(pid)
        .bind(next)
        .bind(catatan)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("decide_int_upd", e))?;
        sqlx::query(
            "INSERT INTO intervensi_riwayat (intervensi_id, aksi, dari, ke, oleh, alasan)
             VALUES ($1, $2, 'MENUNGGU', $3, $4, $5)",
        )
        .bind(int_id)
        .bind(aksi_riwayat)
        .bind(next)
        .bind(actor_id)
        .bind(catatan)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("decide_int_riwayat", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "KEPUTUSAN_PERSETUJUAN_INTERVENSI".into(),
            entitas: "intervensi_persetujuan".into(),
            entitas_id: pid.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: Some(json!({ "status": status })),
            sesudah: Some(json!({ "status": next })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("decide_int_commit", e))?;
        Ok(())
    }

    // ── 15: Policy Brief ────────────────────────────────────────────────────

    pub async fn get_policy_brief_detail(&self, id: Uuid) -> Result<Option<Value>, KernelError> {
        let row = sqlx::query(
            "SELECT pb.id::text AS id, pb.kode, pb.periode, pb.judul, pb.status::text AS status,
                    pb.ringkasan, COALESCE(pb.halaman, 1) AS halaman,
                    u.nama AS disusun_oleh,
                    COALESCE(jsonb_array_length(pb.rekomendasi), 0)::int AS jumlah_rekomendasi,
                    pb.rekomendasi, pb.sumber_narasi, pb.model_llm, pb.konten, pb.snapshot_data,
                    pb.dibuat_pada, pb.diperbarui
               FROM policy_brief pb
               JOIN pengguna u ON u.id = pb.disusun_oleh_id
              WHERE pb.id = $1 LIMIT 1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_brief_detail", e))?;
        Ok(row.map(|r| {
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
                "kode": r.get::<Option<String>, _>("kode"),
                "periode": r.get::<String, _>("periode"),
                "judul": r.get::<String, _>("judul"),
                "status": r.get::<String, _>("status"),
                "ringkasan": r.get::<Option<String>, _>("ringkasan").unwrap_or_default(),
                "disusun_oleh": r.get::<String, _>("disusun_oleh"),
                "jumlah_rekomendasi": r.get::<i32, _>("jumlah_rekomendasi"),
                "rekomendasi": r.get::<Option<Value>, _>("rekomendasi"),
                "halaman": r.get::<i32, _>("halaman"),
                "sumber_narasi": sumber_narasi.unwrap_or_else(|| "TEMPLAT".into()),
                "label_draf": label_draf,
                "model_llm": r.get::<Option<String>, _>("model_llm"),
                "konten": r.get::<Option<Value>, _>("konten"),
                "snapshot_data": r.get::<Option<Value>, _>("snapshot_data"),
                "dibuat_pada": dibuat.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                "diperbarui": diperbarui.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            })
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn save_generated_brief_tx(
        &self,
        periode: &str,
        judul: &str,
        ringkasan: &str,
        sumber_narasi: &str,
        model_llm: &str,
        konten: Value,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<Uuid, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("save_brief_begin", e))?;
        let sumber_norm = if sumber_narasi.to_ascii_lowercase().contains("llm")
            || sumber_narasi.to_ascii_lowercase().contains("claude")
            || sumber_narasi.to_ascii_lowercase().contains("anthropic")
        {
            "LLM"
        } else {
            "TEMPLAT"
        };
        let kode = format!("PB-{periode}");
        let rekom = konten
            .get("rag_context")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO policy_brief
               (kode, periode, judul, status, ringkasan, rekomendasi, halaman, sumber_narasi, model_llm, konten, disusun_oleh_id, dibuat_pada, diperbarui)
             VALUES ($1, $2, $3, 'DRAF'::status_brief, $4, $5, 1, $6, $7, $8, $9, NOW(), NOW())
             ON CONFLICT (kode) DO UPDATE SET
               judul = EXCLUDED.judul,
               ringkasan = EXCLUDED.ringkasan,
               rekomendasi = EXCLUDED.rekomendasi,
               sumber_narasi = EXCLUDED.sumber_narasi,
               model_llm = EXCLUDED.model_llm,
               konten = EXCLUDED.konten,
               diperbarui = NOW()
             RETURNING id",
        )
        .bind(&kode)
        .bind(periode)
        .bind(judul)
        .bind(ringkasan)
        .bind(&rekom)
        .bind(sumber_norm)
        .bind(model_llm)
        .bind(&konten)
        .bind(actor_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("save_brief_insert", e))?;
        let next_versi: i32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(versi), 0) + 1 FROM policy_brief_versi WHERE brief_id = $1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(1);
        sqlx::query(
            "INSERT INTO policy_brief_versi (brief_id, versi, konten, oleh) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(next_versi)
        .bind(&konten)
        .bind(actor_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("save_brief_versi", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "GENERATE_POLICY_BRIEF".into(),
            entitas: "policy_brief".into(),
            entitas_id: id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "periode": periode, "sumber_narasi": sumber_narasi })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("save_brief_commit", e))?;
        Ok(id)
    }

    pub async fn bulk_brief_status_tx(
        &self,
        ids: &[Uuid],
        status: &str,
        actor_id: Uuid,
        principal: Option<&Principal>,
    ) -> Result<u64, KernelError> {
        let target = status.trim().to_ascii_uppercase();
        if !matches!(target.as_str(), "DRAF" | "TELAAH" | "DISETUJUI" | "DIDISTRIBUSIKAN") {
            return Err(KernelError::Validation("status policy brief tidak valid".into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_brief_begin", e))?;
        let done = sqlx::query(
            "UPDATE policy_brief SET status = $2::status_brief, diperbarui = NOW() WHERE id = ANY($1)",
        )
        .bind(ids)
        .bind(&target)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("bulk_brief_upd", e))?;
        let event = AuditWriteEvent {
            aktor_id: Some(actor_id),
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "BULK_POLICY_BRIEF".into(),
            entitas: "policy_brief".into(),
            entitas_id: format!("count:{}", done.rows_affected()),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "ids": ids, "status": target })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("bulk_brief_commit", e))?;
        Ok(done.rows_affected())
    }
}

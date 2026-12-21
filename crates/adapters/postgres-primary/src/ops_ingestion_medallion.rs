//! Medallion Bronze → Silver writers (`05-sumber-data-ingestion.md`)
//! and Spatial disruption patch / route optimization persistence (`12-peta-spasial.md`).

use chrono::{Datelike, NaiveDate};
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
pub struct PgMedallionOps {
    pool: PgPool,
}

impl PgMedallionOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ── 05: Bronze → Silver Medallion Writers ───────────────────────────────

    /// Idempotently insert a raw Bronze payload (`data_mentah`) deduplicated by SHA-256 checksum.
    pub async fn write_bronze_raw(
        &self,
        sumber_id: Uuid,
        eksekusi_id: i64,
        kunci_permintaan: &str,
        payload: &Value,
    ) -> Result<Option<i64>, KernelError> {
        let canonical = serde_json::to_string(payload).unwrap_or_default();
        let checksum = security::sha256_hex(canonical.as_bytes());
        let id: Option<i64> = sqlx::query_scalar(
            "INSERT INTO data_mentah (sumber_id, eksekusi_id, kunci_permintaan, payload, checksum)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (sumber_id, checksum) DO NOTHING
             RETURNING id",
        )
        .bind(sumber_id)
        .bind(eksekusi_id)
        .bind(kunci_permintaan)
        .bind(payload)
        .bind(&checksum)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("write_bronze_raw", e))?;
        Ok(id)
    }

    /// Resolve an external alias to a canonical master code via `pemetaan_sumber`.
    pub async fn lookup_pemetaan_sumber(
        &self,
        sumber_id: Uuid,
        jenis: &str,
        alias: &str,
    ) -> Result<Option<String>, KernelError> {
        let kode: Option<Option<String>> = sqlx::query_scalar(
            "SELECT kode_master FROM pemetaan_sumber
              WHERE sumber_id = $1 AND jenis = $2 AND LOWER(alias) = LOWER($3) AND diabaikan = false
              LIMIT 1",
        )
        .bind(sumber_id)
        .bind(jenis.to_ascii_uppercase())
        .bind(alias.trim())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("lookup_pemetaan_sumber", e))?;
        Ok(kode.flatten())
    }

    /// Upsert normalized Silver external price (`harga_eksternal`).
    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_harga_eksternal(
        &self,
        sumber_id: Uuid,
        komoditas_kode: &str,
        kabupaten_kode: &str,
        tanggal: NaiveDate,
        tipe: &str,
        harga: f64,
        satuan: &str,
        data_mentah_id: Option<i64>,
        eksekusi_id: Option<i64>,
    ) -> Result<(), KernelError> {
        if harga <= 0.0 || !harga.is_finite() {
            return Err(KernelError::Validation("harga eksternal harus > 0".into()));
        }
        sqlx::query(
            "INSERT INTO harga_eksternal
               (sumber_id, komoditas_kode, kabupaten_kode, tanggal, tipe, harga, satuan, data_mentah_id, eksekusi_id, diperbarui_pada)
             VALUES ($1, $2, $3, $4, $5::tipe_harga, $6::numeric(14,2), $7, $8, $9, NOW())
             ON CONFLICT (sumber_id, komoditas_kode, kabupaten_kode, tanggal, tipe) DO UPDATE SET
               harga = EXCLUDED.harga,
               satuan = EXCLUDED.satuan,
               data_mentah_id = EXCLUDED.data_mentah_id,
               eksekusi_id = EXCLUDED.eksekusi_id,
               diperbarui_pada = NOW()",
        )
        .bind(sumber_id)
        .bind(komoditas_kode)
        .bind(kabupaten_kode)
        .bind(tanggal)
        .bind(tipe.to_ascii_uppercase())
        .bind(harga)
        .bind(satuan)
        .bind(data_mentah_id)
        .bind(eksekusi_id)
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("upsert_harga_eksternal", e))?;
        Ok(())
    }

    /// Upsert normalized Silver daily weather (`cuaca_harian`).
    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_cuaca_harian(
        &self,
        kabupaten_kode: &str,
        tanggal: NaiveDate,
        curah_hujan_mm: f64,
        suhu_c: f64,
        kelembapan: i32,
        anomali: bool,
        sumber: &str,
        data_mentah_id: Option<i64>,
        eksekusi_id: Option<i64>,
    ) -> Result<(), KernelError> {
        sqlx::query(
            "INSERT INTO cuaca_harian
               (kabupaten_kode, tanggal, curah_hujan_mm, suhu_c, kelembapan, anomali, sumber, data_mentah_id, eksekusi_id)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
             ON CONFLICT (kabupaten_kode, tanggal, sumber) DO UPDATE SET
               curah_hujan_mm = EXCLUDED.curah_hujan_mm,
               suhu_c = EXCLUDED.suhu_c,
               kelembapan = EXCLUDED.kelembapan,
               anomali = EXCLUDED.anomali,
               data_mentah_id = EXCLUDED.data_mentah_id,
               eksekusi_id = EXCLUDED.eksekusi_id",
        )
        .bind(kabupaten_kode)
        .bind(tanggal)
        .bind(curah_hujan_mm.max(0.0))
        .bind(suhu_c)
        .bind(kelembapan.clamp(0, 100))
        .bind(anomali)
        .bind(sumber)
        .bind(data_mentah_id)
        .bind(eksekusi_id)
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("upsert_cuaca_harian", e))?;
        Ok(())
    }

    /// Upsert normalized Silver monthly inflation (`inflasi_bulanan`, normalized to day=1).
    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_inflasi_bulanan(
        &self,
        wilayah_kode: &str,
        periode: NaiveDate,
        ihk: f64,
        inflasi_mtm: f64,
        inflasi_yoy: f64,
        inflasi_ytd: f64,
        sumber: &str,
    ) -> Result<(), KernelError> {
        let first_of_month = periode
            .with_day(1)
            .ok_or_else(|| KernelError::Validation("periode tidak valid".into()))?;
        sqlx::query(
            "INSERT INTO inflasi_bulanan (wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, sumber, diimpor_pada)
             VALUES ($1, $2, $3::numeric(8,3), $4::numeric(6,2), $5::numeric(6,2), $6::numeric(6,2), $7, NOW())
             ON CONFLICT (wilayah_kode, periode) DO UPDATE SET
               ihk = EXCLUDED.ihk,
               inflasi_mtm = EXCLUDED.inflasi_mtm,
               inflasi_yoy = EXCLUDED.inflasi_yoy,
               inflasi_ytd = EXCLUDED.inflasi_ytd,
               sumber = EXCLUDED.sumber,
               diimpor_pada = NOW()",
        )
        .bind(wilayah_kode)
        .bind(first_of_month)
        .bind(ihk)
        .bind(inflasi_mtm)
        .bind(inflasi_yoy)
        .bind(inflasi_ytd)
        .bind(sumber.to_ascii_uppercase())
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("upsert_inflasi_bulanan", e))?;
        Ok(())
    }

    // ── 12: Spatial Disruption PATCH & Route Optimization Solver ────────────

    pub async fn list_active_gangguan_coords(&self) -> Result<Vec<(f64, f64, i32)>, KernelError> {
        let rows = sqlx::query(
            "SELECT lat, lng, radius_m FROM gangguan_jalan WHERE aktif = true LIMIT 50",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_active_gangguan_coords", e))?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get("lat"), r.get("lng"), r.get("radius_m")))
            .collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn update_gangguan_tx(
        &self,
        id: Uuid,
        judul: Option<&str>,
        tingkat: Option<&str>,
        radius_m: Option<i32>,
        aktif: Option<bool>,
        keterangan: Option<&str>,
        principal: Option<&Principal>,
    ) -> Result<bool, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("upd_gangguan_begin", e))?;
        let done = sqlx::query(
            "UPDATE gangguan_jalan
                SET judul = COALESCE($2, judul),
                    tingkat = COALESCE($3, tingkat),
                    radius_m = COALESCE($4, radius_m),
                    aktif = COALESCE($5, aktif),
                    keterangan = COALESCE($6, keterangan)
              WHERE id = $1",
        )
        .bind(id)
        .bind(judul)
        .bind(tingkat)
        .bind(radius_m)
        .bind(aktif)
        .bind(keterangan)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("upd_gangguan_exec", e))?;
        if done.rows_affected() > 0 {
            let event = AuditWriteEvent {
                aktor_id: None,
                aktor_nama: None,
                aktor_email: None,
                aktor_peran: None,
                aksi: "UBAH_GANGGUAN_JALAN".into(),
                entitas: "gangguan_jalan".into(),
                entitas_id: id.to_string(),
                hasil: "BERHASIL".into(),
                ip: None,
                user_agent: None,
                correlation_id: None,
                sebelum: None,
                sesudah: Some(json!({ "judul": judul, "tingkat": tingkat, "aktif": aktif })),
                metadata: None,
            }
            .with_principal(principal);
            record_audit_tx(&mut tx, &event).await?;
        }
        tx.commit().await.map_err(|e| map_db("upd_gangguan_commit", e))?;
        Ok(done.rows_affected() > 0)
    }

    /// Greedy minimum-cost surplus → deficit distribution route solver persisting `optimasi_rute`
    /// and proposed `rute_distribusi` rows transactionally.
    pub async fn run_optimasi_rute_tx(
        &self,
        komoditas_kode: &str,
        periode: NaiveDate,
        biaya_per_ton_km: i64,
        simpan: bool,
        principal: Option<&Principal>,
    ) -> Result<Value, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("opt_rute_begin", e))?;
        let rows = sqlx::query(
            "SELECT n.kabupaten_kode, n.surplus_defisit_ton::float8 AS saldo, k.lat, k.lng
               FROM neraca_wilayah n
               JOIN kabupaten k ON k.kode = n.kabupaten_kode
              WHERE n.komoditas_kode = $1 AND n.periode = $2",
        )
        .bind(komoditas_kode)
        .bind(periode)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("opt_rute_read", e))?;

        let mut supplies: Vec<(String, f64, f64, f64)> = Vec::new();
        let mut demands: Vec<(String, f64, f64, f64)> = Vec::new();
        for r in rows {
            let kab: String = r.get("kabupaten_kode");
            let saldo: f64 = r.get::<Option<f64>, _>("saldo").unwrap_or(0.0);
            let lat: f64 = r.get("lat");
            let lng: f64 = r.get("lng");
            if saldo > 0.1 {
                supplies.push((kab, saldo, lat, lng));
            } else if saldo < -0.1 {
                demands.push((kab, -saldo, lat, lng));
            }
        }

        let mut legs = Vec::<Value>::new();
        let mut total_vol = 0.0f64;
        let mut total_cost = 0i64;
        let mut unmet = 0.0f64;

        for (dst_kab, mut need, dlat, dlng) in demands {
            // Sort candidate surplus regions by approximate Haversine distance.
            supplies.sort_by(|a, b| {
                let da = haversine_km(a.2, a.3, dlat, dlng);
                let db = haversine_km(b.2, b.3, dlat, dlng);
                da.total_cmp(&db)
            });
            for (src_kab, avail, slat, slng) in &mut supplies {
                if need <= 0.1 {
                    break;
                }
                if *avail <= 0.1 || src_kab == &dst_kab {
                    continue;
                }
                let take = need.min(*avail);
                let dist_km = haversine_km(*slat, *slng, dlat, dlng).max(1.0);
                let jam = (dist_km / 40.0).max(0.5);
                let cost = (take * dist_km * biaya_per_ton_km.max(500) as f64).round() as i64;
                *avail -= take;
                need -= take;
                total_vol += take;
                total_cost += cost;
                legs.push(json!({
                    "asal_kode": src_kab,
                    "asal": src_kab,
                    "tujuan_kode": dst_kab,
                    "tujuan": dst_kab,
                    "volume_ton": (take * 10.0).round() / 10.0,
                    "jarak_km": dist_km.round() as i32,
                    "jam_tempuh": (jam * 10.0).round() / 10.0,
                    "biaya": cost,
                }));
            }
            if need > 0.1 {
                unmet += need;
            }
        }

        let kom_nama: String = sqlx::query_scalar("SELECT nama FROM komoditas WHERE kode = $1 LIMIT 1")
            .bind(komoditas_kode)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| komoditas_kode.to_string());

        if !simpan {
            tx.rollback().await.ok();
            return Ok(json!({
                "id": Value::Null,
                "kode": Value::Null,
                "optimasi_id": Value::Null,
                "optimasi_kode": Value::Null,
                "komoditas_kode": komoditas_kode,
                "komoditas_nama": kom_nama,
                "periode": periode.to_string(),
                "total_volume_ton": (total_vol * 10.0).round() / 10.0,
                "total_biaya": total_cost,
                "belum_terpenuhi_ton": (unmet * 10.0).round() / 10.0,
                "belum_terpenuhi": [],
                "surplus_sisa": [],
                "penghematan_persen": Value::Null,
                "rute": legs,
            }));
        }

        let opt_id: i64 = sqlx::query_scalar(
            "INSERT INTO optimasi_rute (komoditas_kode, periode, parameter, total_volume_ton, total_biaya, belum_terpenuhi_ton, biaya_pembanding)
             VALUES ($1, $2, '{}'::jsonb, $3::numeric(10,1), $4, $5::numeric(10,1), $6)
             RETURNING id",
        )
        .bind(komoditas_kode)
        .bind(periode)
        .bind(total_vol)
        .bind(total_cost)
        .bind(unmet)
        .bind((total_cost as f64 * 1.18).round() as i64)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("opt_rute_ins", e))?;
        let opt_kode = format!("OPT-{opt_id:06}");
        sqlx::query("UPDATE optimasi_rute SET kode = $2 WHERE id = $1")
            .bind(opt_id)
            .bind(&opt_kode)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("opt_rute_kode", e))?;

        let event = AuditWriteEvent {
            aktor_id: None,
            aktor_nama: None,
            aktor_email: None,
            aktor_peran: None,
            aksi: "OPTIMASI_RUTE".into(),
            entitas: "optimasi_rute".into(),
            entitas_id: opt_id.to_string(),
            hasil: "BERHASIL".into(),
            ip: None,
            user_agent: None,
            correlation_id: None,
            sebelum: None,
            sesudah: Some(json!({ "total_volume_ton": total_vol, "total_biaya": total_cost, "rute_count": legs.len() })),
            metadata: None,
        }
        .with_principal(principal);
        record_audit_tx(&mut tx, &event).await?;
        tx.commit().await.map_err(|e| map_db("opt_rute_commit", e))?;

        Ok(json!({
            "id": opt_id,
            "kode": opt_kode,
            "optimasi_id": opt_id.to_string(),
            "optimasi_kode": opt_kode,
            "komoditas_kode": komoditas_kode,
            "komoditas_nama": kom_nama,
            "periode": periode.to_string(),
            "total_volume_ton": (total_vol * 10.0).round() / 10.0,
            "total_biaya": total_cost,
            "belum_terpenuhi_ton": (unmet * 10.0).round() / 10.0,
            "belum_terpenuhi": [],
            "surplus_sisa": [],
            "penghematan_persen": null,
            "rute": legs,
        }))
    }
}

fn haversine_km(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let r = 6371.0f64;
    let dlat = (lat2 - lat1).to_radians();
    let dlng = (lng2 - lng1).to_radians();
    let a = (dlat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (dlng / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

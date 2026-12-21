//! Medallion Bronze → Silver writers (`05-sumber-data-ingestion.md`)
//! and Spatial disruption patch / route optimization persistence (`12-peta-spasial.md`).

use chrono::{Datelike, NaiveDate};
use kernel::KernelError;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;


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
}

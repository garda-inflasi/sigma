//! Reads behind `/v1/harga/hnt`: official national and provincial averages (`harga_rata_wilayah`), surveyed regency
//! prices (`harga_eksternal`), validated field prices (`entri_harga`), the newest live forecast (`ml_predictions`),
//! BPS inflation (`inflasi_bulanan`) and the DJPK budget ratios (`indikator_makro`). Read only; seed rows are left out.

use chrono::NaiveDate;
use kernel::KernelError;
use sqlx::PgPool;

use crate::ops_05_10::PgOps0510;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Region and window of the series. `kabupaten` empty means every regency of `provinsi`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaringHnt {
    pub provinsi: String,
    pub kabupaten: Option<String>,
    pub komoditas: Option<String>,
    pub dari: NaiveDate,
    pub sampai: NaiveDate,
}

/// Daily official average of one product: `wilayah_kode` `0000` is the weighted national price (HNT).
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct RataBaris {
    pub sumber: String,
    pub kode_produk: String,
    pub nama_produk: String,
    pub komoditas_kode: Option<String>,
    pub wilayah_kode: String,
    pub tanggal: NaiveDate,
    pub harga: f64,
    pub satuan: String,
}

/// Daily mean over the regencies in scope; `n` prices went into it. `sumber` is a `sumber_data.kode`, or `LAPANGAN`.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct HarianBaris {
    pub sumber: String,
    pub komoditas_kode: String,
    pub tanggal: NaiveDate,
    pub harga: f64,
    pub n: i64,
}

/// Forecast price of the newest live cycle, averaged over the regencies in scope. Codes are those of the cycle.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ProyeksiBaris {
    pub cycle_id: String,
    pub komoditas_kode: String,
    pub tanggal: NaiveDate,
    pub harga: f64,
    pub bawah: Option<f64>,
    pub atas: Option<f64>,
    pub n: i64,
}

#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct InflasiBaris {
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub inflasi_mtm: f64,
    pub inflasi_yoy: f64,
    pub sumber: String,
}

/// Newest value of one budget ratio in one region.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct FiskalBaris {
    pub kunci: String,
    pub nama: String,
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub nilai: f64,
    pub satuan: String,
}

#[derive(Debug, Clone)]
pub struct PgHntOps {
    pool: PgPool,
}

impl PgOps0510 {
    pub fn hnt(&self) -> PgHntOps {
        PgHntOps { pool: self.pool.clone() }
    }
}

impl PgHntOps {
    /// National and provincial averages, by product, region and day.
    pub async fn rata_wilayah(&self, s: &SaringHnt) -> Result<Vec<RataBaris>, KernelError> {
        sqlx::query_as(
            "SELECT sumber::text, kode_produk::text, nama_produk, komoditas_kode::text, wilayah_kode::text, tanggal,
                    harga::float8 AS harga, satuan::text
               FROM harga_rata_wilayah
              WHERE tanggal BETWEEN $1 AND $2 AND wilayah_kode IN ('0000', $3)
                AND ($4::text IS NULL OR komoditas_kode = $4)
              ORDER BY komoditas_kode NULLS LAST, kode_produk, sumber, wilayah_kode, tanggal",
        )
        .bind(s.dari)
        .bind(s.sampai)
        .bind(&s.provinsi)
        .bind(&s.komoditas)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("hnt_rata_wilayah", e))
    }

    /// Consumer prices per official source, and validated field prices as `LAPANGAN`.
    pub async fn harga_harian(&self, s: &SaringHnt) -> Result<Vec<HarianBaris>, KernelError> {
        sqlx::query_as(
            "SELECT d.kode::text AS sumber, h.komoditas_kode::text, h.tanggal, avg(h.harga)::float8 AS harga,
                    count(*) AS n
               FROM harga_eksternal h
               JOIN sumber_data d ON d.id = h.sumber_id
              WHERE h.tipe = 'KONSUMEN' AND h.tanggal BETWEEN $1 AND $2
                AND h.kabupaten_kode LIKE $3 || '%' AND ($4::text IS NULL OR h.kabupaten_kode = $4)
                AND ($5::text IS NULL OR h.komoditas_kode = $5)
                AND NOT EXISTS (SELECT 1 FROM eksekusi_sumber e WHERE e.id = h.eksekusi_id AND e.pemicu = 'DEMO')
              GROUP BY d.kode, h.komoditas_kode, h.tanggal
             UNION ALL
             SELECT 'LAPANGAN', e.komoditas_kode::text, (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date,
                    avg(e.harga)::float8, count(*)
               FROM entri_harga e
               JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.tipe = 'KONSUMEN' AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                AND e.dicatat_pada >= ($1::date::timestamp AT TIME ZONE 'Asia/Jakarta')
                AND e.dicatat_pada < (($2::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
                AND p.kabupaten_kode LIKE $3 || '%' AND ($4::text IS NULL OR p.kabupaten_kode = $4)
                AND ($5::text IS NULL OR e.komoditas_kode = $5)
              GROUP BY 2, 3
              ORDER BY 1, 2, 3",
        )
        .bind(s.dari)
        .bind(s.sampai)
        .bind(&s.provinsi)
        .bind(&s.kabupaten)
        .bind(&s.komoditas)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("hnt_harga_harian", e))
    }

    /// Forecasts of the newest live cycle; `kode_siklus` is the commodity code used inside the cycle.
    pub async fn proyeksi(&self, s: &SaringHnt, kode_siklus: Option<&str>) -> Result<Vec<ProyeksiBaris>, KernelError> {
        sqlx::query_as(
            "SELECT cycle_id::text, komoditas_kode::text, periode AS tanggal, avg(yhat) AS harga,
                    avg(yhat_lower) AS bawah, avg(yhat_upper) AS atas, count(*) AS n
               FROM ml_predictions
              WHERE cycle_id = (SELECT cycle_id FROM ml_predictions
                                 WHERE task_type = 'FORECAST' AND NOT is_synthetic AND run_origin = 'live'
                                 ORDER BY created_at DESC, id DESC LIMIT 1)
                AND task_type = 'FORECAST' AND NOT is_synthetic AND run_origin = 'live' AND yhat > 0
                AND kode_bps LIKE $1 || '%' AND ($2::text IS NULL OR kode_bps = $2)
                AND ($3::text IS NULL OR komoditas_kode = $3)
              GROUP BY cycle_id, komoditas_kode, periode
              ORDER BY komoditas_kode, periode",
        )
        .bind(&s.provinsi)
        .bind(&s.kabupaten)
        .bind(kode_siklus)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("hnt_proyeksi", e))
    }

    /// The last 13 published months of the nation, the province and the regency.
    pub async fn inflasi(&self, s: &SaringHnt) -> Result<Vec<InflasiBaris>, KernelError> {
        sqlx::query_as(
            "SELECT wilayah_kode::text, periode, inflasi_mtm::float8 AS inflasi_mtm,
                    inflasi_yoy::float8 AS inflasi_yoy, sumber::text
               FROM (SELECT i.*, row_number() OVER (PARTITION BY wilayah_kode ORDER BY periode DESC) AS urutan
                       FROM inflasi_bulanan i
                      WHERE sumber <> 'DEMO' AND periode <= $1
                        AND wilayah_kode IN ('0000', $2, COALESCE($3::text, $2))) x
              WHERE urutan <= 13
              ORDER BY wilayah_kode, periode",
        )
        .bind(s.sampai)
        .bind(&s.provinsi)
        .bind(&s.kabupaten)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("hnt_inflasi", e))
    }

    /// Newest budget ratios of the province and the regency.
    pub async fn fiskal(&self, s: &SaringHnt) -> Result<Vec<FiskalBaris>, KernelError> {
        sqlx::query_as(
            "SELECT DISTINCT ON (m.wilayah_kode, m.kunci) m.kunci::text, COALESCE(k.nama, m.indikator) AS nama,
                    m.wilayah_kode::text, m.periode, m.nilai, m.satuan
               FROM indikator_makro m
               LEFT JOIN katalog_indikator k ON k.sumber = m.sumber AND k.kunci = m.kunci
              WHERE m.sumber = 'DJPK' AND m.periode <= $1 AND m.wilayah_kode IN ($2, COALESCE($3::text, $2))
              ORDER BY m.wilayah_kode, m.kunci, m.periode DESC",
        )
        .bind(s.sampai)
        .bind(&s.provinsi)
        .bind(&s.kabupaten)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("hnt_fiskal", e))
    }

    /// `(kode, nama, satuan)` of the commodity master.
    pub async fn komoditas(&self) -> Result<Vec<(String, String, String)>, KernelError> {
        sqlx::query_as("SELECT kode::text, nama::text, satuan::text FROM komoditas ORDER BY kode")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("hnt_komoditas", e))
    }
}

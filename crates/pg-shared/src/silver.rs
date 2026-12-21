//! Silver publishing for `crawler`: official prices and daily weather written to the tables that the
//! application reads (`public.harga_eksternal`, `public.cuaca_harian`).
//!
//! The crawl itself stays the source of truth in Parquet. These upserts are idempotent on the natural key,
//! so publishing the same crawl twice changes nothing but `diperbarui_pada`. The views built on them are
//! recomputed by the worker job `dashboard_refresh`.

use chrono::NaiveDate;
use kernel::KernelError;
use sqlx::PgPool;

/// One official consumer price, already expressed in master codes.
#[derive(Debug, Clone, PartialEq)]
pub struct HargaEksternalRow {
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub tanggal: NaiveDate,
    pub harga: f64,
}

/// One complete weather day of one regency.
#[derive(Debug, Clone, PartialEq)]
pub struct CuacaHarianRow {
    pub kabupaten_kode: String,
    pub tanggal: NaiveDate,
    pub curah_hujan_mm: f64,
    pub suhu_c: f64,
    pub kelembapan: i32,
}

/// Daily rainfall from which a day counts as anomalous (BMKG "hujan lebat").
pub const AMBANG_CUACA_ANOMALI_MM: f64 = 50.0;

fn db(ctx: &str, e: sqlx::Error) -> KernelError {
    KernelError::Internal(format!("{ctx} gagal: {e}"))
}

/// Upsert official prices of `sumber_kode` (`sumber_data.kode`); returns how many rows were written.
///
/// Rows whose commodity or regency is not in the master tables are left out, never invented. The unit is
/// the master unit, because the published price is per that unit.
pub async fn upsert_harga_eksternal(
    pool: &PgPool,
    sumber_kode: &str,
    rows: &[HargaEksternalRow],
) -> Result<u64, KernelError> {
    let valid: Vec<&HargaEksternalRow> =
        rows.iter().filter(|r| r.harga.is_finite() && r.harga > 0.0).collect();
    if valid.is_empty() {
        return Ok(0);
    }
    let komoditas: Vec<&str> = valid.iter().map(|r| r.komoditas_kode.as_str()).collect();
    let kabupaten: Vec<&str> = valid.iter().map(|r| r.kabupaten_kode.as_str()).collect();
    let tanggal: Vec<NaiveDate> = valid.iter().map(|r| r.tanggal).collect();
    let harga: Vec<f64> = valid.iter().map(|r| r.harga).collect();
    let done = sqlx::query(
        "INSERT INTO public.harga_eksternal
                (sumber_id, komoditas_kode, kabupaten_kode, tanggal, tipe, harga, satuan, diperbarui_pada)
         SELECT DISTINCT ON (s.id, k.kode, kb.kode, x.tanggal)
                s.id, k.kode, kb.kode, x.tanggal, 'KONSUMEN'::public.tipe_harga,
                x.harga::numeric(14,2), k.satuan, NOW()
           FROM UNNEST($2::text[], $3::text[], $4::date[], $5::float8[])
                AS x(komoditas_kode, kabupaten_kode, tanggal, harga)
           JOIN public.sumber_data s ON s.kode = $1
           JOIN public.komoditas k ON k.kode = x.komoditas_kode
           JOIN public.kabupaten kb ON kb.kode = x.kabupaten_kode
         ON CONFLICT (sumber_id, komoditas_kode, kabupaten_kode, tanggal, tipe) DO UPDATE SET
                harga = EXCLUDED.harga, satuan = EXCLUDED.satuan, diperbarui_pada = NOW()",
    )
    .bind(sumber_kode)
    .bind(komoditas)
    .bind(kabupaten)
    .bind(tanggal)
    .bind(harga)
    .execute(pool)
    .await
    .map_err(|e| db("terbitkan harga_eksternal", e))?;
    Ok(done.rows_affected())
}

/// Upsert complete weather days of `sumber` (`BMKG`, `OPEN_METEO`); returns how many rows were written.
pub async fn upsert_cuaca_harian(
    pool: &PgPool,
    sumber: &str,
    rows: &[CuacaHarianRow],
) -> Result<u64, KernelError> {
    if rows.is_empty() {
        return Ok(0);
    }
    let kabupaten: Vec<&str> = rows.iter().map(|r| r.kabupaten_kode.as_str()).collect();
    let tanggal: Vec<NaiveDate> = rows.iter().map(|r| r.tanggal).collect();
    let hujan: Vec<f64> = rows.iter().map(|r| r.curah_hujan_mm.max(0.0)).collect();
    let suhu: Vec<f64> = rows.iter().map(|r| r.suhu_c).collect();
    let lembap: Vec<i32> = rows.iter().map(|r| r.kelembapan.clamp(0, 100)).collect();
    let done = sqlx::query(
        "INSERT INTO public.cuaca_harian
                (kabupaten_kode, tanggal, curah_hujan_mm, suhu_c, kelembapan, anomali, sumber)
         SELECT DISTINCT ON (kb.kode, x.tanggal)
                kb.kode, x.tanggal, x.hujan, x.suhu, x.lembap, x.hujan >= $7, $1
           FROM UNNEST($2::text[], $3::date[], $4::float8[], $5::float8[], $6::int4[])
                AS x(kabupaten_kode, tanggal, hujan, suhu, lembap)
           JOIN public.kabupaten kb ON kb.kode = x.kabupaten_kode
         ON CONFLICT (kabupaten_kode, tanggal, sumber) DO UPDATE SET
                curah_hujan_mm = EXCLUDED.curah_hujan_mm, suhu_c = EXCLUDED.suhu_c,
                kelembapan = EXCLUDED.kelembapan, anomali = EXCLUDED.anomali",
    )
    .bind(sumber)
    .bind(kabupaten)
    .bind(tanggal)
    .bind(hujan)
    .bind(suhu)
    .bind(lembap)
    .bind(AMBANG_CUACA_ANOMALI_MM)
    .execute(pool)
    .await
    .map_err(|e| db("terbitkan cuaca_harian", e))?;
    Ok(done.rows_affected())
}

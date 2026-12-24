//! Silver publishing for `crawler`: official prices, daily weather and monthly headline inflation written to the
//! tables that the application reads (`public.harga_eksternal`, `public.cuaca_harian`, `public.inflasi_bulanan`).
//!
//! The crawl itself stays the source of truth in Parquet. These upserts are idempotent on the natural key,
//! so publishing the same crawl twice changes nothing but `diperbarui_pada`. The views built on them are
//! recomputed by the worker job `dashboard_refresh`.

use std::collections::BTreeMap;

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

/// One month of official headline inflation (BPS) of the province (`11`) or one regency (`11xx`). The four figures
/// are columns that may not be empty, so a month is only a row when BPS published its index and monthly
/// rate; the other two rates are then published or computed from the index (`turunan`).
#[derive(Debug, Clone, PartialEq)]
pub struct InflasiBulananRow {
    pub wilayah_kode: String,
    /// First day of the month.
    pub periode: NaiveDate,
    pub ihk: f64,
    pub inflasi_mtm: f64,
    pub inflasi_yoy: f64,
    pub inflasi_ytd: f64,
    /// The annual or calendar-year rate was computed from the index, because BPS had not published it yet.
    pub turunan: bool,
}

impl InflasiBulananRow {
    /// Fits the columns (`NUMERIC(8,3)` index, `NUMERIC(6,2)` percentages) and is plausible.
    fn layak(&self) -> bool {
        let persen = |v: f64| v.is_finite() && (-50.0..=50.0).contains(&v);
        self.ihk.is_finite()
            && self.ihk > 0.0
            && self.ihk <= 1000.0
            && persen(self.inflasi_mtm)
            && persen(self.inflasi_yoy)
            && persen(self.inflasi_ytd)
    }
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

/// Published average price of one product in a province (`11`) or the nation (`0000`).
#[derive(Debug, Clone, PartialEq)]
pub struct HargaRataRow {
    pub kode_produk: String,
    pub nama_produk: String,
    /// Master code; `None` for a product the master does not have.
    pub komoditas_kode: Option<String>,
    pub wilayah_kode: String,
    pub tanggal: NaiveDate,
    pub harga: f64,
    pub satuan: String,
}

/// Upsert provincial and national average prices of `sumber`; returns how many rows were new or changed.
pub async fn upsert_harga_rata_wilayah(
    pool: &PgPool,
    sumber: &str,
    rows: &[HargaRataRow],
) -> Result<u64, KernelError> {
    let valid: Vec<&HargaRataRow> = rows.iter().filter(|r| r.harga.is_finite() && r.harga > 0.0).collect();
    let mut written = 0;
    for part in valid.chunks(5_000) {
        let produk: Vec<&str> = part.iter().map(|r| r.kode_produk.as_str()).collect();
        let nama: Vec<&str> = part.iter().map(|r| r.nama_produk.as_str()).collect();
        let komoditas: Vec<Option<&str>> = part.iter().map(|r| r.komoditas_kode.as_deref()).collect();
        let wilayah: Vec<&str> = part.iter().map(|r| r.wilayah_kode.as_str()).collect();
        let tanggal: Vec<NaiveDate> = part.iter().map(|r| r.tanggal).collect();
        let harga: Vec<f64> = part.iter().map(|r| r.harga).collect();
        let satuan: Vec<&str> = part.iter().map(|r| r.satuan.as_str()).collect();
        written += sqlx::query(
            "INSERT INTO public.harga_rata_wilayah AS h
                    (sumber, kode_produk, nama_produk, komoditas_kode, wilayah_kode, tanggal, harga, satuan)
             SELECT DISTINCT ON (x.produk, x.wilayah, x.tanggal)
                    $1, x.produk, x.nama, k.kode, x.wilayah, x.tanggal, x.harga::numeric(14,2), x.satuan
               FROM UNNEST($2::text[], $3::text[], $4::text[], $5::text[], $6::date[], $7::float8[], $8::text[])
                    WITH ORDINALITY AS x(produk, nama, komoditas, wilayah, tanggal, harga, satuan, urutan)
               LEFT JOIN public.komoditas k ON k.kode = x.komoditas
              ORDER BY x.produk, x.wilayah, x.tanggal, x.urutan DESC
             ON CONFLICT (sumber, kode_produk, wilayah_kode, tanggal) DO UPDATE SET
                    nama_produk = EXCLUDED.nama_produk, komoditas_kode = EXCLUDED.komoditas_kode,
                    harga = EXCLUDED.harga, satuan = EXCLUDED.satuan, diperbarui_pada = NOW()
              WHERE (h.nama_produk, h.komoditas_kode, h.harga, h.satuan)
                    IS DISTINCT FROM (EXCLUDED.nama_produk, EXCLUDED.komoditas_kode, EXCLUDED.harga, EXCLUDED.satuan)",
        )
        .bind(sumber)
        .bind(produk)
        .bind(nama)
        .bind(komoditas)
        .bind(wilayah)
        .bind(tanggal)
        .bind(harga)
        .bind(satuan)
        .execute(pool)
        .await
        .map_err(|e| db("terbitkan harga_rata_wilayah", e))?
        .rows_affected();
    }
    Ok(written)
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

/// Upsert monthly headline inflation of `sumber` (`BPS`); returns how many rows were written.
///
/// The natural key is `(wilayah_kode, periode)`: a published month replaces whatever row had that key, seed rows
/// (`DEMO`) included. Rows with a figure out of range are left out.
pub async fn upsert_inflasi_bulanan(
    pool: &PgPool,
    sumber: &str,
    rows: &[InflasiBulananRow],
) -> Result<u64, KernelError> {
    let valid: Vec<&InflasiBulananRow> = rows.iter().filter(|r| r.layak()).collect();
    if valid.is_empty() {
        return Ok(0);
    }
    let wilayah: Vec<&str> = valid.iter().map(|r| r.wilayah_kode.as_str()).collect();
    let periode: Vec<NaiveDate> = valid.iter().map(|r| r.periode).collect();
    let ihk: Vec<f64> = valid.iter().map(|r| r.ihk).collect();
    let mtm: Vec<f64> = valid.iter().map(|r| r.inflasi_mtm).collect();
    let yoy: Vec<f64> = valid.iter().map(|r| r.inflasi_yoy).collect();
    let ytd: Vec<f64> = valid.iter().map(|r| r.inflasi_ytd).collect();
    let done = sqlx::query(
        "INSERT INTO public.inflasi_bulanan
                (wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, turunan, sumber, diimpor_pada)
         SELECT DISTINCT ON (x.wilayah_kode, date_trunc('month', x.periode))
                x.wilayah_kode, date_trunc('month', x.periode)::date, x.ihk::numeric(8,3), x.mtm::numeric(6,2),
                x.yoy::numeric(6,2), x.ytd::numeric(6,2), x.turunan, $1, NOW()
           FROM UNNEST($2::text[], $3::date[], $4::float8[], $5::float8[], $6::float8[], $7::float8[],
                       $8::bool[])
                AS x(wilayah_kode, periode, ihk, mtm, yoy, ytd, turunan)
         ON CONFLICT (wilayah_kode, periode) DO UPDATE SET
                ihk = EXCLUDED.ihk, inflasi_mtm = EXCLUDED.inflasi_mtm, inflasi_yoy = EXCLUDED.inflasi_yoy,
                inflasi_ytd = EXCLUDED.inflasi_ytd, turunan = EXCLUDED.turunan, sumber = EXCLUDED.sumber, diimpor_pada = NOW()",
    )
    .bind(sumber)
    .bind(wilayah)
    .bind(periode)
    .bind(ihk)
    .bind(mtm)
    .bind(yoy)
    .bind(ytd)
    .bind(valid.iter().map(|r| r.turunan).collect::<Vec<_>>())
    .execute(pool)
    .await
    .map_err(|e| db("terbitkan inflasi_bulanan", e))?;
    Ok(done.rows_affected())
}

/// Stored headline figures of Aceh from `indikator_makro`: slot (0 CPI, 1 m-to-m, 2 y-on-y, 3 y-to-d, 4 CPI of the
/// 150-city series), region, month and value.
pub async fn stored_headline_figures(pool: &PgPool) -> Result<Vec<(i32, String, NaiveDate, f64)>, KernelError> {
    sqlx::query_as(
        "SELECT array_position(ARRAY['ihk', 'inflasi_mtm', 'inflasi_yoy', 'inflasi_ytd', 'ihk_150'], kunci::text) - 1,
                wilayah_kode::text, date_trunc('month', periode)::date, nilai
           FROM public.indikator_makro
          WHERE sumber = 'BPS' AND kunci IN ('ihk', 'inflasi_mtm', 'inflasi_yoy', 'inflasi_ytd', 'ihk_150')
            AND wilayah_kode LIKE '11%'",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| db("baca angka inflasi tersimpan", e))
}

/// Newest stored period per BPS indicator key.
pub async fn newest_bps_periods(pool: &PgPool) -> Result<BTreeMap<String, NaiveDate>, KernelError> {
    let rows: Vec<(String, NaiveDate)> = sqlx::query_as(
        "SELECT kunci::text, max(periode) FROM public.indikator_makro WHERE sumber = 'BPS' GROUP BY kunci",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| db("baca periode terakhir indikator BPS", e))?;
    Ok(rows.into_iter().collect())
}

/// Rows of `inflasi_bulanan` that are not seed data, per region and month.
pub async fn published_inflation(
    pool: &PgPool,
) -> Result<BTreeMap<(String, NaiveDate), InflasiBulananRow>, KernelError> {
    let rows: Vec<(String, NaiveDate, f64, f64, f64, f64, bool)> = sqlx::query_as(
        "SELECT wilayah_kode::text, periode, ihk::float8, inflasi_mtm::float8, inflasi_yoy::float8, inflasi_ytd::float8,
                turunan
           FROM public.inflasi_bulanan WHERE sumber <> 'DEMO'",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| db("baca inflasi_bulanan", e))?;
    Ok(rows
        .into_iter()
        .map(|(wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, turunan)| {
            let key = (wilayah_kode.clone(), periode);
            (key, InflasiBulananRow { wilayah_kode, periode, ihk, inflasi_mtm, inflasi_yoy, inflasi_ytd, turunan })
        })
        .collect())
}

/// Whether the inflation release of `month` (its first day) is stored for every one of `cities` and for the province.
pub async fn inflation_release_stored(pool: &PgPool, month: NaiveDate, cities: &[&str]) -> Result<bool, KernelError> {
    sqlx::query_scalar(
        "SELECT (SELECT count(DISTINCT wilayah_kode) FROM public.indikator_makro
                  WHERE sumber = 'BPS' AND kunci = 'inflasi_mtm_kota' AND periode = $1 AND wilayah_kode = ANY($2))
                = cardinality($2)
            AND EXISTS (SELECT 1 FROM public.inflasi_bulanan
                         WHERE wilayah_kode = '11' AND periode = $1 AND sumber = 'BPS')",
    )
    .bind(month)
    .bind(cities)
    .fetch_one(pool)
    .await
    .map_err(|e| db("cek rilis inflasi", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baris(ihk: f64, mtm: f64) -> InflasiBulananRow {
        InflasiBulananRow {
            wilayah_kode: "11".into(),
            periode: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap_or_default(),
            ihk,
            inflasi_mtm: mtm,
            inflasi_yoy: 2.1,
            inflasi_ytd: 1.9,
            turunan: false,
        }
    }

    #[test]
    fn inflation_out_of_range_or_not_a_number_is_not_published() {
        assert!(baris(108.52, 0.31).layak());
        assert!(baris(108.52, -0.4).layak());
        for salah in [
            baris(0.0, 0.3),
            baris(1_500.0, 0.3),
            baris(f64::NAN, 0.3),
            baris(108.5, 75.0),
            baris(108.5, f64::INFINITY),
        ] {
            assert!(!salah.layak(), "{salah:?}");
        }
    }
}

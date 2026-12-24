//! History of everything the pipeline ran: training runs (`ml_training_runs`) and crawls (`crawl_runs`) in one list.

use chrono::NaiveDate;
use kernel::KernelError;
use serde_json::Value;
use sqlx::PgPool;

/// Filters of the history; `None` and an empty list mean "all". Dates are WIB days, both included.
#[derive(Debug, Clone, Default)]
pub struct FilterRiwayat {
    pub jenis: Option<String>,
    pub status: Vec<String>,
    pub pemicu: Vec<String>,
    pub sumber: Option<String>,
    pub dari: Option<NaiveDate>,
    pub sampai: Option<NaiveDate>,
    pub cari: Option<String>,
}

/// Both logs with the same columns. A crawl that found nothing new counts as `DILEWATI`.
const GABUNGAN: &str = "SELECT 'LATIH' AS jenis, 'latih-' || id AS id, mulai, selesai, status::text AS status,
        pemicu::text AS pemicu, sumber::text AS sumber, dataset::text AS dataset, cycle_id::text AS cycle_id,
        harga_sampai AS data_sampai, jumlah_seri AS jumlah, pesan, ringkasan
   FROM ml_training_runs
 UNION ALL
 SELECT 'CRAWL', run_id, mulai, selesai,
        CASE status WHEN 'FRESH' THEN 'BERHASIL' WHEN 'ERROR' THEN 'GAGAL'
             WHEN 'SKIPPED' THEN 'DILEWATI' WHEN 'SKIPPED_DUPLICATE' THEN 'DILEWATI'
             WHEN 'STALE_CARRIED_FORWARD' THEN 'DILEWATI'
             ELSE CASE WHEN selesai IS NULL THEN 'BERJALAN' ELSE 'GAGAL' END END,
        pemicu, sumber, dataset, NULL, last_available_date, jumlah_baru, pesan, '{}'::jsonb
   FROM crawl_runs";

/// New rows per source of the whole crawl a row belongs to: all pieces of one crawl start at the same moment. Shows
/// from which source a difference between two environments comes.
const BARU_SIKLUS: &str = "CASE WHEN h.jenis = 'CRAWL' THEN (
        SELECT jsonb_object_agg(s.sumber, s.baru)
          FROM (SELECT sumber, sum(jumlah_baru) AS baru FROM crawl_runs c
                 WHERE c.mulai = h.mulai AND c.pemicu = h.pemicu GROUP BY sumber) s) END";

const SARING: &str = "($1::text IS NULL OR jenis = $1)
    AND (cardinality($2::text[]) = 0 OR status = ANY($2))
    AND (cardinality($3::text[]) = 0 OR pemicu = ANY($3))
    AND ($4::text IS NULL OR sumber = $4)
    AND ($5::date IS NULL OR COALESCE(selesai, mulai) >= $5::date::timestamp AT TIME ZONE 'Asia/Jakarta')
    AND ($6::date IS NULL OR COALESCE(selesai, mulai) < ($6::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
    AND ($7::text IS NULL OR strpos(lower(concat_ws(' ', sumber, dataset, cycle_id, pesan)), lower($7)) > 0)";

#[derive(Debug, Clone)]
pub struct PgRiwayatOps {
    pool: PgPool,
}

impl PgRiwayatOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// One page, newest first, and the number of all matching runs.
    pub async fn daftar(
        &self,
        f: &FilterRiwayat,
        page: i64,
        limit: i64,
    ) -> Result<(Vec<Value>, i64), KernelError> {
        let galat = |e: sqlx::Error| {
            tracing::error!(error = %e, "riwayat pipeline tidak terbaca");
            KernelError::Internal("riwayat pipeline tidak terbaca".into())
        };
        let hitung = format!("SELECT count(*) FROM ({GABUNGAN}) r WHERE {SARING}");
        let total: i64 = sqlx::query_scalar(&hitung)
            .bind(&f.jenis)
            .bind(&f.status)
            .bind(&f.pemicu)
            .bind(&f.sumber)
            .bind(f.dari)
            .bind(f.sampai)
            .bind(&f.cari)
            .fetch_one(&self.pool)
            .await
            .map_err(galat)?;
        let ambil = format!(
            "SELECT to_jsonb(t) FROM (
                 SELECT h.*, {BARU_SIKLUS} AS baris_baru_siklus
                   FROM (SELECT r.*, (EXTRACT(epoch FROM selesai - mulai) * 1000)::bigint AS durasi_ms
                           FROM ({GABUNGAN}) r WHERE {SARING}
                          ORDER BY COALESCE(selesai, mulai) DESC, id DESC LIMIT $8 OFFSET $9) h
                  ORDER BY COALESCE(selesai, mulai) DESC, id DESC) t"
        );
        let items = sqlx::query_scalar(&ambil)
            .bind(&f.jenis)
            .bind(&f.status)
            .bind(&f.pemicu)
            .bind(&f.sumber)
            .bind(f.dari)
            .bind(f.sampai)
            .bind(&f.cari)
            .bind(limit)
            .bind((page - 1) * limit)
            .fetch_all(&self.pool)
            .await
            .map_err(galat)?;
        Ok((items, total))
    }
}

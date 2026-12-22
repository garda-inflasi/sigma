//! Indicator catalogue (`public.katalog_indikator` with what `public.indikator_makro` holds of each key) and the facts
//! of `public.crawl_runs` per dataset, for `/v1/indikator`, `/v1/jadwal-data` and `/v1/dashboard/eksekutif/makro`.
//!
//! Read only; the crawler writes both indicator tables.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use kernel::KernelError;
use sqlx::PgPool;

use crate::ops_05_10::PgOps0510;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// One catalogue key with the extent of its observations and the two newest figures of its headline region (the
/// province `11` when it has one, otherwise its smallest region code).
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct IndikatorBaris {
    pub sumber: String,
    pub kunci: String,
    pub dataset: String,
    pub indikator: String,
    pub nama: String,
    pub kategori: String,
    pub satuan: String,
    pub frekuensi: String,
    pub domain_bps: Option<String>,
    pub var_id: Option<String>,
    pub turvar: Option<String>,
    pub judul_tabel: Option<String>,
    pub url_tabel: Option<String>,
    pub jumlah_observasi: i64,
    /// Region codes with at least one observation, ascending.
    pub cakupan_wilayah: Vec<String>,
    pub periode_awal: Option<NaiveDate>,
    pub periode_terakhir: Option<NaiveDate>,
    pub utama_kode: Option<String>,
    pub utama_periode: Option<NaiveDate>,
    pub utama_nilai: Option<f64>,
    pub utama_sebelumnya: Option<f64>,
}

/// What `crawl_runs` say about one `(sumber, dataset)`. The newest run is the newest scheduled or manual one; a
/// backfill only counts when there is nothing else. Seed runs of the ML shadow (`mlv2-shadow-seed`) are left out.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct FaktaRunDataset {
    pub sumber: String,
    pub dataset: String,
    pub jumlah_run: i64,
    pub jumlah_gagal: i64,
    pub tarik_terakhir: Option<DateTime<Utc>>,
    pub status_terakhir: Option<String>,
    pub pesan_terakhir: Option<String>,
    /// Newest `FRESH` or `SKIPPED_DUPLICATE` run.
    pub tarik_berhasil_terakhir: Option<DateTime<Utc>>,
    /// Message of the newest `FRESH` run.
    pub pesan_segar_terakhir: Option<String>,
    /// Newest data date a successful run vouched for.
    pub last_available_date: Option<NaiveDate>,
}

/// One observation of one key.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct ObservasiBaris {
    pub kunci: String,
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub nilai: f64,
}

/// One crawl run of a dataset, as the indicator detail lists it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct RunRingkas {
    pub run_id: String,
    pub mulai: DateTime<Utc>,
    pub status: String,
    pub jumlah_baru: i32,
    pub pesan: String,
}

#[derive(Debug, Clone)]
pub struct PgIndikatorOps {
    pool: PgPool,
}

impl PgOps0510 {
    pub fn indikator(&self) -> PgIndikatorOps {
        PgIndikatorOps::new(self.pool.clone())
    }
}

/// Order of the newest run: scheduled and manual runs before backfills, then newest first.
const URUTAN_RUN: &str = "pemicu = 'BACKFILL', mulai DESC, created_at DESC";

impl PgIndikatorOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Catalogue keys, optionally of one source and one key, by source then key.
    pub async fn daftar(&self, sumber: Option<&str>, kunci: Option<&str>) -> Result<Vec<IndikatorBaris>, KernelError> {
        sqlx::query_as::<_, IndikatorBaris>(
            "SELECT k.sumber::text, k.kunci::text, k.dataset::text, k.indikator::text, k.nama, k.kategori::text,
                    k.satuan, k.frekuensi::text, k.domain_bps::text, k.var_id::text, k.turvar::text, k.judul_tabel,
                    k.url_tabel,
                    s.jumlah AS jumlah_observasi,
                    COALESCE(s.wilayah, ARRAY[]::text[]) AS cakupan_wilayah,
                    s.periode_awal, s.periode_terakhir,
                    CASE WHEN s.jumlah > 0
                         THEN CASE WHEN '11' = ANY(s.wilayah) THEN '11' ELSE s.wilayah[1] END END AS utama_kode,
                    u.periode AS utama_periode, u.nilai AS utama_nilai, u.sebelumnya AS utama_sebelumnya
               FROM katalog_indikator k
               CROSS JOIN LATERAL (
                     SELECT count(*) AS jumlah,
                            array_agg(DISTINCT m.wilayah_kode::text ORDER BY m.wilayah_kode::text) AS wilayah,
                            min(m.periode) AS periode_awal, max(m.periode) AS periode_terakhir
                       FROM indikator_makro m
                      WHERE m.sumber = k.sumber AND m.kunci = k.kunci) s
               LEFT JOIN LATERAL (
                     SELECT (array_agg(x.periode ORDER BY x.periode DESC))[1] AS periode,
                            (array_agg(x.nilai ORDER BY x.periode DESC))[1] AS nilai,
                            (array_agg(x.nilai ORDER BY x.periode DESC))[2] AS sebelumnya
                       FROM (SELECT m.periode, m.nilai
                               FROM indikator_makro m
                              WHERE m.sumber = k.sumber AND m.kunci = k.kunci
                                AND m.wilayah_kode = CASE WHEN '11' = ANY(s.wilayah) THEN '11' ELSE s.wilayah[1] END
                              ORDER BY m.periode DESC
                              LIMIT 2) x
                     HAVING count(*) > 0) u ON TRUE
              WHERE ($1::text IS NULL OR k.sumber = $1) AND ($2::text IS NULL OR k.kunci = $2)
              ORDER BY k.sumber, k.kunci",
        )
        .bind(sumber)
        .bind(kunci)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("indikator_daftar", e))
    }

    /// Facts of every `(sumber, dataset)` that has a crawl run, by source then dataset.
    pub async fn fakta_run(&self) -> Result<Vec<FaktaRunDataset>, KernelError> {
        sqlx::query_as::<_, FaktaRunDataset>(&format!(
            "SELECT sumber::text, dataset::text,
                    count(*) AS jumlah_run,
                    count(*) FILTER (WHERE status = 'ERROR') AS jumlah_gagal,
                    (array_agg(COALESCE(selesai, mulai) ORDER BY {URUTAN_RUN}))[1] AS tarik_terakhir,
                    (array_agg(status::text ORDER BY {URUTAN_RUN}))[1] AS status_terakhir,
                    (array_agg(pesan ORDER BY {URUTAN_RUN}))[1] AS pesan_terakhir,
                    max(COALESCE(selesai, mulai)) FILTER (WHERE status IN ('FRESH', 'SKIPPED_DUPLICATE'))
                        AS tarik_berhasil_terakhir,
                    (array_agg(pesan ORDER BY mulai DESC, created_at DESC) FILTER (WHERE status = 'FRESH'))[1]
                        AS pesan_segar_terakhir,
                    max(last_available_date) FILTER (WHERE status IN ('FRESH', 'SKIPPED_DUPLICATE'))
                        AS last_available_date
               FROM crawl_runs
              WHERE crawler <> 'mlv2-shadow-seed'
              GROUP BY sumber, dataset
              ORDER BY sumber, dataset"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("indikator_fakta_run", e))
    }

    /// Observations of the given keys of `sumber`, by key, region and period; at most `maks` rows.
    pub async fn observasi(
        &self,
        sumber: &str,
        kunci: &[String],
        maks: i64,
    ) -> Result<Vec<ObservasiBaris>, KernelError> {
        if kunci.is_empty() {
            return Ok(Vec::new());
        }
        sqlx::query_as::<_, ObservasiBaris>(
            "SELECT kunci::text, wilayah_kode::text, periode, nilai
               FROM indikator_makro
              WHERE sumber = $1 AND kunci = ANY($2::text[])
              ORDER BY kunci, wilayah_kode, periode
              LIMIT $3",
        )
        .bind(sumber)
        .bind(kunci)
        .bind(maks.max(1))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("indikator_observasi", e))
    }

    /// Newest `limit` runs of one dataset, newest first.
    pub async fn riwayat_tarik(&self, sumber: &str, dataset: &str, limit: i64) -> Result<Vec<RunRingkas>, KernelError> {
        sqlx::query_as::<_, RunRingkas>(
            "SELECT run_id::text, mulai, status::text, jumlah_baru, pesan
               FROM crawl_runs
              WHERE sumber = $1 AND dataset = $2 AND crawler <> 'mlv2-shadow-seed'
              ORDER BY mulai DESC, created_at DESC
              LIMIT $3",
        )
        .bind(sumber)
        .bind(dataset)
        .bind(limit.max(1))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("indikator_riwayat_tarik", e))
    }

    /// Regency names of the master table by code, as titles (`Kota Banda Aceh`).
    pub async fn nama_kabupaten(&self) -> Result<BTreeMap<String, String>, KernelError> {
        let rows: Vec<(String, String)> = sqlx::query_as("SELECT kode::text, initcap(nama) FROM kabupaten")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("indikator_nama_kabupaten", e))?;
        Ok(rows.into_iter().collect())
    }
}

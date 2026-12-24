//! Crawl runs that stored a raw Parquet file (`public.crawl_runs.s3_prefix`), for the crawler dataset viewer.
//!
//! Read only. The object key of a run is always taken from here, never from a client.

use chrono::{DateTime, NaiveDate, Utc};
use kernel::KernelError;
use sqlx::PgPool;

use crate::ops_05_10::PgOps0510;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// One crawl run as the viewer shows it. `payload_sha256` is trimmed (the column is `CHAR(64)`).
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct RunDataset {
    pub run_id: String,
    pub sumber: String,
    pub dataset: String,
    pub status: String,
    pub pemicu: String,
    pub mulai: DateTime<Utc>,
    pub selesai: Option<DateTime<Utc>>,
    pub crawl_date: NaiveDate,
    pub last_available_date: Option<NaiveDate>,
    /// Period the run fetched: the range of a backfill piece, otherwise unknown start and newest data day.
    pub periode_dari: Option<NaiveDate>,
    pub periode_sampai: Option<NaiveDate>,
    pub jumlah_baru: i32,
    pub jumlah_diteruskan: i32,
    pub s3_prefix: String,
    pub payload_sha256: String,
    pub pesan: String,
}

/// Newest run with a file of one `(sumber, dataset)`, and how many such runs there are.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct GrupDataset {
    #[sqlx(flatten)]
    pub terbaru: RunDataset,
    pub jumlah_run: i64,
}

/// What is stored of one dataset for one year of data.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct CakupanTahun {
    pub tahun: i32,
    pub jumlah_run: i64,
    pub jumlah_baris: i64,
}

/// Which runs to list; `limit` and `offset` are already bounded by the caller.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaringRunDataset {
    pub sumber: Option<String>,
    pub dataset: Option<String>,
    /// Year of the data, not of the crawl; the runs are then listed by data period, newest first.
    pub tahun: Option<i32>,
    pub limit: i64,
    pub offset: i64,
}

/// Backfill pieces end with `:YYYYMMDD-YYYYMMDD`, some with a part number after it.
const PERIODE_SAMPAI: &str = "COALESCE(to_date(substring(run_id FROM ':[0-9]{8}-([0-9]{8})(?:-[0-9]+)?$'), 'YYYYMMDD'),
    last_available_date)";
const KOLOM: &str =
    "run_id, sumber, dataset, status, pemicu, mulai, selesai, crawl_date, last_available_date,
    to_date(substring(run_id FROM ':([0-9]{8})-[0-9]{8}(?:-[0-9]+)?$'), 'YYYYMMDD') AS periode_dari,
    COALESCE(to_date(substring(run_id FROM ':[0-9]{8}-([0-9]{8})(?:-[0-9]+)?$'), 'YYYYMMDD'),
             last_available_date) AS periode_sampai,
    jumlah_baru, jumlah_diteruskan, s3_prefix, btrim(payload_sha256::text) AS payload_sha256, pesan";
/// Runs that wrote a file; skipped, duplicate and failed runs record an empty prefix.
const BERARSIP: &str = "btrim(s3_prefix) <> ''";
const URUTAN: &str = "selesai DESC NULLS LAST, mulai DESC, run_id DESC";

#[derive(Debug, Clone)]
pub struct PgCrawlerDatasetOps {
    pool: PgPool,
}

impl PgOps0510 {
    pub fn crawler_dataset(&self) -> PgCrawlerDatasetOps {
        PgCrawlerDatasetOps::new(self.pool.clone())
    }
}

impl PgCrawlerDatasetOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Runs with a file, newest first, and how many match in total.
    pub async fn daftar_run(&self, saring: &SaringRunDataset) -> Result<(Vec<RunDataset>, i64), KernelError> {
        let syarat = format!(
            "{BERARSIP} AND ($1::text IS NULL OR sumber = $1) AND ($2::text IS NULL OR dataset = $2)
               AND ($3::int IS NULL OR EXTRACT(year FROM {PERIODE_SAMPAI}) = $3)"
        );
        let urutan = if saring.tahun.is_some() {
            format!("{PERIODE_SAMPAI} DESC, {URUTAN}")
        } else {
            URUTAN.to_string()
        };
        let total: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM crawl_runs WHERE {syarat}"))
            .bind(saring.sumber.as_deref())
            .bind(saring.dataset.as_deref())
            .bind(saring.tahun)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("crawler_dataset_total", e))?;
        let runs = sqlx::query_as::<_, RunDataset>(&format!(
            "SELECT {KOLOM} FROM crawl_runs WHERE {syarat} ORDER BY {urutan} LIMIT $4 OFFSET $5"
        ))
        .bind(saring.sumber.as_deref())
        .bind(saring.dataset.as_deref())
        .bind(saring.tahun)
        .bind(saring.limit.max(1))
        .bind(saring.offset.max(0))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("crawler_dataset_daftar", e))?;
        Ok((runs, total))
    }

    /// Stored rows and runs of one dataset per year of the data, newest year first.
    pub async fn cakupan(&self, sumber: &str, dataset: &str) -> Result<Vec<CakupanTahun>, KernelError> {
        sqlx::query_as::<_, CakupanTahun>(&format!(
            "SELECT EXTRACT(year FROM {PERIODE_SAMPAI})::int AS tahun, count(*) AS jumlah_run,
                    sum(jumlah_baru)::bigint AS jumlah_baris
               FROM crawl_runs
              WHERE {BERARSIP} AND sumber = $1 AND dataset = $2 AND {PERIODE_SAMPAI} IS NOT NULL
              GROUP BY 1 ORDER BY 1 DESC"
        ))
        .bind(sumber)
        .bind(dataset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("crawler_dataset_cakupan", e))
    }

    /// Every `(sumber, dataset)` with a file: its newest run and the number of runs, by source then dataset.
    pub async fn grup_dataset(&self, sumber: Option<&str>) -> Result<Vec<GrupDataset>, KernelError> {
        sqlx::query_as::<_, GrupDataset>(&format!(
            "SELECT DISTINCT ON (sumber, dataset) {KOLOM},
                    count(*) OVER (PARTITION BY sumber, dataset) AS jumlah_run
               FROM crawl_runs
              WHERE {BERARSIP} AND ($1::text IS NULL OR sumber = $1)
              ORDER BY sumber, dataset, {URUTAN}"
        ))
        .bind(sumber)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("crawler_dataset_grup", e))
    }

    /// One run, whether or not it stored a file.
    pub async fn run_by_id(&self, run_id: &str) -> Result<Option<RunDataset>, KernelError> {
        sqlx::query_as::<_, RunDataset>(&format!("SELECT {KOLOM} FROM crawl_runs WHERE run_id = $1"))
            .bind(run_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("crawler_dataset_run", e))
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;
    use crate::{PgConfig, connect_pool};

    const SUMBER: &str = "UJI_DATASET_VIEWER";

    async fn simpan(pool: &PgPool, run_id: &str, dataset: &str, jam_lalu: i64, prefix: &str, status: &str) {
        let mulai = Utc::now() - Duration::hours(jam_lalu);
        sqlx::query(
            "INSERT INTO crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status, jumlah_baru,
                                     s3_prefix, payload_sha256, pesan, pemicu)
             VALUES ($1, 'uji', $2, $3, $4, $5, $5 + interval '30 seconds', $6, 3, $7, $8, 'uji', 'MANUAL')",
        )
        .bind(run_id)
        .bind(SUMBER)
        .bind(dataset)
        .bind(mulai.date_naive())
        .bind(mulai)
        .bind(status)
        .bind(prefix)
        .bind(if prefix.is_empty() { "" } else { "ab12" })
        .execute(pool)
        .await
        .unwrap();
    }

    async fn bersihkan(pool: &PgPool) {
        sqlx::query("DELETE FROM crawl_runs WHERE sumber = $1")
            .bind(SUMBER)
            .execute(pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn lists_only_runs_with_a_file_newest_first_with_groups() {
        let Some(url) = std::env::var("TEST_DATABASE_URL").ok().filter(|u| !u.is_empty()) else {
            eprintln!("SKIP: TEST_DATABASE_URL not set");
            return;
        };
        let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
        bersihkan(&pool).await;
        simpan(&pool, "uji-dv:a:1", "harga", 30, "s3://b/raw/a1/", "FRESH").await;
        simpan(&pool, "uji-dv:a:2", "harga", 5, "s3://b/raw/a2/", "FRESH").await;
        simpan(&pool, "uji-dv:a:3", "harga", 1, "", "SKIPPED_DUPLICATE").await;
        simpan(
            &pool,
            "uji-dv:b:1",
            "cuaca",
            2,
            "s3://b/raw/b1/",
            "STALE_CARRIED_FORWARD",
        )
        .await;

        let ops = PgCrawlerDatasetOps::new(pool.clone());
        // Backfill pieces belong to the year they fetched, not to the day they ran.
        simpan(&pool, "uji-dv:c:BACKFILL:20240201-20240229", "riwayat", 9, "s3://b/raw/c1/", "FRESH").await;
        simpan(&pool, "uji-dv:c:BACKFILL:20240301-20240331-01", "riwayat", 10, "s3://b/raw/c2/", "FRESH").await;
        let tahun_2024 = SaringRunDataset {
            sumber: Some(SUMBER.into()),
            dataset: Some("riwayat".into()),
            tahun: Some(2024),
            limit: 10,
            offset: 0,
        };
        let (r2024, n2024) = ops.daftar_run(&tahun_2024).await.unwrap();
        let (_, n2025) = ops
            .daftar_run(&SaringRunDataset { tahun: Some(2025), ..tahun_2024.clone() })
            .await
            .unwrap();
        let cakupan = ops.cakupan(SUMBER, "riwayat").await.unwrap();
        sqlx::query("DELETE FROM crawl_runs WHERE sumber = $1 AND dataset = 'riwayat'")
            .bind(SUMBER)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!((n2024, n2025), (2, 0));
        assert_eq!(r2024[0].periode_dari, NaiveDate::from_ymd_opt(2024, 3, 1), "newest period first");
        assert_eq!(cakupan, [CakupanTahun { tahun: 2024, jumlah_run: 2, jumlah_baris: 6 }]);

        let saring = SaringRunDataset {
            sumber: Some(SUMBER.into()),
            dataset: None,
            tahun: None,
            limit: 10,
            offset: 0,
        };
        let (runs, total) = ops.daftar_run(&saring).await.unwrap();
        let grup = ops.grup_dataset(Some(SUMBER)).await.unwrap();
        let satu = ops.run_by_id("uji-dv:a:3").await.unwrap();
        let tidak_ada = ops.run_by_id("uji-dv:tidak-ada").await.unwrap();
        let (halaman2, _) = ops
            .daftar_run(&SaringRunDataset {
                dataset: Some("harga".into()),
                offset: 1,
                limit: 1,
                ..saring.clone()
            })
            .await
            .unwrap();
        bersihkan(&pool).await;

        assert_eq!(total, 3);
        assert_eq!(
            runs.iter().map(|r| r.run_id.as_str()).collect::<Vec<_>>(),
            ["uji-dv:b:1", "uji-dv:a:2", "uji-dv:a:1"]
        );
        assert_eq!(runs[1].payload_sha256, "ab12", "CHAR(64) padding is trimmed");
        assert_eq!(
            halaman2.iter().map(|r| r.run_id.as_str()).collect::<Vec<_>>(),
            ["uji-dv:a:1"]
        );
        let g: Vec<(&str, &str, i64)> = grup
            .iter()
            .map(|g| {
                (
                    g.terbaru.dataset.as_str(),
                    g.terbaru.run_id.as_str(),
                    g.jumlah_run,
                )
            })
            .collect();
        assert_eq!(g, [("cuaca", "uji-dv:b:1", 1), ("harga", "uji-dv:a:2", 2)]);
        let satu = satu.unwrap();
        assert_eq!(
            (satu.status.as_str(), satu.s3_prefix.as_str()),
            ("SKIPPED_DUPLICATE", "")
        );
        assert!(tidak_ada.is_none());
    }
}

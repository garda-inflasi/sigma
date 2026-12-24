//! Data source catalogue, its health and the medallion layers, read from the crawler's `public.crawl_runs`.
//!
//! `eksekusi_sumber` belongs to the connectors before the crawler; it only adds old rows to the run history.

use chrono::{DateTime, Duration, Utc};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_05_10::{PgOps0510, redact_config_json};

/// The crawler runs every source once a day, so two missed runs make a source late.
const TERLAMBAT_JAM: i64 = 48;
/// Largest difference (%) between field and official price that still counts as agreement.
const BATAS_SELISIH_PCT: f64 = 10.0;
/// Characters of a raw payload shown as a sample.
const CUPLIKAN: i32 = 2000;

fn map_db(op: &str, e: sqlx::Error) -> KernelError {
    KernelError::Internal(format!("{op}: {e}"))
}

/// Latest result per dataset of one source, counted.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RekapCrawl {
    pub total: i64,
    /// Fresh or identical to what is stored.
    pub segar: i64,
    /// Older data carried forward.
    pub diteruskan: i64,
    pub dilewati: i64,
    pub gagal: i64,
    pub terakhir: Option<DateTime<Utc>>,
    pub pesan_gagal: Option<String>,
    pub pesan_dilewati: Option<String>,
}

/// Status of a source and the reason to show with it.
pub fn nilai_sumber(tersimpan: &str, keterangan: &str, r: &RekapCrawl, kini: DateTime<Utc>) -> (String, String) {
    let tanpa_awalan = |p: &Option<String>| {
        let p = p.as_deref().unwrap_or_default();
        p.strip_prefix("DILEWATI: ").unwrap_or(p).to_string()
    };
    let (status, alasan) = if matches!(tersimpan, "DIJEDA" | "NONAKTIF") {
        (tersimpan, String::new())
    } else if r.total == 0 {
        ("BELUM_AKTIF", String::new())
    } else if r.dilewati == r.total {
        ("NONAKTIF", tanpa_awalan(&r.pesan_dilewati))
    } else if r.gagal > 0 {
        let semua = r.segar + r.diteruskan == 0;
        let pesan = tanpa_awalan(&r.pesan_gagal);
        (if semua { "GAGAL" } else { "TERTUNDA" }, format!("{} dari {} dataset gagal: {pesan}", r.gagal, r.total))
    } else if r.terakhir.is_none_or(|t| kini - t > Duration::hours(TERLAMBAT_JAM)) {
        ("TERTUNDA", "Crawl terakhir sudah lebih dari 2 hari".to_string())
    } else if r.segar == 0 {
        ("TERTUNDA", "Sumber belum menerbitkan data baru".to_string())
    } else if r.dilewati > 0 {
        ("SEHAT", format!("{} dari {} dataset dilewati: {}", r.dilewati, r.total, tanpa_awalan(&r.pesan_dilewati)))
    } else {
        ("SEHAT", String::new())
    };
    (status.to_string(), if keterangan.is_empty() { alasan } else { keterangan.to_string() })
}

/// A source as the run trigger needs it.
#[derive(Debug, Clone)]
pub struct SumberJalan {
    pub id: Uuid,
    pub kode: String,
    pub dijeda: bool,
    /// Crawler source codes; empty when there is no connector.
    pub sumber_crawl: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AksiSumber {
    Jeda,
    Lanjutkan,
}

/// Latest run per dataset. Datasets that a newer crawler version no longer has are left out after a week.
const AKHIR: &str = "WITH akhir AS (
    SELECT * FROM (
        SELECT DISTINCT ON (sumber, dataset) *, max(mulai) OVER (PARTITION BY sumber) AS mulai_sumber
          FROM crawl_runs ORDER BY sumber, dataset, mulai DESC, created_at DESC
    ) x WHERE mulai > mulai_sumber - interval '7 days'
)";

impl PgOps0510 {
    /// Every source, or only the one `rujukan` (id or code) names, as `SumberDataResponse`.
    async fn baca_sumber(&self, rujukan: Option<&str>) -> Result<Vec<Value>, KernelError> {
        let sql = format!(
            "{AKHIR}
             SELECT to_jsonb(k) AS katalog, s.konfigurasi, s.status::text AS status, s.keterangan,
                    c.total, c.segar, c.diteruskan, c.dilewati, c.gagal, c.terakhir, c.pesan_gagal, c.pesan_dilewati,
                    t.terakhir_telemetri
               FROM sumber_data s
               CROSS JOIN LATERAL (
                    SELECT count(*) AS total,
                           count(*) FILTER (WHERE a.status IN ('FRESH', 'SKIPPED_DUPLICATE')) AS segar,
                           count(*) FILTER (WHERE a.status = 'STALE_CARRIED_FORWARD') AS diteruskan,
                           count(*) FILTER (WHERE a.status = 'SKIPPED') AS dilewati,
                           count(*) FILTER (WHERE a.status = 'ERROR') AS gagal,
                           max(COALESCE(a.selesai, a.mulai)) AS terakhir,
                           (array_agg(a.pesan ORDER BY a.dataset) FILTER (WHERE a.status = 'ERROR'))[1] AS pesan_gagal,
                           (array_agg(a.pesan ORDER BY a.dataset) FILTER (WHERE a.status = 'SKIPPED'))[1] AS pesan_dilewati,
                           sum(a.jumlah_baru) AS baris_baru,
                           count(*) FILTER (WHERE a.status = 'SKIPPED_DUPLICATE') AS duplikat,
                           max(a.last_available_date) AS last_available_date
                      FROM akhir a WHERE a.sumber = ANY(s.sumber_crawl)
               ) c
               CROSS JOIN LATERAL (
                    SELECT round((100.0 * count(*) FILTER (WHERE r.status IN ('FRESH', 'SKIPPED_DUPLICATE'))
                                  / NULLIF(count(*) FILTER (WHERE r.status <> 'SKIPPED'), 0))::numeric, 1)::float8 AS sukses
                      FROM crawl_runs r
                     WHERE r.sumber = ANY(s.sumber_crawl) AND r.mulai >= now() - interval '7 days'
               ) m
               CROSS JOIN LATERAL (
                    -- Seed readings say nothing about whether the sensors are sending.
                    SELECT CASE WHEN s.kode = 'SRC-CS'
                                THEN (SELECT max(waktu) FROM telemetri_suhu WHERE sumber <> 'DEMO') END
                           AS terakhir_telemetri
               ) t
               CROSS JOIN LATERAL (
                    SELECT s.id::text AS id, s.kode, s.nama, s.penyedia, s.jenis::text AS jenis, s.cakupan, s.jadwal_cron,
                           m.sukses AS keberhasilan_7h, 0 AS latensi_ms, s.robots_txt_patuh, s.atribusi, s.url_dasar,
                           cardinality(s.sumber_crawl) > 0 AS bisa_dijalankan, s.sumber_crawl,
                           c.total AS dataset_total, c.segar AS dataset_segar, c.duplikat AS dataset_duplikat,
                           c.dilewati AS dataset_dilewati, c.gagal AS dataset_gagal,
                           COALESCE(c.baris_baru, 0) AS baris_baru, c.last_available_date
               ) k
              WHERE $1::text IS NULL OR s.id::text = lower($1) OR s.kode = $1
              ORDER BY s.kode"
        );
        let rows = sqlx::query(&sql)
            .bind(rujukan)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("baca_sumber", e))?;
        let kini = Utc::now();
        Ok(rows
            .into_iter()
            .map(|r| {
                let rekap = RekapCrawl {
                    total: r.get("total"),
                    segar: r.get("segar"),
                    diteruskan: r.get("diteruskan"),
                    dilewati: r.get("dilewati"),
                    gagal: r.get("gagal"),
                    terakhir: r.get("terakhir"),
                    pesan_gagal: r.get("pesan_gagal"),
                    pesan_dilewati: r.get("pesan_dilewati"),
                };
                let tersimpan: String = r.get("status");
                let telemetri: Option<DateTime<Utc>> = r.get("terakhir_telemetri");
                let (mut status, keterangan) =
                    nilai_sumber(&tersimpan, r.get::<&str, _>("keterangan"), &rekap, kini);
                if status == "BELUM_AKTIF" && let Some(t) = telemetri {
                    status = if kini - t > Duration::hours(1) { "TERTUNDA" } else { "SEHAT" }.into();
                }
                let mut katalog: Value = r.get("katalog");
                katalog["status"] = json!(status);
                katalog["keterangan"] = json!(keterangan);
                katalog["terakhir_jalan"] = json!(rekap.terakhir.or(telemetri));
                katalog["konfigurasi"] = redact_config_json(r.get("konfigurasi"));
                katalog
            })
            .collect())
    }

    pub async fn list_sumber(&self) -> Result<Vec<Value>, KernelError> {
        self.baca_sumber(None).await
    }

    /// One source with its datasets: last result, newest date and where the Parquet is.
    pub async fn get_sumber(&self, rujukan: &str) -> Result<Option<Value>, KernelError> {
        let Some(mut sumber) = self.baca_sumber(Some(rujukan)).await?.pop() else {
            return Ok(None);
        };
        let sql = format!(
            "{AKHIR}
             SELECT to_jsonb(t) FROM (
                SELECT a.sumber, a.dataset, a.status, a.mulai, a.selesai, a.jumlah_baru, a.jumlah_diteruskan,
                       a.last_available_date, a.pesan, p.jumlah_baru AS arsip_baris, p.selesai AS arsip_pada,
                       regexp_replace(p.s3_prefix, '^[a-z0-9]+://[^/]+/', '') AS arsip_lokasi
                  FROM akhir a
                  JOIN sumber_data s ON a.sumber = ANY(s.sumber_crawl)
                  LEFT JOIN LATERAL (
                       SELECT r.jumlah_baru, r.selesai, r.s3_prefix FROM crawl_runs r
                        WHERE r.sumber = a.sumber AND r.dataset = a.dataset AND r.s3_prefix <> ''
                        ORDER BY r.mulai DESC LIMIT 1
                  ) p ON TRUE
                 WHERE s.id::text = $1
                 ORDER BY array_position(ARRAY['ERROR', 'STALE_CARRIED_FORWARD', 'SKIPPED'], a.status::text), a.dataset
             ) t"
        );
        let dataset: Vec<Value> = sqlx::query_scalar(&sql)
            .bind(sumber["id"].as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("dataset_sumber", e))?;
        sumber["dataset"] = json!(dataset);
        Ok(Some(sumber))
    }

    pub async fn sumber_jalan(&self, rujukan: &str) -> Result<Option<SumberJalan>, KernelError> {
        let row = sqlx::query(
            "SELECT id, kode, status = 'DIJEDA' AS dijeda, sumber_crawl FROM sumber_data
              WHERE id::text = lower($1) OR kode = $1",
        )
        .bind(rujukan)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("sumber_jalan", e))?;
        Ok(row.map(|r| SumberJalan {
            id: r.get("id"),
            kode: r.get("kode"),
            dijeda: r.get("dijeda"),
            sumber_crawl: r.get("sumber_crawl"),
        }))
    }

    /// Runs of a source, newest first. All datasets of one crawl are one row (`EksekusiResponse`).
    pub async fn list_eksekusi_sumber(&self, id: Uuid, limit: i64) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "WITH s AS (SELECT id, status, sumber_crawl FROM sumber_data WHERE id = $1),
             jalan AS (
                SELECT min(c.run_id) AS id, c.pemicu, c.mulai, max(c.selesai) AS selesai,
                       count(*) AS dokumen, sum(c.jumlah_baru) AS baris_diambil,
                       count(*) FILTER (WHERE c.status = 'ERROR') AS gagal,
                       count(*) FILTER (WHERE c.status = 'SKIPPED') AS dilewati,
                       count(*) FILTER (WHERE c.status = 'SKIPPED_DUPLICATE') AS duplikat,
                       (array_agg(c.dataset || ': ' || c.pesan ORDER BY c.dataset) FILTER (WHERE c.status = 'ERROR'))[1:3]
                           AS galat,
                       (array_agg(c.pesan ORDER BY c.dataset) FILTER (WHERE c.status = 'SKIPPED'))[1] AS alasan
                  FROM crawl_runs c JOIN s ON c.sumber = ANY(s.sumber_crawl)
                 GROUP BY c.mulai, c.pemicu ORDER BY c.mulai DESC LIMIT $2
             ),
             hitung AS (
                SELECT j.id, h.jenis, h.kunci, sum(h.n) AS n
                  FROM jalan j JOIN crawl_runs c ON c.mulai = j.mulai AND c.pemicu = j.pemicu
                  JOIN s ON c.sumber = ANY(s.sumber_crawl)
                  CROSS JOIN LATERAL (
                       SELECT x.jenis, e.key AS kunci, e.value::bigint AS n
                         FROM (VALUES ('tak_terpetakan'), ('tidak_valid')) x(jenis)
                         CROSS JOIN LATERAL jsonb_each_text(COALESCE(c.rincian -> x.jenis, '{}')) e
                  ) h GROUP BY 1, 2, 3
             )
             SELECT to_jsonb(t) FROM (
                SELECT j.id, j.pemicu,
                       CASE WHEN j.gagal = j.dokumen - j.dilewati AND j.gagal > 0 THEN 'GAGAL'
                            WHEN j.gagal > 0 THEN 'SEBAGIAN'
                            WHEN j.dilewati = j.dokumen THEN 'DILEWATI' ELSE 'SUKSES' END AS status,
                       j.mulai, j.selesai, (extract(epoch FROM j.selesai - j.mulai) * 1000)::bigint AS durasi_ms,
                       NULL::int AS latensi_ms, j.dokumen, j.baris_diambil,
                       (SELECT COALESCE(sum(n), 0) FROM hitung h WHERE h.id = j.id) AS baris_ditolak,
                       array_to_string(j.galat, E'\\n') AS galat, j.duplikat, j.dilewati, j.alasan,
                       jsonb_build_object(
                         'tak_terpetakan', COALESCE((SELECT jsonb_object_agg(kunci, n) FROM hitung h
                                                      WHERE h.id = j.id AND h.jenis = 'tak_terpetakan'), '{}'),
                         'tidak_valid', COALESCE((SELECT jsonb_object_agg(kunci, n) FROM hitung h
                                                   WHERE h.id = j.id AND h.jenis = 'tidak_valid'), '{}')) AS ringkasan
                  FROM jalan j
                UNION ALL
                SELECT e.id::text, e.pemicu, e.status, e.mulai, e.selesai, e.durasi_ms, e.latensi_ms, e.dokumen,
                       e.baris_diambil, e.baris_ditolak, e.galat, 0, 0, NULL, e.ringkasan
                  FROM eksekusi_sumber e JOIN s ON s.id = e.sumber_id
                 WHERE s.status <> 'NONAKTIF' AND e.status <> 'BERJALAN'
                 ORDER BY mulai DESC LIMIT $2
             ) t",
        )
        .bind(id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_eksekusi_sumber", e))
    }

    /// Newest raw payloads kept in PostgreSQL. The crawler keeps its raw data as Parquet instead.
    pub async fn list_sampel_sumber(&self, id: Uuid, limit: i64) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(t) FROM (
                SELECT id::text AS id, kunci_permintaan, diambil_pada, length(payload::text) AS ukuran,
                       left(payload::text, $3) AS cuplikan
                  FROM data_mentah WHERE sumber_id = $1 ORDER BY diambil_pada DESC, id DESC LIMIT $2
             ) t",
        )
        .bind(id)
        .bind(limit)
        .bind(CUPLIKAN)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_sampel_sumber", e))
    }

    /// Rows per layer, quality of the last week and the state of the Parquet archive (`PipelineResponse`).
    ///
    /// Rows of the seeded example runs are left out, so `demo` is always false and nothing has to be hidden in
    /// production mode.
    pub async fn pipeline_sumber(&self) -> Result<Value, KernelError> {
        // Gold rows are matched with a join: `IN (SELECT ...)` turns quadratic once silver outgrows `work_mem`.
        let mut data: Value = sqlx::query_scalar(
            "WITH arsip AS (
                SELECT DISTINCT ON (sumber, dataset) jumlah_baru, selesai FROM crawl_runs
                 WHERE s3_prefix <> '' ORDER BY sumber, dataset, mulai DESC, created_at DESC
             ),
             minggu AS (
                SELECT *, COALESCE((SELECT sum(value::bigint) FROM jsonb_each_text(COALESCE(rincian -> 'tidak_valid', '{}'))), 0)
                              AS tidak_valid,
                       COALESCE((SELECT sum(value::bigint) FROM jsonb_each_text(COALESCE(rincian -> 'tak_terpetakan', '{}'))), 0)
                              AS tak_terpetakan,
                       COALESCE((rincian ->> 'silver')::bigint, 0) AS silver
                  FROM crawl_runs WHERE mulai >= now() - interval '7 days' AND sumber <> 'LAPANGAN'
             ),
             contoh AS (SELECT id FROM eksekusi_sumber WHERE pemicu = 'DEMO'),
             eksternal AS (
                SELECT komoditas_kode, kabupaten_kode, tanggal FROM harga_eksternal
                 WHERE eksekusi_id IS NULL OR eksekusi_id NOT IN (SELECT id FROM contoh)
             ),
             silang AS (
                SELECT count(*) AS pasangan, count(*) FILTER (WHERE abs(selisih_pct) <= $1) AS sepakat FROM gold_harga_harian
                 WHERE selisih_pct IS NOT NULL AND tanggal >= (now() AT TIME ZONE 'Asia/Jakarta')::date - 14
             )
             SELECT jsonb_build_object(
                'bronze', (SELECT COALESCE(sum(jumlah_baru), 0) FROM arsip),
                'silver', (SELECT count(*) FROM eksternal)
                          + (SELECT count(*) FROM cuaca_harian
                              WHERE eksekusi_id IS NULL OR eksekusi_id NOT IN (SELECT id FROM contoh))
                          + (SELECT count(*) FROM inflasi_bulanan WHERE sumber = 'BPS')
                          + (SELECT count(*) FROM andil_inflasi WHERE sumber = 'BPS'),
                'gold', (SELECT count(*) FROM gold_harga_harian g
                          LEFT JOIN (SELECT DISTINCT komoditas_kode, kabupaten_kode, tanggal FROM eksternal) e
                               USING (komoditas_kode, kabupaten_kode, tanggal)
                          WHERE g.harga_lapangan IS NOT NULL OR e.tanggal IS NOT NULL),
                'demo', false,
                'mutu', jsonb_build_object(
                    'kelengkapan', (SELECT round(100.0 * sum(jumlah_baru)
                                                 / NULLIF(sum(jumlah_baru) + sum(tidak_valid), 0), 1)
                                      FROM minggu WHERE status = 'FRESH' AND rincian <> '{}'),
                    'konsistensi', (SELECT round(100.0 * sum(silver) / NULLIF(sum(silver) + sum(tak_terpetakan), 0), 1)
                                      FROM minggu),
                    'akurasi', (SELECT round(100.0 * sepakat / NULLIF(pasangan, 0), 1) FROM silang)),
                'crawl_7h', (SELECT jsonb_build_object(
                    'segar', count(*) FILTER (WHERE status = 'FRESH'),
                    'duplikat', count(*) FILTER (WHERE status = 'SKIPPED_DUPLICATE'),
                    'diteruskan', count(*) FILTER (WHERE status = 'STALE_CARRIED_FORWARD'),
                    'dilewati', count(*) FILTER (WHERE status = 'SKIPPED'),
                    'gagal', count(*) FILTER (WHERE status = 'ERROR'),
                    'baris_baru', COALESCE(sum(jumlah_baru), 0)) FROM minggu),
                'arsip', (SELECT jsonb_build_object('dataset', count(*), 'terakhir', max(selesai)) FROM arsip),
                'last_available_date', (SELECT max(last_available_date) FROM minggu))",
        )
        .bind(BATAS_SELISIH_PCT)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("pipeline_sumber", e))?;

        let batas = Utc::now() - Duration::hours(TERLAMBAT_JAM);
        let (mut dinilai, mut tepat) = (0u32, 0u32);
        for s in self.baca_sumber(None).await? {
            if s["bisa_dijalankan"] != json!(true) || matches!(s["status"].as_str(), Some("DIJEDA" | "NONAKTIF")) {
                continue;
            }
            dinilai += 1;
            let segar = s["dataset_segar"].as_i64().unwrap_or(0) > 0;
            let terakhir = s["terakhir_jalan"].as_str().and_then(|t| t.parse::<DateTime<Utc>>().ok());
            tepat += u32::from(segar && terakhir.is_some_and(|t| t >= batas));
        }
        let pct = (dinilai > 0).then(|| (1000.0 * f64::from(tepat) / f64::from(dinilai)).round() / 10.0);
        data["mutu"]["ketepatan_waktu"] = json!(pct);
        Ok(data)
    }

    /// Pause or resume sources by id or code; the crawler skips paused ones. Returns `(berhasil, gagal)`.
    pub async fn bulk_sumber_tx(
        &self,
        rujukan: &[String],
        aksi: AksiSumber,
        aktor: Uuid,
        principal: Option<&Principal>,
    ) -> Result<(usize, usize), KernelError> {
        let (sql, nama) = match aksi {
            AksiSumber::Jeda => (
                "UPDATE sumber_data SET status = 'DIJEDA'
                  WHERE (id::text = ANY($1) OR kode = ANY($1)) AND status NOT IN ('DIJEDA', 'NONAKTIF') RETURNING kode",
                "BULK_jeda",
            ),
            AksiSumber::Lanjutkan => (
                "UPDATE sumber_data SET status = 'BELUM_AKTIF'
                  WHERE (id::text = ANY($1) OR kode = ANY($1)) AND status = 'DIJEDA' RETURNING kode",
                "BULK_lanjutkan",
            ),
        };
        let mut diminta: Vec<String> = rujukan.iter().map(|r| r.trim().to_string()).collect();
        for r in &mut diminta {
            if let Ok(id) = Uuid::parse_str(r) {
                *r = id.to_string();
            }
        }
        diminta.sort();
        diminta.dedup();
        let mut tx = self.pool.begin().await.map_err(|e| map_db("bulk_sumber", e))?;
        let berubah: Vec<String> = sqlx::query_scalar(sql)
            .bind(&diminta)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| map_db("bulk_sumber", e))?;
        let mut ev = AuditWriteEvent::baru(Some(aktor), nama, "sumber_data", format!("{} sumber", berubah.len()));
        ev.metadata = Some(json!({ "diminta": diminta, "berubah": berubah }));
        record_audit_tx(&mut tx, &ev.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("bulk_sumber", e))?;
        Ok((berubah.len(), diminta.len().saturating_sub(berubah.len())))
    }

    /// Audit entry of a manual run, also when the crawler refused it (`galat`).
    pub async fn catat_jalankan_sumber(
        &self,
        s: &SumberJalan,
        galat: Option<&str>,
        aktor: Uuid,
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let mut ev = AuditWriteEvent::baru(Some(aktor), "JALANKAN_SUMBER", "sumber_data", s.id.to_string());
        if galat.is_some() {
            ev.hasil = "DITOLAK".into();
        }
        ev.metadata = Some(json!({ "kode": s.kode, "sumber_crawl": s.sumber_crawl, "alasan": galat }));
        let mut tx = self.pool.begin().await.map_err(|e| map_db("jalankan_sumber", e))?;
        record_audit_tx(&mut tx, &ev.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("jalankan_sumber", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nilai(r: &RekapCrawl) -> (String, String) {
        nilai_sumber("BELUM_AKTIF", "", r, Utc::now())
    }

    #[test]
    fn status_follows_the_last_crawl() {
        let kini = Some(Utc::now());
        let sehat = RekapCrawl { total: 2, segar: 2, terakhir: kini, ..Default::default() };
        assert_eq!(nilai(&sehat), ("SEHAT".into(), String::new()));
        assert_eq!(nilai(&RekapCrawl::default()).0, "BELUM_AKTIF");

        let sebagian = RekapCrawl { segar: 1, gagal: 1, pesan_gagal: Some("HTTP 503".into()), ..sehat.clone() };
        assert_eq!(nilai(&sebagian), ("TERTUNDA".into(), "1 dari 2 dataset gagal: HTTP 503".into()));
        let gagal = RekapCrawl { segar: 0, gagal: 2, ..sebagian };
        assert_eq!(nilai(&gagal).0, "GAGAL");

        let lama = RekapCrawl { terakhir: Some(Utc::now() - Duration::hours(49)), ..sehat };
        assert_eq!(nilai(&lama).0, "TERTUNDA");
    }

    #[test]
    fn a_source_without_its_key_is_not_a_failure() {
        let r = RekapCrawl {
            total: 1,
            dilewati: 1,
            terakhir: Some(Utc::now()),
            pesan_dilewati: Some("DILEWATI: BPS_API_KEY belum diisi".into()),
            ..Default::default()
        };
        assert_eq!(nilai(&r), ("NONAKTIF".into(), "BPS_API_KEY belum diisi".into()));
        let opsional = nilai_sumber("NONAKTIF", "Dilewati (opsional)", &RekapCrawl::default(), Utc::now());
        assert_eq!(opsional, ("NONAKTIF".into(), "Dilewati (opsional)".into()));
        assert_eq!(nilai_sumber("DIJEDA", "", &r, Utc::now()).0, "DIJEDA");
    }
}

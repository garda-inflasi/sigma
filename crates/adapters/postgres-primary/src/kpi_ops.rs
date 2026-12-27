//! KPI values: the history of one indicator, and the monthly calculation the worker repeats.

use chrono::{DateTime, Datelike, Duration, FixedOffset, Months, NaiveDate, Utc};
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::g1::{KpiIndikatorRow, KpiNilaiRow, PgG1Repo};

/// Values closer than this are the same measurement, so no new version is stored.
const EPSILON: f64 = 5e-5;
/// Months a new indicator of official data is computed back.
const BULAN_RIWAYAT: u32 = 36;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Query of one measurement over [$1, $2), as known at $3. It yields NULL when there is nothing to measure.
fn penghitung(sumber: &str) -> Option<&'static str> {
    Some(match sumber {
        "produsen_terverifikasi" => "
         SELECT 100.0 * COUNT(DISTINCT kode_pedagang) FILTER (WHERE status IN ('DIVALIDASI', 'DIPUBLIKASI'))
                / NULLIF(COUNT(DISTINCT kode_pedagang), 0) AS nilai
           FROM entri_harga
          WHERE tipe = 'PRODUSEN' AND kode_pedagang IS NOT NULL AND status <> 'KONFLIK'
            AND dicatat_pada >= $1::timestamptz AND dicatat_pada < $2::timestamptz",
        "ketepatan_data" => "
         SELECT 100.0 * COUNT(*) FILTER (WHERE status IN ('DIVALIDASI', 'DIPUBLIKASI'))
                / NULLIF(COUNT(*) FILTER (WHERE status IN ('DIVALIDASI', 'DIPUBLIKASI', 'DITOLAK')), 0) AS nilai
           FROM entri_harga
          WHERE dicatat_pada >= $1::timestamptz AND dicatat_pada < $2::timestamptz",
        "kelengkapan_harian" => "
         WITH hari AS (
             SELECT d::date AS tgl
               FROM generate_series(
                    ($1::timestamptz AT TIME ZONE 'Asia/Jakarta')::date,
                    LEAST(($2::timestamptz AT TIME ZONE 'Asia/Jakarta')::date - 1, ($3::timestamptz AT TIME ZONE 'Asia/Jakarta')::date),
                    interval '1 day') d
         ), pasangan AS (
             SELECT COUNT(*) AS n FROM pasar p CROSS JOIN komoditas k WHERE p.aktif AND k.pilot
         ), terisi AS (
             SELECT (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tgl,
                    COUNT(DISTINCT (e.pasar_id, e.komoditas_kode)) AS n
               FROM entri_harga e
               JOIN pasar p ON p.kode = e.pasar_id AND p.aktif
               JOIN komoditas k ON k.kode = e.komoditas_kode AND k.pilot
              WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                AND e.dicatat_pada >= $1::timestamptz AND e.dicatat_pada < $2::timestamptz
              GROUP BY 1
         )
         SELECT CASE WHEN EXISTS (SELECT 1 FROM terisi) AND (SELECT n FROM pasangan) > 0 AND EXISTS (SELECT 1 FROM hari)
                     THEN 100.0 * (SELECT COALESCE(SUM(n), 0) FROM terisi WHERE tgl IN (SELECT tgl FROM hari))
                          / ((SELECT COUNT(*) FROM hari) * (SELECT n FROM pasangan))
                END AS nilai",
        "utilisasi_cold_storage" => "
         WITH kapasitas AS (
             SELECT COALESCE(SUM(kapasitas_ton), 0) AS total FROM cold_storage WHERE status = 'OPERASIONAL'
         ), gerak AS (
             SELECT fasilitas_tujuan_id AS fasilitas, volume_ton AS delta FROM transaksi_stok
              WHERE waktu <= $3::timestamptz AND fasilitas_tujuan_id IS NOT NULL
             UNION ALL
             SELECT fasilitas_asal_id, -volume_ton FROM transaksi_stok
              WHERE waktu <= $3::timestamptz AND fasilitas_asal_id IS NOT NULL
         ), buku AS (
             SELECT SUM(g.delta) AS volume
               FROM gerak g JOIN cold_storage c ON c.id = g.fasilitas AND c.status = 'OPERASIONAL'
         ), lama AS (
             SELECT SUM(s.volume_ton) AS volume
               FROM stok_cold_storage s JOIN cold_storage c ON c.id = s.cold_storage_id
              WHERE c.status = 'OPERASIONAL' AND s.masuk_pada <= $3::timestamptz AND s.kedaluwarsa_pada > $3::timestamptz
         )
         SELECT CASE
                  WHEN (SELECT total FROM kapasitas) = 0 THEN NULL
                  WHEN EXISTS (SELECT 1 FROM transaksi_stok) THEN
                       CASE WHEN EXISTS (SELECT 1 FROM transaksi_stok WHERE waktu <= $3::timestamptz)
                            THEN 100.0 * (SELECT volume FROM buku) / (SELECT total FROM kapasitas) END
                  ELSE 100.0 * (SELECT volume FROM lama) / (SELECT total FROM kapasitas)
                END AS nilai",
        "risiko_food_loss" => "
         WITH lot AS (
             SELECT s.risiko_food_loss AS risiko,
                    COALESCE((SELECT SUM(t.volume_ton) FROM transaksi_stok t WHERE t.lot_id = s.id AND t.jenis = 'MASUK' AND t.waktu <= $3::timestamptz), 0)
                  + COALESCE((SELECT SUM(t.volume_ton) FROM transaksi_stok t WHERE t.lot_baru_id = s.id AND t.waktu <= $3::timestamptz), 0)
                  - COALESCE((SELECT SUM(t.volume_ton) FROM transaksi_stok t WHERE t.lot_id = s.id AND t.jenis = 'KELUAR' AND t.waktu <= $3::timestamptz), 0)
                  - COALESCE((SELECT SUM(t.volume_ton) FROM transaksi_stok t WHERE t.lot_id = s.id AND t.jenis = 'PINDAH' AND t.lot_baru_id IS NOT NULL AND t.waktu <= $3::timestamptz), 0)
                    AS volume
               FROM stok_cold_storage s
         ), buku AS (
             SELECT volume, risiko FROM lot WHERE volume > 0.000001
         ), lama AS (
             SELECT volume_ton AS volume, risiko_food_loss AS risiko
               FROM stok_cold_storage WHERE masuk_pada <= $3::timestamptz AND kedaluwarsa_pada > $3::timestamptz
         ), dasar AS (
             SELECT volume, risiko FROM buku WHERE EXISTS (SELECT 1 FROM transaksi_stok)
             UNION ALL
             SELECT volume, risiko FROM lama WHERE NOT EXISTS (SELECT 1 FROM transaksi_stok)
         )
         SELECT 100.0 * SUM(volume * risiko) / NULLIF(SUM(volume), 0) AS nilai FROM dasar",
        "rekomendasi_ai_dieksekusi" => "
         SELECT 100.0 * COUNT(*) FILTER (WHERE tahap LIKE '%-selesai') / NULLIF(COUNT(*), 0) AS nilai
           FROM intervensi
          WHERE rekomendasi_ai AND dibuat_pada >= $1::timestamptz AND dibuat_pada < $2::timestamptz",
        "mape_harga" => "
         WITH aktual AS (
             SELECT (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tgl, p.kabupaten_kode, e.komoditas_kode, AVG(e.harga) AS harga
               FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.tipe = 'KONSUMEN' AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                AND e.dicatat_pada >= $1::timestamptz AND e.dicatat_pada < $2::timestamptz
              GROUP BY 1, 2, 3
         ), resmi AS (
             SELECT h.tanggal AS tgl, h.kabupaten_kode, h.komoditas_kode, AVG(h.harga) AS harga
               FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
              WHERE s.kode = 'SRC-SP2KP' AND h.tipe = 'KONSUMEN'
                AND h.tanggal >= ($1::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
                AND h.tanggal < ($2::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
              GROUP BY 1, 2, 3
         ), pembanding AS (
             SELECT tgl, kabupaten_kode, komoditas_kode, harga FROM aktual
             UNION ALL
             SELECT r.tgl, r.kabupaten_kode, r.komoditas_kode, r.harga FROM resmi r
              WHERE NOT EXISTS (SELECT 1 FROM aktual a WHERE a.tgl = r.tgl AND a.kabupaten_kode = r.kabupaten_kode
                                   AND a.komoditas_kode = r.komoditas_kode)
         )
         SELECT 100.0 * AVG(ABS(pr.nilai - a.harga) / a.harga) AS nilai
           FROM prediksi_harga pr
           JOIN pembanding a ON a.tgl = pr.tanggal_target AND a.kabupaten_kode = pr.kabupaten_kode AND a.komoditas_kode = pr.komoditas_kode
          WHERE a.harga > 0 AND pr.sumber <> 'DEMO'
            AND (pr.dibuat_pada AT TIME ZONE 'Asia/Jakarta')::date < pr.tanggal_target
            AND pr.tanggal_target >= ($1::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
            AND pr.tanggal_target < ($2::timestamptz AT TIME ZONE 'Asia/Jakarta')::date",
        "volatilitas_harga" => "
         SELECT AVG(100.0 * sd / NULLIF(rata, 0)) AS nilai FROM (
             SELECT STDDEV_SAMP(e.harga) AS sd, AVG(e.harga) AS rata
               FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.tipe = 'PRODUSEN' AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                AND e.dicatat_pada >= $1::timestamptz AND e.dicatat_pada < $2::timestamptz
              GROUP BY e.komoditas_kode, p.kabupaten_kode
             HAVING COUNT(*) >= 5) g",
        "margin_produsen_konsumen" => "
         WITH rata AS (
             SELECT e.komoditas_kode, p.kabupaten_kode, e.tipe, AVG(e.harga) AS harga
               FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
              WHERE e.tipe IN ('PRODUSEN', 'KONSUMEN') AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI')
                AND e.dicatat_pada >= $1::timestamptz AND e.dicatat_pada < $2::timestamptz
              GROUP BY 1, 2, 3
         )
         SELECT AVG(100.0 * (k.harga - pr.harga) / NULLIF(k.harga, 0)) AS nilai
           FROM rata k JOIN rata pr ON pr.komoditas_kode = k.komoditas_kode AND pr.kabupaten_kode = k.kabupaten_kode
          WHERE k.tipe = 'KONSUMEN' AND pr.tipe = 'PRODUSEN'",
        "volume_agregasi" => "
         SELECT SUM(volume_ton) AS nilai FROM transaksi_stok
          WHERE jenis = 'MASUK' AND waktu >= $1::timestamptz AND waktu < $2::timestamptz",
        "efisiensi_biaya_logistik" => "
         SELECT 100.0 * (SUM(biaya_pembanding) - SUM(total_biaya)) / NULLIF(SUM(biaya_pembanding), 0) AS nilai
           FROM optimasi_rute o
          WHERE o.biaya_pembanding IS NOT NULL AND o.dibuat_pada >= $1::timestamptz AND o.dibuat_pada < $2::timestamptz
            AND o.parameter->>'sumber_neraca' IS DISTINCT FROM 'DEMO'
            AND NOT EXISTS (SELECT 1 FROM optimasi_rute baru
                             WHERE baru.komoditas_kode = o.komoditas_kode AND baru.periode = o.periode
                               AND baru.dibuat_pada < $2::timestamptz
                               AND (baru.dibuat_pada, baru.id) > (o.dibuat_pada, o.id))",
        "resmi_mape_uji_mundur" => "
         SELECT (model_metrics->'regresi'->>'mape_median')::float8 AS nilai
           FROM ml_training_cycles
          WHERE status = 'BERHASIL' AND NOT is_synthetic AND model_metrics->'regresi'->>'mape_median' IS NOT NULL
            AND cycle_timestamp >= $1::timestamptz AND cycle_timestamp < $2::timestamptz
          ORDER BY cycle_timestamp DESC LIMIT 1",
        "resmi_kelengkapan" => "
         SELECT 100.0 * COUNT(DISTINCT (h.tanggal, h.kabupaten_kode, h.komoditas_kode))
                / NULLIF(COUNT(DISTINCT h.tanggal) * COUNT(DISTINCT h.komoditas_kode) * (SELECT COUNT(*) FROM kabupaten), 0) AS nilai
           FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
          WHERE s.kode = 'SRC-SP2KP' AND h.tipe = 'KONSUMEN' AND EXTRACT(isodow FROM h.tanggal) <= 5
            AND h.tanggal >= ($1::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
            AND h.tanggal < ($2::timestamptz AT TIME ZONE 'Asia/Jakarta')::date",
        "resmi_volatilitas_konsumen" => "
         SELECT AVG(100.0 * sd / NULLIF(rata, 0)) AS nilai FROM (
             SELECT STDDEV_SAMP(h.harga) AS sd, AVG(h.harga) AS rata
               FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
              WHERE s.kode = 'SRC-SP2KP' AND h.tipe = 'KONSUMEN'
                AND h.tanggal >= ($1::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
                AND h.tanggal < ($2::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
              GROUP BY h.komoditas_kode, h.kabupaten_kode
             HAVING COUNT(DISTINCT h.tanggal) >= 5) g",
        "resmi_disparitas_daerah" => "
         SELECT AVG(cv) AS nilai FROM (
             SELECT 100.0 * STDDEV_SAMP(rata) / NULLIF(AVG(rata), 0) AS cv FROM (
                 SELECT h.komoditas_kode, h.kabupaten_kode, AVG(h.harga) AS rata
                   FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
                  WHERE s.kode = 'SRC-SP2KP' AND h.tipe = 'KONSUMEN'
                    AND h.tanggal >= ($1::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
                    AND h.tanggal < ($2::timestamptz AT TIME ZONE 'Asia/Jakarta')::date
                  GROUP BY 1, 2) w
              GROUP BY komoditas_kode
             HAVING COUNT(*) >= 5) g",
        _ => return None,
    })
}

/// First moment of a month in Aceh, and of the month after it.
pub(crate) fn jendela(periode: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    let wib = FixedOffset::east_opt(7 * 3600).expect("UTC+7");
    let awal = |d: NaiveDate| d.and_time(chrono::NaiveTime::MIN).and_local_timezone(wib).unwrap().with_timezone(&Utc);
    (awal(periode), awal(periode + Months::new(1)))
}

impl PgG1Repo {
    /// An indicator with its history, oldest first; `None` for an unknown code.
    pub async fn kpi_riwayat(
        &self,
        kode: &str,
        wilayah: Option<&str>,
        batas: i64,
    ) -> Result<Option<(KpiIndikatorRow, Vec<KpiNilaiRow>)>, KernelError> {
        let kpi = self.list_kpi(wilayah).await?.into_iter().find(|k| k.kode == kode);
        match kpi {
            Some(kpi) => Ok(Some((kpi, self.get_kpi_riwayat(kode, wilayah, batas).await?))),
            None => Ok(None),
        }
    }
}

/// Recomputes the last `bulan` months of every indicator that has a query. A changed value gets a new version.
pub(crate) async fn hitung_tx(tx: &mut Transaction<'_, Postgres>, bulan: i32) -> Result<Value, KernelError> {
    let sekarang = Utc::now();
    let kini = (sekarang + Duration::hours(7)).date_naive().with_day(1).expect("day 1");
    let definisi: Vec<(String, String)> =
        sqlx::query_as("SELECT kode, sumber_query FROM kpi_definisi WHERE sumber_query IS NOT NULL ORDER BY urutan, kode")
            .fetch_all(&mut **tx)
            .await
            .map_err(|e| map_db("kpi_definisi", e))?;
    let bulan = bulan.max(1) as u32;
    // Official prices reach back years, so an indicator of theirs without any value yet starts with its history.
    let tanpa_nilai: Vec<String> = sqlx::query_scalar(
        "SELECT kode FROM kpi_definisi d
          WHERE sumber_query LIKE 'resmi\\_%' AND NOT EXISTS (SELECT 1 FROM kpi_nilai n WHERE n.kpi_kode = d.kode)",
    )
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| map_db("kpi_tanpa_nilai", e))?;
    let terjauh = if tanpa_nilai.is_empty() { bulan } else { bulan.max(BULAN_RIWAYAT) };
    let (mut baru, mut direvisi, mut tetap, mut tanpa_dasar, mut dicabut) = (0, 0, 0, 0, 0u64);
    for mundur in (0..terjauh).rev() {
        let periode = kini - Months::new(mundur);
        let (mulai, akhir) = jendela(periode);
        for (kode, sumber) in &definisi {
            if mundur >= bulan && !tanpa_nilai.contains(kode) {
                continue;
            }
            let Some(sql) = penghitung(sumber) else {
                tracing::warn!(%kode, %sumber, "indikator KPI tanpa penghitung yang dikenal");
                continue;
            };
            // The derived table names every parameter, whichever of them the query uses.
            let sql = format!("SELECT ({sql})::float8 FROM (SELECT $1::timestamptz, $2::timestamptz, $3::timestamptz) p");
            let nilai: Option<f64> = sqlx::query_scalar(&sql)
                .bind(mulai)
                .bind(akhir)
                .bind(akhir.min(sekarang))
                .fetch_one(&mut **tx)
                .await
                .map_err(|e| map_db(sumber, e))?;
            let Some(nilai) = nilai.map(|n| (n * 1e4).round() / 1e4) else {
                tanpa_dasar += 1;
                // The data behind an earlier value is gone: that value is wrong now, not merely old.
                dicabut += sqlx::query("DELETE FROM kpi_nilai WHERE kpi_kode = $1 AND wilayah_kode IS NULL AND periode = $2")
                    .bind(kode)
                    .bind(periode)
                    .execute(&mut **tx)
                    .await
                    .map_err(|e| map_db("kpi_cabut", e))?
                    .rows_affected();
                continue;
            };
            let lama: Option<(i32, f64)> = sqlx::query_as(
                "SELECT versi, nilai::float8 FROM kpi_nilai
                  WHERE kpi_kode = $1 AND wilayah_kode IS NULL AND periode = $2 ORDER BY versi DESC LIMIT 1",
            )
            .bind(kode)
            .bind(periode)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| map_db("kpi_nilai", e))?;
            let versi = match lama {
                Some((_, n)) if (n - nilai).abs() < EPSILON => {
                    tetap += 1;
                    continue;
                }
                Some((versi, _)) => {
                    direvisi += 1;
                    versi + 1
                }
                None => {
                    baru += 1;
                    1
                }
            };
            sqlx::query("INSERT INTO kpi_nilai (kpi_kode, periode, versi, nilai) VALUES ($1, $2, $3, $4::float8::numeric(14, 4))")
                .bind(kode)
                .bind(periode)
                .bind(versi)
                .bind(nilai)
                .execute(&mut **tx)
                .await
                .map_err(|e| map_db("kpi_simpan", e))?;
        }
    }
    let hasil = json!({ "baru": baru, "direvisi": direvisi, "tetap": tetap, "tanpa_dasar": tanpa_dasar, "dicabut": dicabut });
    if baru + direvisi > 0 || dicabut > 0 {
        let dari = kini - Months::new(terjauh - 1);
        let event = AuditWriteEvent {
            metadata: Some(hasil.clone()),
            ..AuditWriteEvent::baru(
                None,
                "HITUNG_KPI",
                "kpi_nilai",
                format!("{}..{}", dari.format("%Y-%m"), kini.format("%Y-%m")),
            )
        };
        record_audit_tx(tx, &event).await?;
    }
    Ok(hasil)
}

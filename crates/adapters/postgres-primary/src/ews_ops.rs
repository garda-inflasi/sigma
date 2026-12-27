//! Early warning: alert list and follow-up, rule thresholds, the evaluator, and the notification queue.
//!
//! [`ews::mesin`] decides whether a measurement becomes an alert. This module measures (field and official prices,
//! forecasts, weather, roads, stock) and stores: one open alert per `dedup_key`, its history, the event that feeds the
//! live stream, the outbox event for `intervensi`/`siklus`, and the notifications, all in one transaction per alert.

use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use ews::mesin::{AksiAlert, AlertBaru, Ambang, Jenis, Pengukuran, SUMBER_MESIN, Tingkat, dedup_key, konteks_kalender, susun};
use kernel::{KernelError, Principal};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::audit_tx::{AuditWriteEvent, record_audit_tx};
use crate::ops_05_10::PgOps0510;
use crate::ops_secondary::CakupanPeran;
use crate::rujukan::Rujukan;
use crate::worker_ops::{deterministic_event_uuid, enqueue_outbox_tx};

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Serializes writers of `ews_event`, so a reader that follows ids never misses a smaller id committed later.
const KUNCI_EVENT: i64 = 710_001;
/// Official prices older than this no longer count as today's price.
const HARI_HARGA_RESMI_SEGAR: i32 = 4;
/// Fewer entries than this say nothing about a regency's data quality.
const MIN_ENTRI_ANOMALI: i64 = 10;
const SKOR_MENCURIGAKAN: f64 = 0.5;
pub const MAKS_PERCOBAAN_NOTIFIKASI: i32 = 5;

/// Shape of `EwsAlertResponse` in the web, with the measurement details added.
const KOLOM_ALERT: &str = "a.id::text AS id, a.kode, a.severity::text AS severity, a.jenis::text AS jenis, a.judul, a.pesan,
    a.komoditas_kode, k.nama AS komoditas_nama, COALESCE(a.kabupaten_kode, '') AS kabupaten_kode,
    COALESCE(w.nama, 'PROVINSI ACEH') AS wilayah, a.nilai, a.nilai_ambang, a.satuan_nilai, a.skor_dampak,
    a.status::text AS status, a.penutupan, a.sumber, a.sumber_data, a.dibuat_pada, a.diperbarui_pada,
    a.diakui_oleh_id::text AS diakui_oleh_id, a.diakui_pada, a.dieskalasi_pada, a.selesai_pada,
    a.aturan_id::text AS aturan_id, t.kode AS aturan_kode, a.meta";
const GABUNG_ALERT: &str = "ews_alert a LEFT JOIN komoditas k ON k.kode = a.komoditas_kode
    LEFT JOIN kabupaten w ON w.kode = a.kabupaten_kode LEFT JOIN aturan_ews t ON t.id = a.aturan_id";

const KOLOM_ATURAN: &str = "t.id::text AS id, t.kode, t.komoditas_kode, k.nama AS komoditas_nama, t.kabupaten_kode,
    t.jenis::text AS jenis,
    CASE t.jenis::text WHEN 'LONJAKAN_HARGA' THEN 'KENAIKAN_HARGA_PCT' WHEN 'ANOMALI_CUACA' THEN 'CUACA_EKSTREM'
        WHEN 'ANOMALI_DATA' THEN 'ANOMALI_INPUT' ELSE t.jenis::text END AS metrik,
    t.ambang_waspada, t.ambang_siaga, t.ambang_kritis, t.jendela_hari, t.cooldown_jam, t.kanal, t.aktif,
    t.keterangan, t.versi, t.diubah_pada";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EwsFilter {
    pub status: Option<String>,
    pub severity: Option<String>,
    pub jenis: Option<String>,
    pub kabupaten_kode: Option<String>,
}

/// New thresholds of a rule. `versi` is the version the user saw; a newer one in the database wins.
#[derive(Debug, Clone, PartialEq)]
pub struct AturanUpdate {
    pub versi: i32,
    pub ambang: Ambang,
    pub jendela_hari: i32,
    pub cooldown_jam: i32,
    pub kanal: Vec<String>,
    pub aktif: bool,
    pub keterangan: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HasilAturan {
    Tersimpan(Value),
    TidakAda,
    VersiUsang,
}

/// One alert change as published to Redis: `{ "event_id": n, "alert": EwsAlertResponse }`.
pub type PeristiwaEws = Value;

/// Counts of one evaluation run (`EvaluasiEws` in the web) and the changes to publish.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HasilEvaluasi {
    pub aturan: usize,
    pub diukur: usize,
    pub dibuat: usize,
    pub dinaikkan: usize,
    pub dilewati: usize,
    pub diredam: usize,
    pub galat: usize,
    pub peristiwa: Vec<PeristiwaEws>,
}

impl HasilEvaluasi {
    pub fn ringkasan(&self) -> Value {
        json!({
            "aturan": self.aturan, "diukur": self.diukur, "dibuat": self.dibuat, "dinaikkan": self.dinaikkan,
            "dilewati": self.dilewati, "diredam": self.diredam, "galat": self.galat,
        })
    }
}

/// What a follow-up did: the changed alerts, and those it did not apply to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HasilAksiEws {
    pub berhasil: usize,
    pub gagal: usize,
    pub peristiwa: Vec<PeristiwaEws>,
}

/// One queued notification, claimed for sending.
#[derive(Debug, Clone, PartialEq)]
pub struct PesanEws {
    pub id: i64,
    pub alert_id: i64,
    pub pengguna_id: Uuid,
    pub kanal: String,
    pub tujuan: String,
    pub percobaan: i32,
    pub severity: String,
    pub judul: String,
    pub isi: String,
}

/// Outcome of one delivery attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HasilKirim {
    Terkirim,
    /// Kept as a record only: the channel or the user's device is not set up.
    Dicatat(String),
    /// Try again later, until [`MAKS_PERCOBAAN_NOTIFIKASI`].
    Gagal(String),
}

struct AturanAktif {
    id: i64,
    kode: Option<String>,
    jenis: Jenis,
    ambang: Ambang,
    jendela_hari: i32,
    cooldown_jam: i32,
    komoditas: Option<String>,
    kabupaten: Option<String>,
}

enum Penulisan {
    Dibuat(PeristiwaEws),
    Dinaikkan(PeristiwaEws),
    Dilewati,
    Diredam,
}

// ── Measurements. $1 commodity and $2 regency narrow the rule (NULL = all), $3 is now, $4 the window in days. ──

/// Average consumer price of the last 24 hours against the window before it. Pairs without field entries use the
/// latest official price of one source against that same source's preceding days.
const SQL_LONJAKAN: &str = concat!("
WITH lapangan AS (
    SELECT e.komoditas_kode, p.kabupaten_kode,
           AVG(e.harga) FILTER (WHERE e.dicatat_pada > $3 - interval '1 day')::float8 AS kini,
           AVG(e.harga) FILTER (WHERE e.dicatat_pada <= $3 - interval '1 day')::float8 AS dasar
      FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
     WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.tipe = 'KONSUMEN'
       AND e.dicatat_pada > $3 - make_interval(days => $4 + 1) AND e.dicatat_pada <= $3
       AND ($1::text IS NULL OR e.komoditas_kode = $1) AND ($2::text IS NULL OR p.kabupaten_kode = $2)
     GROUP BY 1, 2
    HAVING COUNT(*) FILTER (WHERE e.dicatat_pada > $3 - interval '1 day') > 0
       AND COUNT(*) FILTER (WHERE e.dicatat_pada <= $3 - interval '1 day') > 0
), terakhir AS (
    SELECT sumber_id, komoditas_kode, kabupaten_kode, MAX(tanggal) AS tanggal
      FROM harga_eksternal
     WHERE tipe = 'KONSUMEN' AND tanggal BETWEEN ($3 AT TIME ZONE 'Asia/Jakarta')::date - $5
                                             AND ($3 AT TIME ZONE 'Asia/Jakarta')::date
       AND ($1::text IS NULL OR komoditas_kode = $1) AND ($2::text IS NULL OR kabupaten_kode = $2)
     GROUP BY 1, 2, 3
), resmi AS (
    SELECT DISTINCT ON (t.komoditas_kode, t.kabupaten_kode)
           t.komoditas_kode, t.kabupaten_kode, t.tanggal, s.nama AS sumber, h.kini, h.dasar
      FROM terakhir t
      JOIN sumber_data s ON s.id = t.sumber_id
     CROSS JOIN LATERAL (
           SELECT AVG(x.harga) FILTER (WHERE x.tanggal = t.tanggal)::float8 AS kini,
                  AVG(x.harga) FILTER (WHERE x.tanggal < t.tanggal)::float8 AS dasar,
                  COUNT(*) FILTER (WHERE x.tanggal < t.tanggal) AS hari
             FROM harga_eksternal x
            WHERE x.sumber_id = t.sumber_id AND x.komoditas_kode = t.komoditas_kode
              AND x.kabupaten_kode = t.kabupaten_kode AND x.tipe = 'KONSUMEN'
              AND x.tanggal BETWEEN t.tanggal - $4 AND t.tanggal) h
     WHERE h.hari > 0
     ORDER BY t.komoditas_kode, t.kabupaten_kode, ",
    urut_sumber!("s.kode", "t.tanggal", "($3 AT TIME ZONE 'Asia/Jakarta')::date"), "
), gabungan AS (
    SELECT komoditas_kode, kabupaten_kode, kini, dasar, jsonb_build_object('asal', 'LAPANGAN') AS rincian FROM lapangan
    UNION ALL
    SELECT r.komoditas_kode, r.kabupaten_kode, r.kini, r.dasar,
           jsonb_build_object('asal', 'RESMI', 'sumber', r.sumber, 'tanggal', r.tanggal)
      FROM resmi r
     WHERE NOT EXISTS (SELECT 1 FROM lapangan l
                        WHERE l.komoditas_kode = r.komoditas_kode AND l.kabupaten_kode = r.kabupaten_kode)
)
SELECT g.komoditas_kode, kom.nama AS komoditas_nama, kom.satuan AS satuan_komoditas,
       g.kabupaten_kode::text AS kabupaten_kode, kab.nama AS kabupaten_nama,
       (g.kini - g.dasar) / g.dasar * 100 AS nilai, g.kini AS terbaru, 'HARGA' AS sumber_data,
       g.rincian || jsonb_build_object('rata_rata_jendela', round(g.dasar::numeric)) AS rincian
  FROM gabungan g JOIN komoditas kom ON kom.kode = g.komoditas_kode JOIN kabupaten kab ON kab.kode = g.kabupaten_kode
 WHERE g.dasar > 0
 ORDER BY 4, 1");

/// Usable stock now against the start of the window; negative when it shrank.
const SQL_STOK: &str = "
WITH stok AS (
    SELECT s.komoditas_kode, c.kabupaten_kode,
           SUM(s.volume_ton) FILTER (WHERE s.masuk_pada <= $3 - make_interval(days => $4)
                                       AND s.kedaluwarsa_pada > $3 - make_interval(days => $4))::float8 AS awal,
           COALESCE(SUM(s.volume_ton) FILTER (WHERE s.masuk_pada <= $3 AND s.kedaluwarsa_pada > $3), 0)::float8 AS kini
      FROM stok_cold_storage s JOIN cold_storage c ON c.id = s.cold_storage_id
     WHERE c.status = 'OPERASIONAL'
       AND ($1::text IS NULL OR s.komoditas_kode = $1) AND ($2::text IS NULL OR c.kabupaten_kode = $2)
     GROUP BY 1, 2
)
SELECT t.komoditas_kode, kom.nama AS komoditas_nama, kom.satuan AS satuan_komoditas,
       t.kabupaten_kode::text AS kabupaten_kode, kab.nama AS kabupaten_nama,
       (t.awal - t.kini) / t.awal * -100 AS nilai, t.kini AS terbaru, 'STOK' AS sumber_data,
       jsonb_build_object('stok_awal_ton', t.awal) AS rincian
  FROM stok t JOIN komoditas kom ON kom.kode = t.komoditas_kode JOIN kabupaten kab ON kab.kode = t.kabupaten_kode
 WHERE t.awal > 0
 ORDER BY 4, 1";

/// Rain of the window. Every day counts once although several sources report it; the commodity comes from the rule.
const SQL_CUACA: &str = "
WITH harian AS (
    SELECT DISTINCT ON (kabupaten_kode, tanggal) kabupaten_kode, tanggal, curah_hujan_mm, sumber
      FROM cuaca_harian
     WHERE tanggal > ($3 AT TIME ZONE 'Asia/Jakarta')::date - $4 AND tanggal <= ($3 AT TIME ZONE 'Asia/Jakarta')::date
       AND ($2::text IS NULL OR kabupaten_kode = $2)
     ORDER BY kabupaten_kode, tanggal, (sumber = 'OPEN_METEO') DESC, sumber
)
SELECT kom.kode AS komoditas_kode, kom.nama AS komoditas_nama, kom.satuan AS satuan_komoditas,
       kab.kode::text AS kabupaten_kode, kab.nama AS kabupaten_nama,
       SUM(h.curah_hujan_mm)::float8 AS nilai, SUM(h.curah_hujan_mm)::float8 AS terbaru,
       CASE WHEN bool_or(h.sumber = 'OPEN_METEO') THEN 'OPEN_METEO' ELSE 'BMKG' END AS sumber_data,
       jsonb_build_object('hari_terukur', COUNT(*), 'hari_terbasah_mm', MAX(h.curah_hujan_mm)) AS rincian
  FROM harian h JOIN kabupaten kab ON kab.kode = h.kabupaten_kode LEFT JOIN komoditas kom ON kom.kode = $1
 GROUP BY kom.kode, kom.nama, kom.satuan, kab.kode, kab.nama
 ORDER BY 4";

/// Latest actual price that a forecast exists for, against that forecast: the one of the production model, else the one
/// of the published ML cycles, whose commodity codes ($5) differ from the master codes ($6). Demo forecasts do not count.
const SQL_DEVIASI: &str = "
WITH aktual AS (
    SELECT komoditas_kode, kabupaten_kode, tanggal, harga FROM (
        SELECT e.komoditas_kode, p.kabupaten_kode, (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal,
               AVG(e.harga)::float8 AS harga, 0 AS urut
          FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
         WHERE e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.tipe = 'KONSUMEN'
           AND e.dicatat_pada > $3 - make_interval(days => $4) AND e.dicatat_pada <= $3
           AND ($1::text IS NULL OR e.komoditas_kode = $1) AND ($2::text IS NULL OR p.kabupaten_kode = $2)
         GROUP BY 1, 2, 3
        UNION ALL
        SELECT komoditas_kode, kabupaten_kode, tanggal, AVG(harga)::float8, 1
          FROM harga_eksternal
         WHERE tipe = 'KONSUMEN' AND tanggal > ($3 AT TIME ZONE 'Asia/Jakarta')::date - $4
           AND tanggal <= ($3 AT TIME ZONE 'Asia/Jakarta')::date
           AND ($1::text IS NULL OR komoditas_kode = $1) AND ($2::text IS NULL OR kabupaten_kode = $2)
         GROUP BY 1, 2, 3
    ) x WHERE urut = 0 OR NOT EXISTS (
        SELECT 1 FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
         WHERE e.komoditas_kode = x.komoditas_kode AND p.kabupaten_kode = x.kabupaten_kode
           AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.tipe = 'KONSUMEN'
           AND (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date = x.tanggal)
)
SELECT DISTINCT ON (a.kabupaten_kode, a.komoditas_kode)
       a.komoditas_kode, kom.nama AS komoditas_nama, kom.satuan AS satuan_komoditas,
       a.kabupaten_kode::text AS kabupaten_kode, kab.nama AS kabupaten_nama,
       (a.harga - p.nilai) / p.nilai * 100 AS nilai, a.harga AS terbaru, 'PREDIKSI' AS sumber_data,
       jsonb_build_object('tanggal', a.tanggal, 'proyeksi', p.nilai, 'bawah', p.bawah, 'atas', p.atas,
                          'horizon_hari', p.horizon_hari, 'model_versi', p.model_versi) AS rincian
  FROM aktual a
  LEFT JOIN unnest($5::text[], $6::text[]) AS peta(siklus, tampil) ON peta.tampil = a.komoditas_kode
  JOIN LATERAL (
       SELECT nilai, bawah, atas, horizon_hari, model_versi FROM (
           (SELECT q.nilai, q.bawah, q.atas, q.horizon_hari, q.model_versi, 0 AS urut
              FROM prediksi_harga q
             WHERE q.komoditas_kode = a.komoditas_kode AND q.kabupaten_kode = a.kabupaten_kode
               AND q.tanggal_target = a.tanggal AND q.sumber = 'MODEL' AND q.nilai > 0
             ORDER BY q.horizon_hari, q.dibuat_pada DESC LIMIT 1)
           UNION ALL
           (SELECT round(x.yhat)::int, round(x.yhat_lower)::int, round(x.yhat_upper)::int, x.horizon_hari,
                   x.model_family || ' ' || x.model_version || ', ' || x.cycle_id, 1
              FROM ml_predictions x
             WHERE x.kode_bps = a.kabupaten_kode AND x.periode = a.tanggal
               AND x.komoditas_kode = COALESCE(peta.siklus, a.komoditas_kode)
               AND (peta.siklus IS NOT NULL OR a.komoditas_kode <> ALL ($5::text[]))
               AND x.task_type = 'FORECAST' AND NOT x.is_synthetic AND x.run_origin = 'live' AND x.yhat >= 1
             ORDER BY x.horizon_hari, x.created_at DESC LIMIT 1)
       ) asal ORDER BY urut LIMIT 1) p ON true
  JOIN komoditas kom ON kom.kode = a.komoditas_kode JOIN kabupaten kab ON kab.kode = a.kabupaten_kode
 ORDER BY a.kabupaten_kode, a.komoditas_kode, a.tanggal DESC";

/// Points of active road disruptions: 1 for a slowed road, 2 for a closed one.
const SQL_JALAN: &str = "
SELECT NULL::text AS komoditas_kode, NULL::text AS komoditas_nama, NULL::text AS satuan_komoditas,
       g.kabupaten_kode::text AS kabupaten_kode, kab.nama AS kabupaten_nama,
       SUM(CASE g.tingkat WHEN 'TUTUP_TOTAL' THEN 2 ELSE 1 END)::float8 AS nilai, COUNT(*)::float8 AS terbaru,
       'GANGGUAN_JALAN' AS sumber_data,
       jsonb_build_object('tertutup', COUNT(*) FILTER (WHERE g.tingkat = 'TUTUP_TOTAL'),
                          'terhambat', COUNT(*) FILTER (WHERE g.tingkat <> 'TUTUP_TOTAL'),
                          'ruas', left(string_agg(COALESCE(NULLIF(g.ruas_jalan, ''), g.judul), ', ' ORDER BY g.mulai DESC), 400),
                          'gangguan_id', jsonb_agg(g.id ORDER BY g.mulai DESC)) AS rincian
  FROM gangguan_jalan g LEFT JOIN kabupaten kab ON kab.kode = g.kabupaten_kode
 WHERE g.aktif AND g.mulai <= $3 AND ($2::text IS NULL OR g.kabupaten_kode = $2)
   AND $1::text IS NULL AND $4::int > 0
 GROUP BY g.kabupaten_kode, kab.nama
 ORDER BY 4";

/// Share of field entries that automatic checks distrust or a validator rejected.
const SQL_ANOMALI: &str = "
SELECT NULL::text AS komoditas_kode, NULL::text AS komoditas_nama, NULL::text AS satuan_komoditas,
       p.kabupaten_kode::text AS kabupaten_kode, kab.nama AS kabupaten_nama,
       100.0 * COUNT(*) FILTER (WHERE e.status = 'DITOLAK' OR e.skor_anomali >= $5) / COUNT(*)::float8 AS nilai,
       COUNT(*)::float8 AS terbaru, 'ENTRI' AS sumber_data,
       jsonb_build_object('mencurigakan', COUNT(*) FILTER (WHERE e.status <> 'DITOLAK' AND e.skor_anomali >= $5),
                          'ditolak', COUNT(*) FILTER (WHERE e.status = 'DITOLAK')) AS rincian
  FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id JOIN kabupaten kab ON kab.kode = p.kabupaten_kode
 WHERE e.dicatat_pada > $3 - make_interval(days => $4) AND e.dicatat_pada <= $3 AND e.status <> 'KONFLIK'
   AND ($1::text IS NULL OR e.komoditas_kode = $1) AND ($2::text IS NULL OR p.kabupaten_kode = $2)
 GROUP BY p.kabupaten_kode, kab.nama
HAVING COUNT(*) >= $6
 ORDER BY 4";

impl PgOps0510 {
    // ── Alerts ──────────────────────────────────────────────────────────────

    /// Open critical alerts come first, so the first page never hides one.
    pub async fn list_ews(&self, f: &EwsFilter, limit: i64, offset: i64) -> Result<(Vec<Value>, i64), KernelError> {
        const SARING: &str = "($1::text IS NULL OR a.status::text = $1) AND ($2::text IS NULL OR a.severity::text = $2)
            AND ($3::text IS NULL OR a.jenis::text = $3) AND ($4::text IS NULL OR a.kabupaten_kode = $4)";
        let total: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM ews_alert a WHERE {SARING}"))
            .bind(&f.status)
            .bind(&f.severity)
            .bind(&f.jenis)
            .bind(&f.kabupaten_kode)
            .fetch_one(&self.pool)
            .await
            .map_err(|e| map_db("list_ews_total", e))?;
        let rows = sqlx::query_scalar::<_, Value>(&format!(
            "SELECT to_jsonb(x) - 'urut' FROM (
                SELECT {KOLOM_ALERT}, (a.severity = 'KRITIS' AND a.status <> 'SELESAI') AS urut
                  FROM {GABUNG_ALERT} WHERE {SARING}
                 ORDER BY urut DESC, a.dibuat_pada DESC, a.id LIMIT $5 OFFSET $6) x
              ORDER BY x.urut DESC, x.dibuat_pada DESC, x.id::bigint"
        ))
        .bind(&f.status)
        .bind(&f.severity)
        .bind(&f.jenis)
        .bind(&f.kabupaten_kode)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_ews", e))?;
        Ok((rows, total))
    }

    pub async fn get_ews_detail(&self, rujukan: &Rujukan) -> Result<Option<Value>, KernelError> {
        sqlx::query_scalar(&format!(
            "SELECT to_jsonb(x) FROM (SELECT {KOLOM_ALERT} FROM {GABUNG_ALERT} WHERE a.id = $1 OR a.kode = $2 LIMIT 1) x"
        ))
        .bind(rujukan.id)
        .bind(&rujukan.kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("get_ews_detail", e))
    }

    /// Status changes of one alert, oldest first; `None` when the alert does not exist.
    pub async fn get_ews_riwayat(&self, rujukan: &Rujukan) -> Result<Option<Vec<Value>>, KernelError> {
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM ews_alert WHERE id = $1 OR kode = $2 LIMIT 1")
            .bind(rujukan.id)
            .bind(&rujukan.kode)
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| map_db("get_ews_riwayat_alert", e))?;
        let Some(id) = id else { return Ok(None) };
        sqlx::query_scalar(
            "SELECT jsonb_build_object('id', r.id::text, 'dari', r.dari, 'ke', r.ke, 'oleh_id', r.oleh,
                                       'oleh_nama', u.nama, 'waktu', r.waktu, 'catatan', r.catatan)
               FROM ews_riwayat r LEFT JOIN pengguna u ON u.id = r.oleh
              WHERE r.alert_id = $1 ORDER BY r.waktu, r.id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map(Some)
        .map_err(|e| map_db("get_ews_riwayat", e))
    }

    /// Apply one follow-up. Alerts outside the caller's regency or in another status are counted as `gagal`.
    pub async fn aksi_ews_tx(
        &self,
        ids: &[i64],
        aksi: AksiAlert,
        catatan: Option<&str>,
        cakupan: &CakupanPeran,
        aktor: Uuid,
        principal: Option<&Principal>,
    ) -> Result<HasilAksiEws, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("aksi_ews_begin", e))?;
        let dari: Vec<String> = aksi.dari().iter().map(|s| (*s).to_string()).collect();
        let berubah: Vec<i64> = sqlx::query_scalar(
            "WITH prev AS (
                 SELECT id, status FROM ews_alert
                  WHERE id = ANY($1) AND status::text = ANY($2) AND ($3 OR kabupaten_kode = $4)
                  ORDER BY id FOR UPDATE
             ), upd AS (
                 UPDATE ews_alert a
                    SET status = $5::status_ews,
                        diakui_oleh_id = CASE WHEN $5 = 'DIAKUI' THEN $6 ELSE a.diakui_oleh_id END,
                        diakui_pada = CASE WHEN $5 = 'DIAKUI' THEN now() ELSE a.diakui_pada END,
                        dieskalasi_oleh_id = CASE WHEN $5 = 'DIESKALASI' THEN $6 ELSE a.dieskalasi_oleh_id END,
                        dieskalasi_pada = CASE WHEN $5 = 'DIESKALASI' THEN now() ELSE a.dieskalasi_pada END,
                        selesai_pada = CASE WHEN $5 = 'SELESAI' THEN now() ELSE a.selesai_pada END,
                        penutupan = $7
                   FROM prev WHERE a.id = prev.id
              RETURNING a.id, prev.status AS dari
             ), riwayat AS (
                 INSERT INTO ews_riwayat (alert_id, dari, ke, oleh, catatan)
                 SELECT id, dari, $5::status_ews, $6, $8 FROM upd
             )
             SELECT id FROM upd ORDER BY id",
        )
        .bind(ids)
        .bind(&dari)
        .bind(cakupan.semua)
        .bind(&cakupan.kabupaten_kode)
        .bind(aksi.ke())
        .bind(aktor)
        .bind(aksi.penutupan())
        .bind(match (aksi, catatan) {
            (AksiAlert::Abaikan, Some(c)) => format!("Diabaikan: {c}"),
            (_, c) => c.unwrap_or_default().to_string(),
        })
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| map_db("aksi_ews", e))?;
        let mut peristiwa = Vec::with_capacity(berubah.len());
        for id in &berubah {
            peristiwa.push(catat_event(&mut tx, *id).await?);
            let audit = AuditWriteEvent {
                sesudah: Some(json!({ "status": aksi.ke(), "penutupan": aksi.penutupan(), "catatan": catatan })),
                ..AuditWriteEvent::baru(Some(aktor), format!("EWS_{}", aksi_audit(aksi)), "ews_alert", id.to_string())
            };
            record_audit_tx(&mut tx, &audit.with_principal(principal)).await?;
        }
        tx.commit().await.map_err(|e| map_db("aksi_ews_commit", e))?;
        Ok(HasilAksiEws { berhasil: berubah.len(), gagal: ids.len() - berubah.len(), peristiwa })
    }

    /// Alert changes after `sejak`, for a stream client that reconnects with `Last-Event-ID`.
    pub async fn event_ews_sejak(&self, sejak: i64, limit: i64) -> Result<Vec<PeristiwaEws>, KernelError> {
        sqlx::query_scalar(&format!(
            "SELECT jsonb_build_object('event_id', x.event_id, 'alert', to_jsonb(x) - 'event_id') FROM (
                SELECT n.event_id, {KOLOM_ALERT}
                  FROM (SELECT alert_id, MAX(id) AS event_id FROM ews_event WHERE id > $1 GROUP BY alert_id
                         ORDER BY 2 DESC LIMIT $2) n
                  JOIN {GABUNG_ALERT} ON a.id = n.alert_id) x ORDER BY x.event_id"
        ))
        .bind(sejak)
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("event_ews_sejak", e))
    }

    // ── Rules ───────────────────────────────────────────────────────────────

    pub async fn list_ews_aturan(&self) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(&format!(
            "SELECT to_jsonb(x) FROM (
                SELECT {KOLOM_ATURAN} FROM aturan_ews t LEFT JOIN komoditas k ON k.kode = t.komoditas_kode
                 ORDER BY t.jenis, t.komoditas_kode, t.kabupaten_kode, t.id) x"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("list_ews_aturan", e))
    }

    pub async fn update_ews_aturan_tx(
        &self,
        rujukan: &Rujukan,
        u: &AturanUpdate,
        aktor: Uuid,
        principal: Option<&Principal>,
    ) -> Result<HasilAturan, KernelError> {
        if let Some(galat) = u.ambang.galat() {
            return Err(KernelError::Validation(galat.into()));
        }
        let mut tx = self.pool.begin().await.map_err(|e| map_db("aturan_begin", e))?;
        let lama: Option<(i64, i32, Value)> = sqlx::query_as(
            "SELECT id, versi, to_jsonb(t) - 'kode' - 'diubah_oleh_id' FROM aturan_ews t WHERE id = $1 OR kode = $2 LIMIT 1 FOR UPDATE",
        )
        .bind(rujukan.id)
        .bind(&rujukan.kode)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("aturan_kunci", e))?;
        let Some((id, versi, sebelum)) = lama else { return Ok(HasilAturan::TidakAda) };
        if versi != u.versi {
            return Ok(HasilAturan::VersiUsang);
        }
        sqlx::query(
            "WITH upd AS (
                 UPDATE aturan_ews SET ambang_waspada = $2, ambang_siaga = $3, ambang_kritis = $4, jendela_hari = $5,
                        cooldown_jam = $6, kanal = $7, aktif = $8, keterangan = $9, versi = versi + 1,
                        diubah_oleh_id = $10, diubah_pada = now()
                  WHERE id = $1 RETURNING *
             )
             INSERT INTO aturan_ews_riwayat (aturan_id, versi, ambang_waspada, ambang_siaga, ambang_kritis,
                                             jendela_hari, cooldown_jam, kanal, aktif, keterangan, diubah_oleh_id)
             SELECT id, versi, ambang_waspada, ambang_siaga, ambang_kritis, jendela_hari, cooldown_jam, kanal, aktif,
                    keterangan, diubah_oleh_id FROM upd",
        )
        .bind(id)
        .bind(u.ambang.waspada)
        .bind(u.ambang.siaga)
        .bind(u.ambang.kritis)
        .bind(u.jendela_hari)
        .bind(u.cooldown_jam)
        .bind(&u.kanal)
        .bind(u.aktif)
        .bind(&u.keterangan)
        .bind(aktor)
        .execute(&mut *tx)
        .await
        .map_err(|e| map_db("aturan_ubah", e))?;
        let sesudah: Value = sqlx::query_scalar(&format!(
            "SELECT to_jsonb(x) FROM (SELECT {KOLOM_ATURAN} FROM aturan_ews t
               LEFT JOIN komoditas k ON k.kode = t.komoditas_kode WHERE t.id = $1) x"
        ))
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_db("aturan_baca", e))?;
        let audit = AuditWriteEvent {
            sebelum: Some(sebelum),
            sesudah: Some(sesudah.clone()),
            ..AuditWriteEvent::baru(Some(aktor), "UBAH_ATURAN_EWS", "aturan_ews", id.to_string())
        };
        record_audit_tx(&mut tx, &audit.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("aturan_commit", e))?;
        Ok(HasilAturan::Tersimpan(sesudah))
    }

    // ── Evaluation ──────────────────────────────────────────────────────────

    /// Measure every active rule at `kini`. A rule that cannot be measured is counted and does not stop the others.
    pub async fn evaluasi_ews(&self, kini: DateTime<Utc>) -> Result<HasilEvaluasi, KernelError> {
        let aturan = self.aturan_aktif().await?;
        let hari_ini = kernel::waktu::hari_wib(kini);
        let mut hasil = HasilEvaluasi { aturan: aturan.len(), ..HasilEvaluasi::default() };
        // The most specific rule of a kind decides; a general rule only covers what is left.
        let mut terukur = HashSet::new();
        // An unreadable calendar only costs the context, never the alert.
        let kalender = self.kalender_dekat(kini).await.unwrap_or_else(|err| {
            tracing::warn!(error = %err, "ews: Kalender Aceh tidak terbaca");
            Vec::new()
        });
        for a in &aturan {
            let ukuran = match self.ukur(a, kini).await {
                Ok(u) => u,
                Err(err) => {
                    tracing::error!(aturan = a.id, error = %err, "ews: aturan gagal diukur");
                    hasil.galat += 1;
                    continue;
                }
            };
            for mut p in ukuran {
                if !terukur.insert(dedup_key(a.jenis, &p)) {
                    continue;
                }
                hasil.diukur += 1;
                if a.jenis == Jenis::LonjakanHarga
                    && p.rincian.is_object()
                    && let Some(e) = kalender.iter().find(|e| e.berlaku(&p))
                {
                    p.rincian["kalender"] = json!(konteks_kalender(&e.nama, e.mulai, hari_ini));
                }
                let Some(alert) = susun(a.jenis, &a.ambang, a.jendela_hari, &p) else { continue };
                match self.terapkan(a, &alert, kini).await {
                    Ok(Penulisan::Dibuat(p)) => {
                        hasil.dibuat += 1;
                        hasil.peristiwa.push(p);
                    }
                    Ok(Penulisan::Dinaikkan(p)) => {
                        hasil.dinaikkan += 1;
                        hasil.peristiwa.push(p);
                    }
                    Ok(Penulisan::Dilewati) => hasil.dilewati += 1,
                    Ok(Penulisan::Diredam) => hasil.diredam += 1,
                    Err(err) => {
                        tracing::error!(aturan = a.id, kunci = %alert.dedup_key, error = %err, "ews: alert gagal ditulis");
                        hasil.galat += 1;
                    }
                }
            }
        }
        Ok(hasil)
    }

    /// Meugang, big days and kenduri under way or starting within a week, nearest first.
    async fn kalender_dekat(&self, kini: DateTime<Utc>) -> Result<Vec<PeristiwaDekat>, KernelError> {
        sqlx::query_as(
            "WITH h AS (SELECT ($1 AT TIME ZONE 'Asia/Jakarta')::date AS hari)
             SELECT p.nama, p.tanggal_mulai AS mulai,
                    ARRAY(SELECT w.kabupaten_kode::text FROM kalender_peristiwa_wilayah w
                           WHERE w.peristiwa_id = p.id) AS kabupaten,
                    ARRAY(SELECT k.komoditas_kode::text FROM kalender_peristiwa_komoditas k
                           WHERE k.peristiwa_id = p.id) AS komoditas
               FROM kalender_peristiwa p CROSS JOIN h
              WHERE p.status = 'DISETUJUI' AND p.diketahui_pada <= h.hari
                AND p.tanggal_mulai <= h.hari + 7 AND p.tanggal_selesai >= h.hari
                AND (p.seri_kode LIKE 'MEUGANG\\_%'
                     OR p.seri_kode IN ('RAMADAN', 'IDULFITRI', 'IDULADHA', 'KENDURI_MAULID', 'NATAL'))
              ORDER BY (p.seri_kode LIKE 'MEUGANG\\_%') DESC, GREATEST(p.tanggal_mulai - h.hari, 0), p.tanggal_mulai DESC",
        )
        .bind(kini)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("ews_kalender", e))
    }

    async fn aturan_aktif(&self) -> Result<Vec<AturanAktif>, KernelError> {
        let rows = sqlx::query(
            "SELECT id, kode, jenis::text AS jenis, ambang_waspada, ambang_siaga, ambang_kritis, jendela_hari,
                    cooldown_jam, komoditas_kode, kabupaten_kode::text AS kabupaten_kode
               FROM aturan_ews WHERE aktif ORDER BY (komoditas_kode IS NULL), (kabupaten_kode IS NULL), id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("aturan_aktif", e))?;
        Ok(rows
            .into_iter()
            .filter_map(|r| {
                let kode: Option<String> = r.get("kode");
                let jenis: String = r.get("jenis");
                let Some(jenis) = Jenis::parse(&jenis) else {
                    tracing::warn!(aturan = kode, jenis, "ews: jenis aturan belum punya pengukuran");
                    return None;
                };
                Some(AturanAktif {
                    id: r.get("id"),
                    kode,
                    jenis,
                    ambang: Ambang {
                        waspada: r.get("ambang_waspada"),
                        siaga: r.get("ambang_siaga"),
                        kritis: r.get("ambang_kritis"),
                    },
                    jendela_hari: r.get("jendela_hari"),
                    cooldown_jam: r.get("cooldown_jam"),
                    komoditas: r.get("komoditas_kode"),
                    kabupaten: r.get("kabupaten_kode"),
                })
            })
            .collect())
    }

    async fn ukur(&self, a: &AturanAktif, kini: DateTime<Utc>) -> Result<Vec<Pengukuran>, KernelError> {
        let sql = match a.jenis {
            Jenis::LonjakanHarga => SQL_LONJAKAN,
            Jenis::KelangkaanStok => SQL_STOK,
            Jenis::AnomaliCuaca => SQL_CUACA,
            Jenis::DeviasiPrediksi => SQL_DEVIASI,
            Jenis::GangguanLogistik => SQL_JALAN,
            Jenis::AnomaliData => SQL_ANOMALI,
        };
        let q = sqlx::query(sql).bind(&a.komoditas).bind(&a.kabupaten).bind(kini).bind(a.jendela_hari);
        let q = match a.jenis {
            Jenis::LonjakanHarga => q.bind(HARI_HARGA_RESMI_SEGAR),
            Jenis::AnomaliData => q.bind(SKOR_MENCURIGAKAN).bind(MIN_ENTRI_ANOMALI),
            Jenis::DeviasiPrediksi => {
                let (siklus, tampil): (Vec<&str>, Vec<&str>) = prediksi::komoditas::pasangan().unzip();
                q.bind(siklus).bind(tampil)
            }
            _ => q,
        };
        let rows = q.fetch_all(&self.pool).await.map_err(|e| map_db(a.jenis.kode(), e))?;
        Ok(rows
            .into_iter()
            .map(|r| Pengukuran {
                komoditas_kode: r.get("komoditas_kode"),
                komoditas_nama: r.get("komoditas_nama"),
                satuan_komoditas: r.get("satuan_komoditas"),
                kabupaten_kode: r.get("kabupaten_kode"),
                kabupaten_nama: r.get("kabupaten_nama"),
                nilai: r.get("nilai"),
                terbaru: r.get("terbaru"),
                sumber_data: r.get("sumber_data"),
                rincian: r.get("rincian"),
            })
            .collect())
    }

    /// Create the alert, raise the open one of the same condition, or leave things as they are.
    async fn terapkan(&self, a: &AturanAktif, b: &AlertBaru, kini: DateTime<Utc>) -> Result<Penulisan, KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("alert_begin", e))?;
        let aktif: Option<(i64, String, String)> = sqlx::query_as(
            "SELECT id, severity::text, status::text FROM ews_alert WHERE dedup_key = $1 AND status <> 'SELESAI' FOR UPDATE",
        )
        .bind(&b.dedup_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| map_db("alert_aktif", e))?;

        let (id, dinaikkan) = if let Some((id, tingkat_lama, status)) = aktif {
            if Tingkat::parse(&tingkat_lama) >= Some(b.tingkat) {
                return Ok(Penulisan::Dilewati);
            }
            naikkan(&mut tx, a, b, id, &tingkat_lama, &status, kini).await?;
            (id, true)
        } else {
            if b.tingkat.bisa_diredam() && self.sedang_diredam(&mut tx, a, b, kini).await? {
                return Ok(Penulisan::Diredam);
            }
            // Nothing is returned when another instance wrote the same condition a moment earlier.
            let Some(id) = simpan_baru(&mut tx, a, b, kini).await? else { return Ok(Penulisan::Dilewati) };
            (id, false)
        };

        let peristiwa = catat_event(&mut tx, id).await?;
        antrekan_notifikasi(&mut tx, id, kini, dinaikkan && b.tingkat == Tingkat::Kritis).await?;
        if b.tingkat >= Tingkat::Siaga {
            picu_tindak_lanjut(&mut tx, id, b.tingkat.kode(), &b.judul).await?;
        }
        let audit = AuditWriteEvent {
            sesudah: Some(json!({ "severity": b.tingkat.kode(), "nilai": b.nilai, "dedup_key": b.dedup_key })),
            metadata: Some(json!({ "aturan": a.kode, "aturan_id": a.id, "sumber": SUMBER_MESIN })),
            ..AuditWriteEvent::baru(
                None,
                if dinaikkan { "NAIK_TINGKAT" } else { "BUAT_OTOMATIS" },
                "ews_alert",
                id.to_string(),
            )
        };
        record_audit_tx(&mut tx, &audit).await?;
        tx.commit().await.map_err(|e| map_db("alert_commit", e))?;
        Ok(if dinaikkan { Penulisan::Dinaikkan(peristiwa) } else { Penulisan::Dibuat(peristiwa) })
    }

    async fn sedang_diredam(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        a: &AturanAktif,
        b: &AlertBaru,
        kini: DateTime<Utc>,
    ) -> Result<bool, KernelError> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM ews_alert WHERE dedup_key = $1 AND status = 'SELESAI'
                               AND COALESCE(selesai_pada, dibuat_pada) > $2)",
        )
        .bind(&b.dedup_key)
        .bind(kini - Duration::hours(i64::from(a.cooldown_jam)))
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| map_db("alert_peredaman", e))
    }

    // ── Notifications ───────────────────────────────────────────────────────

    /// Stored preferences of a user; a channel without a row keeps the default (active, from `SIAGA`).
    pub async fn get_ews_preferensi(&self, user_id: Uuid) -> Result<Vec<(String, String, bool)>, KernelError> {
        sqlx::query_as("SELECT kanal, severity_min::text, aktif FROM preferensi_notifikasi WHERE pengguna_id = $1")
            .bind(user_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("get_ews_pref", e))
    }

    pub async fn simpan_ews_preferensi_tx(
        &self,
        user_id: Uuid,
        prefs: &[(String, String, bool)],
        principal: Option<&Principal>,
    ) -> Result<(), KernelError> {
        let mut tx = self.pool.begin().await.map_err(|e| map_db("pref_begin", e))?;
        for (kanal, severity_min, aktif) in prefs {
            sqlx::query(
                "INSERT INTO preferensi_notifikasi (pengguna_id, kanal, severity_min, aktif, diubah_pada)
                 VALUES ($1, $2, $3::severity, $4, now())
                 ON CONFLICT (pengguna_id, kanal) DO UPDATE
                    SET severity_min = EXCLUDED.severity_min, aktif = EXCLUDED.aktif, diubah_pada = now()",
            )
            .bind(user_id)
            .bind(kanal)
            .bind(severity_min)
            .bind(aktif)
            .execute(&mut *tx)
            .await
            .map_err(|e| map_db("simpan_ews_pref", e))?;
        }
        let audit = AuditWriteEvent {
            sesudah: Some(json!(prefs.iter().map(|(k, s, a)| json!({ "kanal": k, "severity_min": s, "aktif": a })).collect::<Vec<_>>())),
            ..AuditWriteEvent::baru(Some(user_id), "UBAH_PREFERENSI_NOTIFIKASI", "preferensi_notifikasi", user_id.to_string())
        };
        record_audit_tx(&mut tx, &audit.with_principal(principal)).await?;
        tx.commit().await.map_err(|e| map_db("pref_commit", e))
    }

    /// Queue deliveries that are due and hold them for `sewa`, so another worker does not send them too.
    pub async fn klaim_notifikasi_ews(&self, limit: i64, sewa: Duration) -> Result<Vec<PesanEws>, KernelError> {
        let rows = sqlx::query(
            "WITH tempo AS (
                 SELECT id FROM ews_notifikasi WHERE status = 'MENUNGGU' AND jadwal_berikut <= now()
                  ORDER BY jadwal_berikut, id LIMIT $1 FOR UPDATE SKIP LOCKED
             ), klaim AS (
                 UPDATE ews_notifikasi n SET jadwal_berikut = now() + $2 * interval '1 second'
                   FROM tempo WHERE n.id = tempo.id
              RETURNING n.id, n.alert_id, n.pengguna_id, n.kanal, n.tujuan, n.percobaan
             )
             SELECT k.*, a.severity::text AS severity, a.judul, a.pesan
               FROM klaim k JOIN ews_alert a ON a.id = k.alert_id ORDER BY k.id",
        )
        .bind(limit)
        .bind(sewa.num_seconds() as f64)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("klaim_notifikasi", e))?;
        Ok(rows
            .into_iter()
            .map(|r| PesanEws {
                id: r.get("id"),
                alert_id: r.get("alert_id"),
                pengguna_id: r.get("pengguna_id"),
                kanal: r.get("kanal"),
                tujuan: r.get("tujuan"),
                percobaan: r.get("percobaan"),
                severity: r.get("severity"),
                judul: r.get("judul"),
                isi: r.get("pesan"),
            })
            .collect())
    }

    /// Record a delivery attempt; returns the stored status.
    pub async fn tandai_notifikasi_ews(&self, p: &PesanEws, hasil: &HasilKirim) -> Result<&'static str, KernelError> {
        let ke = p.percobaan + 1;
        let (status, galat) = match hasil {
            HasilKirim::Terkirim => ("TERKIRIM", None),
            HasilKirim::Dicatat(g) => ("DICATAT", Some(g)),
            HasilKirim::Gagal(g) if ke >= MAKS_PERCOBAAN_NOTIFIKASI => ("GAGAL", Some(g)),
            HasilKirim::Gagal(g) => ("MENUNGGU", Some(g)),
        };
        // 1, 2, 4, 8 minutes.
        let tunda_detik = 60.0 * f64::from(1_i32 << p.percobaan.clamp(0, 6));
        sqlx::query(
            "UPDATE ews_notifikasi
                SET status = $2, percobaan = $3, galat = left($4, 500),
                    jadwal_berikut = CASE WHEN $2 = 'MENUNGGU' THEN now() + $5 * interval '1 second' ELSE jadwal_berikut END,
                    dikirim_pada = CASE WHEN $2 = 'TERKIRIM' THEN now() ELSE dikirim_pada END
              WHERE id = $1",
        )
        .bind(p.id)
        .bind(status)
        .bind(ke)
        .bind(galat)
        .bind(tunda_detik)
        .execute(&self.pool)
        .await
        .map_err(|e| map_db("tandai_notifikasi", e))?;
        Ok(status)
    }

    pub async fn upsert_push_subscription(
        &self,
        user_id: Uuid,
        endpoint: &str,
        p256dh: &str,
        auth: &str,
    ) -> Result<(), KernelError> {
        sqlx::query(
            "INSERT INTO langganan_push (pengguna_id, endpoint, p256dh, auth, dibuat_pada)
             VALUES ($1, $2, $3, $4, now())
             ON CONFLICT (endpoint) DO UPDATE
                SET pengguna_id = EXCLUDED.pengguna_id, p256dh = EXCLUDED.p256dh, auth = EXCLUDED.auth",
        )
        .bind(user_id)
        .bind(endpoint)
        .bind(p256dh)
        .bind(auth)
        .execute(&self.pool)
        .await
        .map(|_| ())
        .map_err(|e| map_db("upsert_push", e))
    }

    pub async fn delete_push_subscription(&self, user_id: Uuid, endpoint: &str) -> Result<bool, KernelError> {
        sqlx::query("DELETE FROM langganan_push WHERE pengguna_id = $1 AND endpoint = $2")
            .bind(user_id)
            .bind(endpoint)
            .execute(&self.pool)
            .await
            .map(|r| r.rows_affected() > 0)
            .map_err(|e| map_db("delete_push", e))
    }

    /// The push service answered 404 or 410: the browser dropped this subscription for good.
    pub async fn delete_expired_push_subscription(&self, endpoint: &str) -> Result<u64, KernelError> {
        sqlx::query("DELETE FROM langganan_push WHERE endpoint = $1")
            .bind(endpoint)
            .execute(&self.pool)
            .await
            .map(|r| r.rows_affected())
            .map_err(|e| map_db("delete_expired_push", e))
    }

    /// `(endpoint, p256dh, auth)` of every device of a user.
    pub async fn list_push_subscriptions(&self, user_id: Uuid) -> Result<Vec<(String, String, String)>, KernelError> {
        sqlx::query_as("SELECT endpoint, p256dh, auth FROM langganan_push WHERE pengguna_id = $1 ORDER BY id")
            .bind(user_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("list_push", e))
    }
}

/// An event of Kalender Aceh near the day of evaluation.
#[derive(sqlx::FromRow)]
struct PeristiwaDekat {
    nama: String,
    mulai: NaiveDate,
    kabupaten: Vec<String>,
    komoditas: Vec<String>,
}

impl PeristiwaDekat {
    fn berlaku(&self, p: &Pengukuran) -> bool {
        let cocok = |daftar: &[String], kode: &Option<String>| {
            daftar.is_empty() || kode.as_ref().is_some_and(|k| daftar.contains(k))
        };
        cocok(&self.kabupaten, &p.kabupaten_kode) && cocok(&self.komoditas, &p.komoditas_kode)
    }
}

fn aksi_audit(aksi: AksiAlert) -> &'static str {
    aksi.penutupan().unwrap_or(aksi.ke())
}

/// Add the alert to the live stream and return the change to publish after the commit.
async fn catat_event(tx: &mut Transaction<'_, Postgres>, alert_id: i64) -> Result<PeristiwaEws, KernelError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(KUNCI_EVENT)
        .execute(&mut **tx)
        .await
        .map_err(|e| map_db("kunci_event_ews", e))?;
    let event_id: i64 = sqlx::query_scalar("INSERT INTO ews_event (alert_id) VALUES ($1) RETURNING id")
        .bind(alert_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| map_db("catat_event_ews", e))?;
    let alert: Value =
        sqlx::query_scalar(&format!("SELECT to_jsonb(x) FROM (SELECT {KOLOM_ALERT} FROM {GABUNG_ALERT} WHERE a.id = $1) x"))
            .bind(alert_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| map_db("baca_event_ews", e))?;
    Ok(json!({ "event_id": event_id, "alert": alert }))
}

/// `EwsAlertTriggered` for the intervention card and the cycle evaluation. The id is derived from the alert and its
/// level, so repeating it changes nothing, while a raise to a higher level is a new event.
pub(crate) async fn picu_tindak_lanjut(
    tx: &mut Transaction<'_, Postgres>,
    alert_id: i64,
    tingkat: &str,
    judul: &str,
) -> Result<(), KernelError> {
    let jenis = if tingkat == "KRITIS" { "ews-alert-kritis" } else { "ews-alert" };
    let payload = json!({ "alert_id": alert_id, "severity": tingkat, "judul": judul });
    let event_id = deterministic_event_uuid(jenis, alert_id);
    enqueue_outbox_tx(tx, event_id, "EwsAlertTriggered", "ews_alert", &alert_id.to_string(), &payload, 5).await
}

async fn simpan_baru(
    tx: &mut Transaction<'_, Postgres>,
    a: &AturanAktif,
    b: &AlertBaru,
    kini: DateTime<Utc>,
) -> Result<Option<i64>, KernelError> {
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO ews_alert (kode, severity, jenis, judul, pesan, komoditas_kode, kabupaten_kode, nilai, nilai_ambang,
                                satuan_nilai, skor_dampak, sumber, sumber_data, dibuat_pada, aturan_id, dedup_key, meta)
         VALUES ('EWS-' || nextval('ews_alert_kode_seq'), $1::severity, $2::jenis_ews, $3, $4, $5, $6, $7, $8, $9, $10,
                 $11, $12, $13, $14, $15, $16)
         ON CONFLICT (dedup_key) WHERE dedup_key IS NOT NULL AND status <> 'SELESAI' DO NOTHING
         RETURNING id",
    )
    .bind(b.tingkat.kode())
    .bind(b.jenis.kode())
    .bind(&b.judul)
    .bind(&b.pesan)
    .bind(&b.komoditas_kode)
    .bind(&b.kabupaten_kode)
    .bind(b.nilai)
    .bind(b.nilai_ambang)
    .bind(b.satuan_nilai)
    .bind(b.skor_dampak)
    .bind(SUMBER_MESIN)
    .bind(&b.sumber_data)
    .bind(kini)
    .bind(a.id)
    .bind(&b.dedup_key)
    .bind(&b.meta)
    .fetch_optional(&mut **tx)
    .await
    .map_err(|e| map_db("alert_simpan", e))?;
    if let Some(id) = id {
        catat_riwayat(tx, id, None, "BARU", kini, "Dibuat oleh rule engine").await?;
    }
    Ok(id)
}

/// A critical condition starts over as `BARU`: earlier follow-up was for a lower level and stays in the history.
async fn naikkan(
    tx: &mut Transaction<'_, Postgres>,
    a: &AturanAktif,
    b: &AlertBaru,
    id: i64,
    tingkat_lama: &str,
    status: &str,
    kini: DateTime<Utc>,
) -> Result<(), KernelError> {
    let status_baru = if b.tingkat == Tingkat::Kritis { "BARU" } else { status };
    let dibuka = status_baru != status;
    sqlx::query(
        "UPDATE ews_alert
            SET severity = $2::severity, judul = $3, pesan = $4, nilai = $5, nilai_ambang = $6, skor_dampak = $7,
                aturan_id = $8, sumber_data = $9, meta = $10, status = $11::status_ews,
                diakui_oleh_id = CASE WHEN $12 THEN NULL ELSE diakui_oleh_id END,
                diakui_pada = CASE WHEN $12 THEN NULL ELSE diakui_pada END,
                dieskalasi_oleh_id = CASE WHEN $12 THEN NULL ELSE dieskalasi_oleh_id END,
                dieskalasi_pada = CASE WHEN $12 THEN NULL ELSE dieskalasi_pada END
          WHERE id = $1",
    )
    .bind(id)
    .bind(b.tingkat.kode())
    .bind(&b.judul)
    .bind(&b.pesan)
    .bind(b.nilai)
    .bind(b.nilai_ambang)
    .bind(b.skor_dampak)
    .bind(a.id)
    .bind(&b.sumber_data)
    .bind(&b.meta)
    .bind(status_baru)
    .bind(dibuka)
    .execute(&mut **tx)
    .await
    .map_err(|e| map_db("alert_naikkan", e))?;
    let mut catatan = format!("Tingkat naik dari {tingkat_lama} ke {}", b.tingkat.kode());
    if dibuka {
        catatan += "; dibuka kembali untuk ditindaklanjuti";
    }
    catat_riwayat(tx, id, Some(status), status_baru, kini, &catatan).await
}

async fn catat_riwayat(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    dari: Option<&str>,
    ke: &str,
    kini: DateTime<Utc>,
    catatan: &str,
) -> Result<(), KernelError> {
    sqlx::query(
        "INSERT INTO ews_riwayat (alert_id, dari, ke, waktu, catatan) VALUES ($1, $2::status_ews, $3::status_ews, $4, $5)",
    )
    .bind(id)
    .bind(dari)
    .bind(ke)
    .bind(kini)
    .bind(catatan)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| map_db("alert_riwayat", e))
}

/// Queue the rule's channels for every active user who may acknowledge alerts. A critical alert reaches them whatever
/// their preference; `ulang` sends it again to users already notified about the lower level.
async fn antrekan_notifikasi(
    tx: &mut Transaction<'_, Postgres>,
    alert_id: i64,
    kini: DateTime<Utc>,
    ulang: bool,
) -> Result<(), KernelError> {
    sqlx::query(
        "INSERT INTO ews_notifikasi (alert_id, pengguna_id, kanal, tujuan, jadwal_berikut)
         SELECT a.id, u.id, k.kanal, CASE k.kanal WHEN 'EMAIL' THEN u.email ELSE u.id::text END, $2
           FROM ews_alert a JOIN aturan_ews r ON r.id = a.aturan_id CROSS JOIN LATERAL unnest(r.kanal) AS k(kanal)
           JOIN pengguna u ON u.status = 'AKTIF' AND (
                EXISTS (SELECT 1 FROM role_permissions rp WHERE rp.role_kunci = u.peran AND rp.permission_nama = 'ews.akui')
                OR EXISTS (SELECT 1 FROM user_permissions up WHERE up.pengguna_id = u.id AND up.permission_nama = 'ews.akui'
                              AND (up.berlaku_sampai IS NULL OR up.berlaku_sampai > now())))
           LEFT JOIN preferensi_notifikasi p ON p.pengguna_id = u.id AND p.kanal = k.kanal
          WHERE a.id = $1 AND k.kanal IN ('EMAIL', 'PUSH')
            AND (a.severity = 'KRITIS' OR (COALESCE(p.aktif, true) AND a.severity >= COALESCE(p.severity_min, 'SIAGA')))
         ON CONFLICT (alert_id, pengguna_id, kanal) DO UPDATE
            SET status = 'MENUNGGU', percobaan = 0, jadwal_berikut = EXCLUDED.jadwal_berikut, dikirim_pada = NULL, galat = NULL
          WHERE $3 AND ews_notifikasi.status <> 'MENUNGGU'",
    )
    .bind(alert_id)
    .bind(kini)
    .bind(ulang)
    .execute(&mut **tx)
    .await
    .map(|_| ())
    .map_err(|e| map_db("antrekan_notifikasi", e))
}

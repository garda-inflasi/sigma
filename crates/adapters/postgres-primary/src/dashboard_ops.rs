//! Operational dashboard: KPI facts, heatmap, field activity, price comparison, weather, producers, stock and movements.
//!
//! Every read takes [`Wilayah`], the regencies the caller may see after their own filter, and answers in the shape of
//! the web types. Stock and movements are one statement each, so their totals and details come from one snapshot.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, FixedOffset, NaiveDate, Utc};
use dashboard::kpi::{Dasar, FaktaKpi, TargetKpi};
use dashboard::saringan::Saringan;
use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::Row;

use crate::ops_05_10::PgOps0510;
use crate::ops_secondary::CakupanPeran;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

/// Days of the producer, movement, activity and comparison windows, today included.
const HARI_JENDELA: i64 = 7;
/// Difference between field and official price that still counts as agreement.
const BATAS_SELISIH_PCT: f64 = 10.0;
const MAKS_PEMBANDING: usize = 20;
/// Weather older than this is not shown as current.
const HARI_CUACA: i64 = 3;
/// Lots expiring within this many days, and lots at least this risky, are flagged.
const HARI_KEDALUWARSA: i64 = 7;
const RISIKO_TINGGI: f64 = 0.6;
/// Province row of the food balance.
const WILAYAH_PROVINSI: &str = "11";

/// Consumer prices both SP2KP and PIHPS published for the same day, commodity and regency. Parameters: `$1` regency or
/// null, `$3` and `$4` the first and last day.
const PASANGAN_RESMI: &str = "SELECT a.tanggal, a.komoditas_kode, a.kabupaten_kode, a.harga AS harga_sp2kp, b.harga AS harga_pihps,
        ROUND((a.harga - b.harga) / b.harga * 100, 1) AS selisih_pct
   FROM harga_eksternal a
   JOIN harga_eksternal b USING (komoditas_kode, kabupaten_kode, tanggal, tipe)
  WHERE a.sumber_id = (SELECT id FROM sumber_data WHERE kode = 'SRC-SP2KP')
    AND b.sumber_id = (SELECT id FROM sumber_data WHERE kode = 'SRC-BI')
    AND a.tipe = 'KONSUMEN' AND b.harga > 0 AND a.tanggal BETWEEN $3 AND $4
    AND ($1::text IS NULL OR a.kabupaten_kode = $1)";

/// Regencies a read may touch: all of them, or one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wilayah(Option<String>);

impl Wilayah {
    /// Combines the caller's scope with their filter; `None` when nothing is left to see.
    pub fn irisi(cakupan: &CakupanPeran, saringan: Option<&str>) -> Option<Self> {
        match (cakupan.semua, cakupan.kabupaten_kode.as_deref(), saringan) {
            (true, _, f) => Some(Self(f.map(str::to_string))),
            (false, Some(kab), f) if f.is_none_or(|f| f == kab) => Some(Self(Some(kab.to_string()))),
            _ => None,
        }
    }

    pub fn kode(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

/// Midnight in Aceh at the start of `hari`.
fn awal_hari(hari: NaiveDate) -> DateTime<Utc> {
    let wib = FixedOffset::east_opt(dashboard::WIB_OFFSET_SECS).expect("valid UTC+7 offset");
    hari.and_time(chrono::NaiveTime::MIN).and_local_timezone(wib).unwrap().with_timezone(&Utc)
}

impl PgOps0510 {
    /// Daily facts for the KPI cards. `waspada` counts different commodities, and capacity (rows without a commodity)
    /// stays whole when one commodity is chosen.
    pub async fn dashboard_fakta_kpi(
        &self,
        w: &Wilayah,
        komoditas: Option<&str>,
        dari: NaiveDate,
        sampai: NaiveDate,
    ) -> Result<Vec<FaktaKpi>, KernelError> {
        let rows = sqlx::query(
            "SELECT indikator, tanggal,
                    CASE indikator
                         WHEN 'waspada' THEN COUNT(DISTINCT komoditas_kode) FILTER (WHERE pembilang > 0)::float8
                         ELSE COALESCE(SUM(pembilang), 0)::float8 END AS pembilang,
                    COALESCE(SUM(penyebut), 0)::float8 AS penyebut
               FROM mv_kpi_operasional
              WHERE tanggal BETWEEN $3 AND $4 AND ($1::text IS NULL OR kabupaten_kode = $1)
                AND ($2::text IS NULL OR komoditas_kode = $2 OR komoditas_kode = '')
              GROUP BY indikator, tanggal",
        )
        .bind(w.kode())
        .bind(komoditas)
        .bind(dari)
        .bind(sampai)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_kpi", e))?;
        Ok(rows
            .into_iter()
            .map(|r| FaktaKpi {
                indikator: r.get("indikator"),
                tanggal: r.get("tanggal"),
                pembilang: r.get("pembilang"),
                penyebut: r.get("penyebut"),
            })
            .collect())
    }

    /// What was recorded at all between two days, in the whole province: a regency without entries on a day others
    /// report is a real zero.
    pub async fn dashboard_dasar(&self, dari: NaiveDate, sampai: NaiveDate) -> Result<Dasar, KernelError> {
        let (lapangan, stok): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS (SELECT 1 FROM entri_harga WHERE status NOT IN ('DRAF', 'KONFLIK') AND dicatat_pada >= $1 AND dicatat_pada < $2),
                    EXISTS (SELECT 1 FROM stok_cold_storage)",
        )
        .bind(awal_hari(dari))
        .bind(awal_hari(sampai + Duration::days(1)))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_dasar", e))?;
        Ok(Dasar { lapangan, stok })
    }

    /// Facts of published prices per publication day, under the ids of the price cards: prices published (`entri`),
    /// SP2KP and PIHPS prices that agree (`validasi`), and commodities more than 7% above their average of the seven
    /// days before (`waspada`, the rule of `mv_kpi_operasional`).
    pub async fn dashboard_fakta_resmi(
        &self,
        w: &Wilayah,
        komoditas: Option<&str>,
        dari: NaiveDate,
        sampai: NaiveDate,
    ) -> Result<Vec<FaktaKpi>, KernelError> {
        let sql = format!(
            "WITH per_sumber AS (
                 SELECT h.tanggal, h.komoditas_kode, h.kabupaten_kode, s.kode, h.harga,
                        AVG(h.harga) OVER (PARTITION BY h.komoditas_kode, h.kabupaten_kode, s.kode ORDER BY h.tanggal
                            RANGE BETWEEN INTERVAL '7 days' PRECEDING AND INTERVAL '1 day' PRECEDING) AS basis
                   FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
                  WHERE h.tipe = 'KONSUMEN' AND h.harga > 0 AND h.tanggal BETWEEN $3::date - 7 AND $4
                    AND ($1::text IS NULL OR h.kabupaten_kode = $1) AND ($2::text IS NULL OR h.komoditas_kode = $2)
             ), harga AS (
                 SELECT DISTINCT ON (tanggal, komoditas_kode, kabupaten_kode) * FROM per_sumber
                  ORDER BY tanggal, komoditas_kode, kabupaten_kode, {}
             ), pasangan AS ({PASANGAN_RESMI})
             SELECT 'entri' AS indikator, tanggal, COUNT(*)::float8 AS pembilang, 0::float8 AS penyebut
               FROM harga WHERE tanggal >= $3 GROUP BY tanggal
             UNION ALL
             SELECT 'waspada', tanggal, COUNT(DISTINCT komoditas_kode) FILTER (WHERE basis > 0 AND harga > basis * 1.07)::float8, 0
               FROM harga WHERE tanggal >= $3 GROUP BY tanggal
             UNION ALL
             SELECT 'validasi', tanggal, COUNT(*) FILTER (WHERE abs(selisih_pct) <= $5)::float8, COUNT(*)::float8
               FROM pasangan WHERE $2::text IS NULL OR komoditas_kode = $2 GROUP BY tanggal",
            urut_sumber!("kode", "tanggal", "tanggal")
        );
        let rows: Vec<(String, NaiveDate, f64, f64)> = sqlx::query_as(&sql)
            .bind(w.kode())
            .bind(komoditas)
            .bind(dari)
            .bind(sampai)
            .bind(BATAS_SELISIH_PCT)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("dashboard_fakta_resmi", e))?;
        Ok(rows
            .into_iter()
            .map(|(indikator, tanggal, pembilang, penyebut)| FaktaKpi { indikator, tanggal, pembilang, penyebut })
            .collect())
    }

    /// Latest target of each indicator that already applies on `tanggal`.
    pub async fn dashboard_target_kpi(&self, tanggal: NaiveDate) -> Result<Vec<TargetKpi>, KernelError> {
        let rows: Vec<(String, f64, String)> = sqlx::query_as(
            "SELECT DISTINCT ON (indikator) indikator, target, arah FROM target_kpi
              WHERE periode_mulai <= $1 ORDER BY indikator, periode_mulai DESC",
        )
        .bind(tanggal)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_target_kpi", e))?;
        Ok(rows
            .into_iter()
            .map(|(indikator, target, arah)| TargetKpi { indikator, target, turun: arah == "TURUN" })
            .collect())
    }

    /// Latest price (at most three days old on the last day) against the average of the seven days before it. Official
    /// prices fill the cells without field data, each compared within one source; `perubahan_30_hari` is the change the
    /// summary page and the map show for the same pair.
    pub async fn dashboard_heatmap(&self, w: &Wilayah, s: &Saringan) -> Result<Value, KernelError> {
        let sejak = s.sampai - Duration::days(3);
        let sejak = if s.periode { sejak.max(s.dari) } else { sejak };
        let mut sel: Vec<Value> = sqlx::query_scalar(concat!(
            "WITH harga AS (
                 SELECT komoditas_kode, kabupaten_kode, tanggal, rata_rata AS harga, jumlah AS bobot, 'LAPANGAN' AS kode
                   FROM agregat_harga_harian WHERE tipe = 'KONSUMEN' AND tanggal BETWEEN $3::date - 10 AND $3
                 UNION ALL
                 SELECT h.komoditas_kode, h.kabupaten_kode, h.tanggal, h.harga, 1, s.kode
                   FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
                  WHERE h.tipe = 'KONSUMEN' AND h.harga > 0 AND h.tanggal BETWEEN $3::date - 10 AND $3
             ), tersaring AS (
                 SELECT * FROM harga WHERE ($1::text IS NULL OR kabupaten_kode = $1) AND ($2::text IS NULL OR komoditas_kode = $2)
             ), terakhir AS (
                 SELECT DISTINCT ON (kode, komoditas_kode, kabupaten_kode) * FROM tersaring
                  WHERE tanggal >= $4 ORDER BY kode, komoditas_kode, kabupaten_kode, tanggal DESC
             ), sel AS (
                 SELECT t.komoditas_kode, t.kabupaten_kode, t.harga, t.kode, t.tanggal, SUM(b.harga * b.bobot) / SUM(b.bobot) AS basis
                   FROM terakhir t JOIN tersaring b USING (kode, komoditas_kode, kabupaten_kode)
                  WHERE b.tanggal >= t.tanggal - 7 AND b.tanggal < t.tanggal
                  GROUP BY 1, 2, 3, 4, 5
             )
             SELECT to_jsonb(x) FROM (
                 SELECT DISTINCT ON (kabupaten_kode, komoditas_kode) komoditas_kode, kabupaten_kode,
                        ROUND((harga - basis) / basis * 100, 1)::float8 AS delta, harga::float8 AS harga, tanggal,
                        CASE WHEN kode = 'LAPANGAN' THEN 'LAPANGAN' ELSE 'EKSTERNAL' END AS sumber,
                        CASE kode WHEN 'SRC-BI' THEN 'PIHPS' WHEN 'SRC-SP2KP' THEN 'SP2KP' END AS sumber_resmi
                   FROM sel WHERE basis > 0
                  ORDER BY kabupaten_kode, komoditas_kode, kode <> 'LAPANGAN', ",
            urut_sumber!("kode", "tanggal", "$3::date"),
            ") x",
        ))
        .bind(w.kode())
        .bind(&s.komoditas_kode)
        .bind(s.sampai)
        .bind(sejak)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_heatmap", e))?;
        let sebulan: BTreeMap<(String, String), f64> = crate::PgMlTerbitOps::new(self.pool.clone())
            .perubahan_harga(s.sampai)
            .await?
            .into_iter()
            .filter(|p| p.jendela_hari == 30)
            .map(|p| ((p.kabupaten_kode, p.komoditas_kode), p.perubahan_pct))
            .collect();
        for x in &mut sel {
            let teks = |kunci: &str| x[kunci].as_str().unwrap_or_default().to_string();
            let kunci = (teks("kabupaten_kode"), teks("komoditas_kode"));
            x["perubahan_30_hari"] = json!(sebulan.get(&kunci));
        }
        let kode = |kunci: &str| -> Vec<String> {
            let mut v: Vec<String> = sel.iter().filter_map(|s| s[kunci].as_str().map(str::to_string)).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let (kabupaten, komoditas): (Value, Value) = sqlx::query_as(
            "SELECT COALESCE((SELECT jsonb_agg(jsonb_build_object('kode', kode, 'nama', nama) ORDER BY kode)
                                FROM kabupaten WHERE kode = ANY($1)), '[]'),
                    COALESCE((SELECT jsonb_agg(jsonb_build_object('kode', kode, 'nama', nama, 'pilot', pilot) ORDER BY pilot DESC, nama)
                                FROM komoditas WHERE kode = ANY($2)), '[]')",
        )
        .bind(kode("kabupaten_kode"))
        .bind(kode("komoditas_kode"))
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_heatmap_nama", e))?;
        Ok(json!({ "kabupaten": kabupaten, "komoditas": komoditas, "sel": sel }))
    }

    /// Entries of today against the daily target: officers on duty times active commodities.
    pub async fn dashboard_aktivitas_lapangan(&self, w: &Wilayah, hari: NaiveDate) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "WITH petugas AS (
                 SELECT kabupaten_kode, COUNT(*) AS n FROM pengguna
                  WHERE peran = 'OPS_MAHASISWA' AND status = 'AKTIF' AND kabupaten_kode IS NOT NULL
                    AND ($1::text IS NULL OR kabupaten_kode = $1)
                  GROUP BY kabupaten_kode
             ), entri AS (
                 SELECT p.kabupaten_kode, COUNT(*) AS n FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
                  WHERE e.tipe = 'KONSUMEN' AND e.status NOT IN ('DRAF', 'KONFLIK') AND e.dicatat_pada >= $2 AND e.dicatat_pada < $3
                  GROUP BY p.kabupaten_kode
             )
             SELECT to_jsonb(x) FROM (
                 SELECT k.kode AS kabupaten_kode, k.nama AS kabupaten_nama, pt.n AS jumlah_petugas,
                        COALESCE(en.n, 0) AS entri, pt.n * (SELECT COUNT(*) FROM komoditas WHERE status = 'AKTIF') AS target
                   FROM petugas pt JOIN kabupaten k ON k.kode = pt.kabupaten_kode
                   LEFT JOIN entri en ON en.kabupaten_kode = pt.kabupaten_kode
                  ORDER BY k.nama) x",
        )
        .bind(w.kode())
        .bind(awal_hari(hari))
        .bind(awal_hari(hari + Duration::days(1)))
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_aktivitas_lapangan", e))
    }

    /// Work of every active officer: entries of today, rejections and tasks of the window, and what still waits.
    pub async fn dashboard_aktivitas_petugas(
        &self,
        w: Option<&Wilayah>,
        hari: NaiveDate,
        kini: DateTime<Utc>,
    ) -> Result<Value, KernelError> {
        let petugas: Vec<Value> = match w {
            None => Vec::new(),
            Some(w) => sqlx::query_scalar(
                "SELECT to_jsonb(x) FROM (
                     SELECT p.id::text AS id, p.nama, p.kabupaten_kode, kb.nama AS kabupaten_nama,
                            en.entri_hari_ini, (SELECT COUNT(*) FROM komoditas WHERE status = 'AKTIF') AS target_harian,
                            (SELECT COUNT(*) FROM entri_harga e WHERE e.petugas_id = p.id AND e.status = 'DIAJUKAN') AS menunggu_validasi,
                            en.ditolak_jendela,
                            (SELECT MAX(e.dicatat_pada) FROM entri_harga e WHERE e.petugas_id = p.id AND e.status NOT IN ('DRAF', 'KONFLIK')) AS entri_terakhir_pada,
                            tg.tugas_aktif, tg.tugas_selesai, tg.tugas_terlambat
                       FROM pengguna p JOIN kabupaten kb ON kb.kode = p.kabupaten_kode
                      CROSS JOIN LATERAL (
                            SELECT COUNT(*) FILTER (WHERE e.tipe = 'KONSUMEN' AND e.status NOT IN ('DRAF', 'KONFLIK') AND e.dicatat_pada >= $2) AS entri_hari_ini,
                                   COUNT(*) FILTER (WHERE e.status = 'DITOLAK') AS ditolak_jendela
                              FROM entri_harga e
                             WHERE e.petugas_id = p.id AND e.dicatat_pada >= $4 AND e.dicatat_pada < $3) en
                      CROSS JOIN LATERAL (
                            SELECT COUNT(*) FILTER (WHERE t.status = 'SELESAI') AS tugas_selesai,
                                   COUNT(*) FILTER (WHERE t.status <> 'SELESAI' AND t.tenggat < $5) AS tugas_terlambat,
                                   COUNT(*) FILTER (WHERE t.status <> 'SELESAI' AND t.tenggat >= $5) AS tugas_aktif
                              FROM tugas_lapangan t WHERE t.petugas_id = p.id AND t.tenggat >= $4) tg
                      WHERE p.peran = 'OPS_MAHASISWA' AND p.status = 'AKTIF' AND ($1::text IS NULL OR p.kabupaten_kode = $1)
                      ORDER BY kb.nama, lower(p.nama), p.id) x",
            )
            .bind(w.kode())
            .bind(awal_hari(hari))
            .bind(awal_hari(hari + Duration::days(1)))
            .bind(awal_hari(hari - Duration::days(HARI_JENDELA - 1)))
            .bind(kini)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("dashboard_aktivitas_petugas", e))?,
        };
        Ok(json!({ "tanggal": hari, "jendela_hari": HARI_JENDELA, "petugas": petugas }))
    }

    /// Latest day both a field and an official price exist, per commodity and regency; the largest gaps come first.
    /// Without any such pair the two official sources are compared with each other (`jenis` = `ANTAR_SUMBER`, with SP2KP
    /// as `harga_lapangan` and PIHPS as `harga_eksternal`).
    pub async fn dashboard_pembanding_harga(&self, w: Option<&Wilayah>, hari: NaiveDate) -> Result<Value, KernelError> {
        let mut items: Vec<Value> = match w {
            None => Vec::new(),
            Some(w) => sqlx::query_scalar(
                "SELECT to_jsonb(x) FROM (
                     SELECT DISTINCT ON (g.komoditas_kode, g.kabupaten_kode)
                            g.komoditas_kode, k.nama AS komoditas_nama, g.kabupaten_kode, kb.nama AS kabupaten_nama, g.tanggal,
                            g.harga_lapangan::float8 AS harga_lapangan, g.harga_eksternal::float8 AS harga_eksternal,
                            g.selisih_pct::float8 AS selisih_pct, abs(g.selisih_pct) <= $3 AS sepakat,
                            EXISTS (SELECT 1 FROM harga_eksternal h JOIN eksekusi_sumber e ON e.id = h.eksekusi_id AND e.pemicu = 'DEMO'
                                     WHERE h.komoditas_kode = g.komoditas_kode AND h.kabupaten_kode = g.kabupaten_kode
                                       AND h.tanggal = g.tanggal) AS demo
                       FROM gold_harga_harian g
                       JOIN komoditas k ON k.kode = g.komoditas_kode JOIN kabupaten kb ON kb.kode = g.kabupaten_kode
                      WHERE g.selisih_pct IS NOT NULL AND g.tanggal >= $2 AND ($1::text IS NULL OR g.kabupaten_kode = $1)
                      ORDER BY g.komoditas_kode, g.kabupaten_kode, g.tanggal DESC) x
                  ORDER BY abs(x.selisih_pct) DESC, x.kabupaten_kode, x.komoditas_kode",
            )
            .bind(w.kode())
            .bind(hari - Duration::days(HARI_JENDELA))
            .bind(BATAS_SELISIH_PCT)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("dashboard_pembanding", e))?,
        };
        let mut jenis = "LAPANGAN";
        if items.is_empty() && let Some(w) = w {
            items = self.pembanding_antar_sumber(w, hari).await?;
            if !items.is_empty() {
                jenis = "ANTAR_SUMBER";
            }
        }
        let pasangan = items.len();
        let sepakat = items.iter().filter(|i| i["sepakat"] == json!(true)).count();
        items.truncate(MAKS_PEMBANDING);
        Ok(json!({ "pasangan": pasangan, "sepakat": sepakat, "batas_pct": BATAS_SELISIH_PCT, "jenis": jenis, "items": items }))
    }

    async fn pembanding_antar_sumber(&self, w: &Wilayah, hari: NaiveDate) -> Result<Vec<Value>, KernelError> {
        let sql = format!(
            "SELECT to_jsonb(x) FROM (
                 SELECT DISTINCT ON (p.komoditas_kode, p.kabupaten_kode)
                        p.komoditas_kode, k.nama AS komoditas_nama, p.kabupaten_kode, kb.nama AS kabupaten_nama, p.tanggal,
                        p.harga_sp2kp::float8 AS harga_lapangan, p.harga_pihps::float8 AS harga_eksternal,
                        p.selisih_pct::float8 AS selisih_pct, abs(p.selisih_pct) <= $2 AS sepakat, false AS demo
                   FROM ({PASANGAN_RESMI}) p
                   JOIN komoditas k ON k.kode = p.komoditas_kode JOIN kabupaten kb ON kb.kode = p.kabupaten_kode
                  ORDER BY p.komoditas_kode, p.kabupaten_kode, p.tanggal DESC) x
              ORDER BY abs(x.selisih_pct) DESC, x.kabupaten_kode, x.komoditas_kode"
        );
        sqlx::query_scalar(&sql)
            .bind(w.kode())
            .bind(BATAS_SELISIH_PCT)
            .bind(hari - Duration::days(HARI_JENDELA))
            .bind(hari)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("dashboard_pembanding_antar_sumber", e))
    }

    /// Latest weather of each regency, extremes first. BMKG has no rainfall, so Open-Meteo wins on the same day.
    pub async fn dashboard_cuaca(&self, w: &Wilayah, hari: NaiveDate) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar(
            "SELECT to_jsonb(x) FROM (
                 SELECT DISTINCT ON (c.kabupaten_kode)
                        c.kabupaten_kode, kb.nama AS kabupaten_nama, c.tanggal, c.curah_hujan_mm, c.suhu_c, c.kelembapan,
                        c.anomali, c.sumber,
                        EXISTS (SELECT 1 FROM eksekusi_sumber e WHERE e.id = c.eksekusi_id AND e.pemicu = 'DEMO') AS demo
                   FROM cuaca_harian c JOIN kabupaten kb ON kb.kode = c.kabupaten_kode
                  WHERE c.tanggal BETWEEN $2 AND $3 AND ($1::text IS NULL OR c.kabupaten_kode = $1)
                  ORDER BY c.kabupaten_kode, c.tanggal DESC, (c.sumber = 'OPEN_METEO') DESC, c.sumber) x
              ORDER BY x.anomali DESC, x.curah_hujan_mm DESC, x.kabupaten_kode",
        )
        .bind(w.kode())
        .bind(hari - Duration::days(HARI_CUACA))
        .bind(hari)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_cuaca", e))
    }

    /// Producer price, the consumer price of the same regencies, their margin, and production of one area: the
    /// province, or the chosen regency (summing both levels would count production twice). Without a producer price the
    /// consumer price is the published one (`konsumen_resmi`); without a food balance the production is the monthly
    /// average of the yearly BPS figure (`sumber` = `PERKIRAAN`, `periode` = that year).
    pub async fn dashboard_produsen(
        &self,
        w: Option<&Wilayah>,
        komoditas: Option<&str>,
        hari: NaiveDate,
    ) -> Result<Value, KernelError> {
        let dari = hari - Duration::days(HARI_JENDELA - 1);
        let items: Vec<Value> = match w {
            None => Vec::new(),
            Some(w) => sqlx::query_scalar(
                "WITH harian AS (
                     SELECT tipe::text AS tipe, komoditas_kode, kabupaten_kode, SUM(rata_rata * jumlah) AS nilai, SUM(jumlah) AS n
                       FROM agregat_harga_harian
                      WHERE tanggal BETWEEN $3 AND $4 AND ($1::text IS NULL OR kabupaten_kode = $1)
                        AND ($2::text IS NULL OR komoditas_kode = $2)
                      GROUP BY 1, 2, 3
                 ), sisi AS (
                     SELECT h.tipe, h.komoditas_kode, ROUND(SUM(h.nilai) / SUM(h.n)) AS harga,
                            jsonb_build_object('harga', ROUND(SUM(h.nilai) / SUM(h.n)), 'jumlah_entri', SUM(h.n),
                                               'jumlah_kabupaten', COUNT(*)) AS isi
                       FROM harian h
                      WHERE h.tipe = 'PRODUSEN' OR EXISTS (SELECT 1 FROM harian p WHERE p.tipe = 'PRODUSEN'
                                AND p.komoditas_kode = h.komoditas_kode AND p.kabupaten_kode = h.kabupaten_kode)
                      GROUP BY h.tipe, h.komoditas_kode
                 ), pilih AS (
                     SELECT sumber = 'DEMO' AS demo, periode FROM neraca_pangan WHERE wilayah_kode = COALESCE($1, $5)
                      ORDER BY 1, periode DESC LIMIT 1
                 ), produksi AS (
                     SELECT n.komoditas_kode, jsonb_build_object('ton', n.produksi_ton, 'periode', n.periode,
                                                                 'sumber', n.sumber, 'demo', pilih.demo) AS isi
                       FROM neraca_pangan n JOIN pilih ON pilih.periode = n.periode AND pilih.demo = (n.sumber = 'DEMO')
                      WHERE n.wilayah_kode = COALESCE($1, $5)
                     UNION ALL
                     SELECT v.komoditas_kode, jsonb_build_object('ton', ROUND(SUM(v.produksi_ton)::numeric, 1),
                                'periode', make_date(MAX(v.tahun_produksi), 1, 1), 'sumber', 'PERKIRAAN', 'demo', false)
                       FROM v_neraca_perkiraan v
                      WHERE NOT EXISTS (SELECT 1 FROM pilih) AND ($1::text IS NULL OR v.kabupaten_kode = $1)
                      GROUP BY v.komoditas_kode
                 ), resmi AS (
                     SELECT komoditas_kode, jsonb_build_object('harga', ROUND(AVG(harga_eksternal)),
                                'jumlah_entri', SUM(n_eksternal), 'jumlah_kabupaten', COUNT(DISTINCT kabupaten_kode)) AS isi
                       FROM gold_harga_harian
                      WHERE harga_eksternal IS NOT NULL AND tanggal BETWEEN $3 AND $4
                        AND ($1::text IS NULL OR kabupaten_kode = $1) AND ($2::text IS NULL OR komoditas_kode = $2)
                      GROUP BY komoditas_kode
                 )
                 SELECT to_jsonb(x) FROM (
                     SELECT k.kode AS komoditas_kode, k.nama AS komoditas_nama, k.satuan, p.isi AS produsen,
                            COALESCE(c.isi, r.isi) AS konsumen, p.isi IS NULL AND r.isi IS NOT NULL AS konsumen_resmi,
                            CASE WHEN p.harga > 0 AND c.harga > 0 THEN jsonb_build_object(
                                'selisih', c.harga - p.harga,
                                'persen_produsen', ROUND(100 * (c.harga - p.harga) / p.harga, 1),
                                'persen_konsumen', ROUND(100 * (c.harga - p.harga) / c.harga, 1)) END AS margin,
                            d.isi AS produksi
                       FROM komoditas k
                       LEFT JOIN sisi p ON p.komoditas_kode = k.kode AND p.tipe = 'PRODUSEN'
                       LEFT JOIN sisi c ON c.komoditas_kode = k.kode AND c.tipe = 'KONSUMEN'
                       LEFT JOIN resmi r ON r.komoditas_kode = k.kode AND p.isi IS NULL
                       LEFT JOIN produksi d ON d.komoditas_kode = k.kode
                      WHERE (p.isi IS NOT NULL OR d.isi IS NOT NULL) AND ($2::text IS NULL OR k.kode = $2)
                      ORDER BY k.pilot DESC, lower(k.nama), k.kode) x",
            )
            .bind(w.kode())
            .bind(komoditas)
            .bind(dari)
            .bind(hari)
            .bind(WILAYAH_PROVINSI)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("dashboard_produsen", e))?,
        };
        Ok(json!({ "dari": dari, "sampai": hari, "komoditas": items }))
    }

    /// Usable stock of operating facilities, with expired and unreachable stock counted apart.
    pub async fn dashboard_stok(
        &self,
        w: Option<&Wilayah>,
        komoditas: Option<&str>,
        hari: NaiveDate,
    ) -> Result<Value, KernelError> {
        // An impossible regency keeps the answer complete, with zeros, for a caller without any scope.
        let kab = w.map_or(Some("-"), Wilayah::kode);
        let besok = awal_hari(hari + Duration::days(1));
        sqlx::query_scalar(
            "WITH lot AS (
                 SELECT s.komoditas_kode, k.nama, s.cold_storage_id, s.volume_ton,
                        s.kedaluwarsa_pada < $4 AS dekat, s.risiko_food_loss > $5 AS risiko,
                        CASE WHEN c.status <> 'OPERASIONAL' THEN 'LUAR' WHEN s.kedaluwarsa_pada < $3 THEN 'LEWAT'
                             WHEN s.masuk_pada >= $3 THEN 'BELUM' ELSE 'BERLAKU' END AS kelas
                   FROM stok_cold_storage s JOIN cold_storage c ON c.id = s.cold_storage_id
                   JOIN komoditas k ON k.kode = s.komoditas_kode
                  WHERE s.status <> 'HABIS' AND ($1::text IS NULL OR c.kabupaten_kode = $1)
                    AND ($2::text IS NULL OR s.komoditas_kode = $2)
             ), fasilitas AS (
                 SELECT COUNT(*) AS n, COALESCE(SUM(kapasitas_ton), 0)::bigint AS ton FROM cold_storage
                  WHERE status = 'OPERASIONAL' AND ($1::text IS NULL OR kabupaten_kode = $1)
             ), kom AS (
                 SELECT komoditas_kode, nama AS komoditas_nama, ROUND(SUM(volume_ton)::numeric, 1) AS total_ton,
                        COUNT(*) AS jumlah_lot, COUNT(DISTINCT cold_storage_id) AS jumlah_fasilitas,
                        ROUND(COALESCE(SUM(volume_ton) FILTER (WHERE dekat), 0)::numeric, 1) AS mendekati_kedaluwarsa_ton,
                        ROUND(COALESCE(SUM(volume_ton) FILTER (WHERE risiko), 0)::numeric, 1) AS risiko_tinggi_ton
                   FROM lot WHERE kelas = 'BERLAKU' GROUP BY 1, 2
             ), r AS (
                 SELECT COALESCE(SUM(volume_ton) FILTER (WHERE kelas = 'BERLAKU'), 0)::numeric AS total,
                        COUNT(*) FILTER (WHERE kelas = 'BERLAKU') AS lot,
                        COUNT(DISTINCT cold_storage_id) FILTER (WHERE kelas = 'BERLAKU') AS fasilitas,
                        COALESCE(SUM(volume_ton) FILTER (WHERE kelas = 'BERLAKU' AND dekat), 0)::numeric AS dekat,
                        COALESCE(SUM(volume_ton) FILTER (WHERE kelas = 'BERLAKU' AND risiko), 0)::numeric AS risiko,
                        COUNT(*) FILTER (WHERE kelas = 'LEWAT') AS lewat_lot,
                        COALESCE(SUM(volume_ton) FILTER (WHERE kelas = 'LEWAT'), 0)::numeric AS lewat,
                        COALESCE(SUM(volume_ton) FILTER (WHERE kelas = 'LUAR'), 0)::numeric AS luar
                   FROM lot
             )
             SELECT jsonb_build_object(
                 'tanggal', $6::date, 'ambang_kedaluwarsa_hari', $7::int, 'ambang_risiko', $5::float8,
                 'ringkasan', jsonb_build_object(
                     'total_ton', ROUND(r.total, 1), 'jumlah_lot', r.lot, 'jumlah_fasilitas', r.fasilitas,
                     'kapasitas_ton', f.ton, 'fasilitas_operasional', f.n,
                     'utilisasi_pct', CASE WHEN f.ton > 0 THEN ROUND(100 * r.total / f.ton, 1) ELSE 0 END,
                     'mendekati_kedaluwarsa_ton', ROUND(r.dekat, 1), 'risiko_tinggi_ton', ROUND(r.risiko, 1),
                     'kedaluwarsa_lot', r.lewat_lot, 'kedaluwarsa_ton', ROUND(r.lewat, 1),
                     'di_luar_operasional_ton', ROUND(r.luar, 1)),
                 'komoditas', COALESCE((SELECT jsonb_agg(to_jsonb(kom) ORDER BY total_ton DESC, komoditas_kode) FROM kom), '[]'))
               FROM r CROSS JOIN fasilitas f",
        )
        .bind(kab)
        .bind(komoditas)
        .bind(besok)
        .bind(besok + Duration::days(HARI_KEDALUWARSA))
        .bind(RISIKO_TINGGI)
        .bind(hari)
        .bind(HARI_KEDALUWARSA as i32)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_stok", e))
    }

    /// Stock movements of the window and active routes. A row is in scope when either end is; who moved the stock and
    /// why is never returned. With `tanpa_demo` seed movements and routes are not counted.
    pub async fn dashboard_logistik(
        &self,
        w: Option<&Wilayah>,
        komoditas: Option<&str>,
        hari: NaiveDate,
        tanpa_demo: bool,
    ) -> Result<Value, KernelError> {
        let kab = w.map_or(Some("-"), Wilayah::kode);
        let dari = hari - Duration::days(HARI_JENDELA - 1);
        sqlx::query_scalar(
            "WITH gerak AS (
                 SELECT t.id, t.waktu, t.jenis::text AS jenis, t.volume_ton, s.komoditas_kode, k.nama AS komoditas_nama,
                        CASE WHEN fa.id IS NOT NULL THEN jsonb_build_object('id', fa.id, 'kode', fa.kode, 'nama', fa.nama,
                             'kabupaten_kode', fa.kabupaten_kode, 'kabupaten_nama', ka.nama) END AS asal,
                        CASE WHEN ft.id IS NOT NULL THEN jsonb_build_object('id', ft.id, 'kode', ft.kode, 'nama', ft.nama,
                             'kabupaten_kode', ft.kabupaten_kode, 'kabupaten_nama', kt.nama) END AS tujuan
                   FROM transaksi_stok t JOIN stok_cold_storage s ON s.id = t.lot_id
                   JOIN komoditas k ON k.kode = s.komoditas_kode
                   LEFT JOIN cold_storage fa ON fa.id = t.fasilitas_asal_id LEFT JOIN kabupaten ka ON ka.kode = fa.kabupaten_kode
                   LEFT JOIN cold_storage ft ON ft.id = t.fasilitas_tujuan_id LEFT JOIN kabupaten kt ON kt.kode = ft.kabupaten_kode
                  WHERE t.waktu >= $3 AND t.waktu < $4 AND ($2::text IS NULL OR s.komoditas_kode = $2)
                    AND ($1::text IS NULL OR fa.kabupaten_kode = $1 OR ft.kabupaten_kode = $1)
                    AND NOT ($7 AND t.sumber = 'DEMO')
             ), per_kom AS (
                 SELECT komoditas_kode, komoditas_nama, SUM(volume_ton) AS total,
                        jsonb_build_object('jumlah', COUNT(*) FILTER (WHERE jenis = 'MASUK'), 'volume_ton', ROUND(COALESCE(SUM(volume_ton) FILTER (WHERE jenis = 'MASUK'), 0)::numeric, 1)) AS masuk,
                        jsonb_build_object('jumlah', COUNT(*) FILTER (WHERE jenis = 'KELUAR'), 'volume_ton', ROUND(COALESCE(SUM(volume_ton) FILTER (WHERE jenis = 'KELUAR'), 0)::numeric, 1)) AS keluar,
                        jsonb_build_object('jumlah', COUNT(*) FILTER (WHERE jenis = 'PINDAH'), 'volume_ton', ROUND(COALESCE(SUM(volume_ton) FILTER (WHERE jenis = 'PINDAH'), 0)::numeric, 1)) AS pindah
                   FROM gerak GROUP BY GROUPING SETS ((komoditas_kode, komoditas_nama), ())
             ), rute AS (
                 SELECT r.id::text AS id, r.kode, r.asal_kode, ka.nama AS asal, r.tujuan_kode, kt.nama AS tujuan, r.komoditas_kode,
                        k.nama AS komoditas_nama, r.volume_ton, r.jarak_km, r.jam_tempuh, r.biaya, r.status, r.sumber, r.dibuat_pada,
                        ROW_NUMBER() OVER (ORDER BY r.biaya DESC, r.id) AS urut
                   FROM rute_distribusi r JOIN kabupaten ka ON ka.kode = r.asal_kode JOIN kabupaten kt ON kt.kode = r.tujuan_kode
                   JOIN komoditas k ON k.kode = r.komoditas_kode
                  WHERE r.status <> 'DIGANTIKAN' AND ($2::text IS NULL OR r.komoditas_kode = $2)
                    AND ($1::text IS NULL OR r.asal_kode = $1 OR r.tujuan_kode = $1)
                    AND NOT ($7 AND r.sumber = 'DEMO')
             )
             SELECT jsonb_build_object(
                 'dari', $5::date, 'sampai', $6::date,
                 'ringkasan', (SELECT jsonb_build_object('masuk', masuk, 'keluar', keluar, 'pindah', pindah) FROM per_kom WHERE komoditas_kode IS NULL),
                 'komoditas', COALESCE((SELECT jsonb_agg(to_jsonb(p) - 'total' ORDER BY p.total DESC, p.komoditas_kode) FROM per_kom p WHERE p.komoditas_kode IS NOT NULL), '[]'),
                 'terbaru', COALESCE((SELECT jsonb_agg(to_jsonb(g) || jsonb_build_object('id', g.id::text, 'volume_ton', ROUND(g.volume_ton::numeric, 3)) ORDER BY g.waktu DESC, g.id DESC)
                                        FROM (SELECT * FROM gerak ORDER BY waktu DESC, id DESC LIMIT 10) g), '[]'),
                 'rute', jsonb_build_object(
                     'jumlah', (SELECT COUNT(*) FROM rute), 'volume_ton', (SELECT ROUND(COALESCE(SUM(volume_ton), 0)::numeric, 1) FROM rute),
                     'biaya', (SELECT COALESCE(SUM(biaya), 0) FROM rute),
                     'items', COALESCE((SELECT jsonb_agg(to_jsonb(r) - 'urut' ORDER BY r.urut) FROM rute r WHERE r.urut <= 10), '[]')))",
        )
        .bind(kab)
        .bind(komoditas)
        .bind(awal_hari(dari))
        .bind(awal_hari(hari + Duration::days(1)))
        .bind(dari)
        .bind(hari)
        .bind(tanpa_demo)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("dashboard_logistik", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_never_widens_the_scope_of_the_caller() {
        let provinsi = CakupanPeran { semua: true, kabupaten_kode: None, pemilik_id: None };
        let koordinator = CakupanPeran { semua: false, kabupaten_kode: Some("1171".into()), pemilik_id: None };
        let kode = |c: &CakupanPeran, f| Wilayah::irisi(c, f).map(|w| w.kode().map(str::to_string));
        assert_eq!(kode(&provinsi, None), Some(None));
        assert_eq!(kode(&provinsi, Some("1108")), Some(Some("1108".into())));
        assert_eq!(kode(&koordinator, None), Some(Some("1171".into())));
        assert_eq!(kode(&koordinator, Some("1171")), Some(Some("1171".into())));
        assert_eq!(kode(&koordinator, Some("1108")), None);
        assert_eq!(kode(&CakupanPeran::closed(), None), None);
        assert_eq!(awal_hari(NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()).to_rfc3339(), "2026-12-20T17:00:00+00:00");
    }
}

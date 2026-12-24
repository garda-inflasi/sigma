//! Inflation of the Aceh inflation cities: reads behind `/v1/inflasi` and the hourly forecast of months BPS has not
//! published yet (`prediksi_inflasi`).
//!
//! The forecast learns from published monthly rates (`indikator_makro`) and daily SP2KP prices (`harga_eksternal`), and
//! fills the days left in the month with the price forecast of the newest live ML cycle.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use ingestion::inflasi_kota::{KUNCI, Observasi, WILAYAH, susun};
use kernel::KernelError;
use kernel::inflasi::bulat_persen;
use prediksi::inflasi::{
    DataInflasi, HargaBulan, KOTA, MODEL, PROVINSI, awal_bulan, indeks_bulan, jumlah_hari, prediksi,
};
use prediksi::komoditas::kode_tampilan;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};

use crate::ops_05_10::PgOps0510;

/// Prices the forecast learns from: the only source with all five cities.
const SUMBER_HARGA: &str = "SRC-SP2KP";
/// Movers kept with a forecast.
const MAKS_FAKTOR: usize = 5;
/// Months without a release that are forecast at most; a longer gap means the crawl has stopped, not that BPS is late.
const MAKS_BULAN: i32 = 2;

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

async fn observasi(conn: &mut PgConnection) -> Result<Vec<Observasi>, KernelError> {
    sqlx::query_as(
        "SELECT kunci::text, wilayah_kode::text, periode, nilai FROM indikator_makro
          WHERE sumber = 'BPS' AND kunci = ANY($1) AND wilayah_kode = ANY($2)",
    )
    .bind(KUNCI.map(String::from).to_vec())
    .bind(WILAYAH.map(|(kode, _)| kode.to_string()).to_vec())
    .fetch_all(conn)
    .await
    .map_err(|e| map_db("inflasi_observasi", e))
}

#[derive(sqlx::FromRow)]
struct HargaBaris {
    kota: String,
    komoditas: String,
    bulan: i32,
    penuh: f64,
    n_penuh: i64,
    sebagian: Option<f64>,
    terakhir: Option<f64>,
}

/// Mean log price of the days from `mulai` to the end of `target`, read off the line through the last price and the
/// forecasts of the cycle (7, 14 and 30 days ahead).
fn rata_proyeksi(titik: &[(NaiveDate, f64)], mulai: NaiveDate, akhir: NaiveDate) -> Option<f64> {
    let (mut jumlah, mut n) = (0.0, 0u32);
    for hari in mulai.iter_days().take_while(|d| *d <= akhir) {
        let i = titik.iter().position(|(d, _)| *d >= hari)?;
        let nilai = match i.checked_sub(1).map(|j| titik[j]) {
            Some((d0, v0)) => {
                let (d1, v1) = titik[i];
                v0 + (v1 - v0) * (hari - d0).num_days() as f64 / (d1 - d0).num_days().max(1) as f64
            }
            None => titik[i].1,
        };
        jumlah += nilai;
        n += 1;
    }
    (n > 0).then(|| jumlah / f64::from(n))
}

/// Newest live cycle and, per city and commodity, its last price and forecasts as log prices by date.
type Proyeksi = (Option<String>, BTreeMap<(String, String), Vec<(NaiveDate, f64)>>);

async fn proyeksi(conn: &mut PgConnection) -> Result<Proyeksi, KernelError> {
    let baris: Vec<(String, String, String, NaiveDate, f64)> = sqlx::query_as(
        "WITH s AS (
             SELECT cycle_id FROM ml_training_cycles
              WHERE status IN ('BERHASIL', 'SEBAGIAN') AND NOT is_synthetic AND run_origin = 'live'
                AND cycle_id NOT LIKE '%-SHADOW'
              ORDER BY cycle_timestamp DESC LIMIT 1
         )
         SELECT p.cycle_id::text, p.kode_bps::text, p.komoditas_kode::text, p.periode, p.yhat
           FROM ml_predictions p JOIN s USING (cycle_id)
          WHERE p.task_type = 'FORECAST' AND p.kode_bps = ANY($1) AND p.yhat > 0
         UNION ALL
         SELECT f.cycle_id::text, f.kode_bps::text, f.komoditas_kode::text, f.tanggal_terakhir, f.harga_terakhir
           FROM ml_forecast_series f JOIN s USING (cycle_id)
          WHERE f.kode_bps = ANY($1) AND f.harga_terakhir > 0",
    )
    .bind(KOTA.map(String::from).to_vec())
    .fetch_all(conn)
    .await
    .map_err(|e| map_db("inflasi_proyeksi_harga", e))?;
    let siklus = baris.first().map(|b| b.0.clone());
    let mut peta: BTreeMap<(String, String), Vec<(NaiveDate, f64)>> = BTreeMap::new();
    for (_, kota, komoditas, tanggal, harga) in baris {
        peta.entry((kota, kode_tampilan(&komoditas).to_string()))
            .or_default()
            .push((tanggal, harga.ln()));
    }
    peta.values_mut().for_each(|t| t.sort_by_key(|(d, _)| *d));
    Ok((siklus, peta))
}

/// Forecast every month after the last complete release up to the month of `hari_ini`, one row per region and day.
pub(crate) async fn prediksi_tx(conn: &mut PgConnection, hari_ini: NaiveDate) -> Result<Value, KernelError> {
    let obs = observasi(conn).await?;
    let mut mtm = BTreeMap::new();
    for (kunci, wilayah, periode, nilai) in &obs {
        if kunci == "inflasi_mtm_kota" {
            mtm.insert((wilayah.clone(), indeks_bulan(*periode)), *nilai);
        }
    }
    let rilis = mtm
        .keys()
        .map(|(_, b)| *b)
        .filter(|b| KOTA.iter().all(|k| mtm.contains_key(&((*k).to_string(), *b))))
        .max();
    let Some(rilis) = rilis else {
        return Ok(json!({ "status": "menunggu data inflasi kota BPS" }));
    };
    let kini = indeks_bulan(hari_ini);
    if kini - rilis > MAKS_BULAN {
        return Ok(
            json!({ "status": "rilis BPS terakhir terlalu lama", "rilis_terakhir": awal_bulan(rilis) }),
        );
    }
    let (siklus, peta_proyeksi) = proyeksi(conn).await?;
    let seri = susun(&obs);
    let mut diprediksi = Vec::new();
    let mut tersimpan = 0;
    // Forecast monthly rates of earlier targets, to carry the annual rates over a month without a release.
    let mut rantai: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for target in rilis + 1..=kini {
        let (Some(awal), Some(berikut)) = (awal_bulan(target), awal_bulan(target + 1)) else {
            continue;
        };
        let sampai: Option<NaiveDate> = sqlx::query_scalar(
            "SELECT max(h.tanggal) FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
              WHERE s.kode = $1 AND h.kabupaten_kode = ANY($2) AND h.tanggal >= $3 AND h.tanggal < $4 AND h.tanggal <= $5",
        )
        .bind(SUMBER_HARGA)
        .bind(KOTA.map(String::from).to_vec())
        .bind(awal)
        .bind(berikut)
        .bind(hari_ini)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| map_db("inflasi_harga_sampai", e))?;
        let Some(sampai) = sampai else { continue };
        // A month that is over is judged as a whole, even when its last day had no publication.
        let hari_batas = if target < kini {
            jumlah_hari(target)
        } else {
            sampai.day()
        };
        let harga: Vec<HargaBaris> = sqlx::query_as(
            "SELECT h.kabupaten_kode::text AS kota, h.komoditas_kode::text AS komoditas,
                    (EXTRACT(YEAR FROM h.tanggal) * 12 + EXTRACT(MONTH FROM h.tanggal) - 1)::int AS bulan,
                    avg(ln(h.harga::float8)) AS penuh, count(*) AS n_penuh,
                    avg(ln(h.harga::float8)) FILTER (WHERE EXTRACT(DAY FROM h.tanggal) <= $4) AS sebagian,
                    (array_agg(ln(h.harga::float8) ORDER BY h.tanggal DESC)
                        FILTER (WHERE EXTRACT(DAY FROM h.tanggal) <= $4))[1] AS terakhir
               FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
              WHERE s.kode = $1 AND h.kabupaten_kode = ANY($2) AND h.harga > 0 AND h.tanggal < $3 AND h.tanggal <= $5
              GROUP BY 1, 2, 3",
        )
        .bind(SUMBER_HARGA)
        .bind(KOTA.map(String::from).to_vec())
        .bind(berikut)
        .bind(i32::try_from(hari_batas).unwrap_or(31))
        .bind(hari_ini)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| map_db("inflasi_harga_bulanan", e))?;
        let akhir_bulan = berikut.pred_opt().unwrap_or(awal);
        let data = DataInflasi {
            mtm: mtm.clone(),
            harga: harga
                .into_iter()
                .map(|h| {
                    let isi = HargaBulan {
                        penuh: h.penuh,
                        n_penuh: u32::try_from(h.n_penuh).unwrap_or(u32::MAX),
                        sebagian: h.sebagian.zip(h.terakhir),
                    };
                    ((h.kota, h.komoditas, h.bulan), isi)
                })
                .collect(),
            proyeksi: sampai
                .succ_opt()
                .map(|mulai| {
                    peta_proyeksi
                        .iter()
                        .filter_map(|(k, t)| Some((k.clone(), rata_proyeksi(t, mulai, akhir_bulan)?)))
                        .collect()
                })
                .unwrap_or_default(),
            hari_batas,
        };
        let Some((hasil, akurasi)) = prediksi(&data, target) else {
            continue;
        };
        diprediksi.push(awal);
        for p in &hasil {
            let laju = rantai.entry(p.wilayah_kode.clone()).or_default();
            laju.push(p.mtm);
            let (yoy, ytd) = tahunan(seri.iter().find(|s| s.kode == p.wilayah_kode), awal, laju);
            let faktor: Vec<_> = p.faktor.iter().take(MAKS_FAKTOR).collect();
            tersimpan += sqlx::query(
                "INSERT INTO prediksi_inflasi AS t
                        (wilayah_kode, periode, dibuat_tanggal, mtm, mtm_bawah, mtm_atas, yoy, ytd, harga_sampai,
                         siklus_ml, model, faktor, akurasi)
                 VALUES ($1, $2, $3, $4::float8::numeric(6,2), $5::float8::numeric(6,2), $6::float8::numeric(6,2),
                         $7::float8::numeric(6,2), $8::float8::numeric(6,2), $9, $10, $11, $12, $13)
                 ON CONFLICT (wilayah_kode, periode, dibuat_tanggal) DO UPDATE SET
                        mtm = EXCLUDED.mtm, mtm_bawah = EXCLUDED.mtm_bawah, mtm_atas = EXCLUDED.mtm_atas,
                        yoy = EXCLUDED.yoy, ytd = EXCLUDED.ytd, harga_sampai = EXCLUDED.harga_sampai,
                        siklus_ml = EXCLUDED.siklus_ml, model = EXCLUDED.model, faktor = EXCLUDED.faktor,
                        akurasi = EXCLUDED.akurasi, diperbarui_pada = NOW()",
            )
            .bind(&p.wilayah_kode)
            .bind(awal)
            .bind(hari_ini)
            .bind(p.mtm)
            .bind(p.bawah)
            .bind(p.atas)
            .bind(yoy)
            .bind(ytd)
            .bind(sampai)
            .bind(&siklus)
            .bind(MODEL)
            .bind(json!(faktor))
            .bind(json!(akurasi))
            .execute(&mut *conn)
            .await
            .map_err(|e| map_db("simpan_prediksi_inflasi", e))?
            .rows_affected();
        }
    }
    Ok(json!({ "rilis_terakhir": awal_bulan(rilis), "diprediksi": diprediksi, "baris": tersimpan }))
}

/// Annual and calendar-year rate of `target` when its months after the last release move by `laju`.
fn tahunan(
    seri: Option<&ingestion::inflasi_kota::SeriInflasi>,
    target: NaiveDate,
    laju: &[f64],
) -> (Option<f64>, Option<f64>) {
    let Some((seri, akhir)) = seri.and_then(|s| Some((s, s.bulanan.last()?))) else {
        return (None, None);
    };
    let selisih = indeks_bulan(target) - indeks_bulan(akhir.periode);
    // The province can be a release ahead or behind; without its own last month there is nothing to build on.
    if usize::try_from(selisih).ok() != Some(laju.len()) {
        return (None, None);
    }
    let Some(kini) = akhir
        .ihk
        .map(|i| laju.iter().fold(i, |i, l| i * (1.0 + l / 100.0)))
    else {
        return (None, None);
    };
    let terhadap = |bulan: i32| {
        let dasar = seri
            .bulanan
            .iter()
            .find(|t| indeks_bulan(t.periode) == bulan)?
            .ihk?;
        Some(bulat_persen((kini / dasar - 1.0) * 100.0))
    };
    let b = indeks_bulan(target);
    (terhadap(b - 12), terhadap(b.div_euclid(12) * 12 - 1))
}

/// Newest forecast of a month BPS has not published.
#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct PrediksiBaris {
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub mtm: f64,
    pub mtm_bawah: f64,
    pub mtm_atas: f64,
    pub yoy: Option<f64>,
    pub ytd: Option<f64>,
    pub harga_sampai: NaiveDate,
    pub siklus_ml: Option<String>,
    pub model: String,
    pub faktor: Value,
    pub akurasi: Value,
    pub diperbarui_pada: DateTime<Utc>,
}

/// Last forecast made before a release, next to what BPS then published.
#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct RiwayatPrediksi {
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub dibuat_tanggal: NaiveDate,
    pub mtm: f64,
    pub mtm_bawah: f64,
    pub mtm_atas: f64,
    pub aktual: f64,
}

#[derive(Debug, Clone)]
pub struct PgInflasiOps {
    pool: PgPool,
}

impl PgInflasiOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn observasi(&self) -> Result<Vec<Observasi>, KernelError> {
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| map_db("inflasi_koneksi", e))?;
        observasi(&mut conn).await
    }

    /// Newest forecast per region and month after the last published month of that region.
    pub async fn prediksi(&self) -> Result<Vec<PrediksiBaris>, KernelError> {
        sqlx::query_as(
            "SELECT DISTINCT ON (p.periode, p.wilayah_kode) p.wilayah_kode::text, p.periode, p.mtm::float8 AS mtm,
                    p.mtm_bawah::float8 AS mtm_bawah, p.mtm_atas::float8 AS mtm_atas, p.yoy::float8 AS yoy,
                    p.ytd::float8 AS ytd, p.harga_sampai, p.siklus_ml::text, p.model::text, p.faktor, p.akurasi,
                    p.diperbarui_pada
               FROM prediksi_inflasi p
              WHERE NOT EXISTS (SELECT 1 FROM indikator_makro m
                                 WHERE m.sumber = 'BPS' AND m.wilayah_kode = p.wilayah_kode AND m.periode >= p.periode
                                   AND m.kunci = CASE WHEN p.wilayah_kode = $1 THEN 'inflasi_mtm' ELSE 'inflasi_mtm_kota' END)
              ORDER BY p.periode, p.wilayah_kode, p.dibuat_tanggal DESC",
        )
        .bind(PROVINSI)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("inflasi_prediksi", e))
    }

    /// Past forecasts against the figures BPS published, newest month first.
    pub async fn riwayat_prediksi(&self) -> Result<Vec<RiwayatPrediksi>, KernelError> {
        sqlx::query_as(
            "SELECT DISTINCT ON (p.periode, p.wilayah_kode) p.wilayah_kode::text, p.periode, p.dibuat_tanggal,
                    p.mtm::float8 AS mtm, p.mtm_bawah::float8 AS mtm_bawah, p.mtm_atas::float8 AS mtm_atas,
                    m.nilai AS aktual
               FROM prediksi_inflasi p
               JOIN indikator_makro m ON m.sumber = 'BPS' AND m.wilayah_kode = p.wilayah_kode AND m.periode = p.periode
                AND m.kunci = CASE WHEN p.wilayah_kode = $1 THEN 'inflasi_mtm' ELSE 'inflasi_mtm_kota' END
              ORDER BY p.periode DESC, p.wilayah_kode, p.dibuat_tanggal DESC
              LIMIT 144",
        )
        .bind(PROVINSI)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("inflasi_riwayat_prediksi", e))
    }

    /// Target range per year (`target_inflasi`), names of the commodities, and the last crawl of the city table.
    pub async fn konteks(&self) -> Result<KonteksInflasi, KernelError> {
        let sasaran = sqlx::query_as(
            "SELECT tahun, batas_bawah::float8, batas_atas::float8 FROM target_inflasi ORDER BY tahun",
        )
        .fetch_all(&self.pool);
        let komoditas = sqlx::query_as("SELECT kode::text, nama::text FROM komoditas");
        let ditarik = sqlx::query_scalar(
            "SELECT max(selesai) FROM crawl_runs
              WHERE sumber = 'BPS' AND dataset = 'bps_inflasi_kota' AND status IN ('FRESH', 'SKIPPED_DUPLICATE')",
        );
        let (sasaran, komoditas, ditarik_pada) = tokio::try_join!(
            sasaran,
            komoditas.fetch_all(&self.pool),
            ditarik.fetch_one(&self.pool)
        )
        .map_err(|e| map_db("inflasi_konteks", e))?;
        Ok(KonteksInflasi {
            sasaran,
            komoditas,
            ditarik_pada,
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct KonteksInflasi {
    /// `(year, lower, upper)`.
    pub sasaran: Vec<(i32, f64, f64)>,
    pub komoditas: Vec<(String, String)>,
    pub ditarik_pada: Option<DateTime<Utc>>,
}

impl PgOps0510 {
    pub fn inflasi_ops(&self) -> PgInflasiOps {
        PgInflasiOps::new(self.pool.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_is_read_between_its_points_and_never_past_the_last_one() {
        let d = |h| NaiveDate::from_ymd_opt(2026, 12, h).unwrap();
        let titik = [(d(20), 1.0), (d(24), 2.0), (d(28), 2.0)];
        assert_eq!(
            rata_proyeksi(&titik, d(21), d(24)),
            Some((1.25 + 1.5 + 1.75 + 2.0) / 4.0)
        );
        assert_eq!(rata_proyeksi(&titik, d(27), d(31)), None);
        assert_eq!(rata_proyeksi(&titik, d(28), d(27)), None, "no day left");
    }
}

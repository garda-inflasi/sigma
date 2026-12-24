//! Accuracy of the published price forecasts: the newest stored backtest (`ml evaluasi --simpan`) and the realised
//! accuracy of forecasts whose target day has passed. The two are never added together: the backtest replays today's
//! configuration on the past that also chose it, the realised figures judge what users were actually shown.
//!
//! One forecast counts per series, target day and horizon, because cycles repeat: the last one published before the
//! target day began (WIB). It must start from the last real price it names, so its target is that day plus the
//! horizon, and it is compared with the price of the same official source; the last price it started from is the
//! reference.

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use kernel::KernelError;
use ml_eval::published::{HORIZONS, MIN_WEEKS, Scope, ScoredPoint};
use prediksi::komoditas::{kode_siklus, kode_tampilan, nama_di_luar_master, pasangan};
use serde_json::{Value, json};
use sqlx::PgPool;

/// Largest gap between the last price a forecast names and the price of the source it is matched with.
const TOLERANSI_SUMBER: f64 = 0.005;

const BELUM_DIEVALUASI: &str = "Uji mundur belum pernah dijalankan untuk data ini.";
const BELUM_KOMODITAS: &str = "Komoditas ini belum punya titik uji di evaluasi terakhir.";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

#[derive(Debug, Clone)]
pub struct PgMlEvaluasiOps {
    pool: PgPool,
}

/// A published forecast with the real price of its target day.
#[derive(Debug, Clone, sqlx::FromRow)]
struct Realisasi {
    komoditas_kode: String,
    kode_bps: String,
    asal: NaiveDate,
    periode: NaiveDate,
    horizon_hari: i32,
    model_family: String,
    yhat: f64,
    yhat_lower: f64,
    yhat_upper: f64,
    harga_terakhir: f64,
    aktual: f64,
}

/// Forecasts that count (see the module comment). `$1` is one commodity code of the cycles, or null.
const TERHITUNG: &str = "
    SELECT DISTINCT ON (p.kode_bps, p.komoditas_kode, p.periode, p.horizon_hari)
           p.komoditas_kode, p.kode_bps, s.tanggal_terakhir AS asal, p.periode, p.horizon_hari, p.model_family,
           p.yhat, p.yhat_lower, p.yhat_upper, s.harga_terakhir
      FROM ml_predictions p
      JOIN ml_forecast_series s
        ON s.cycle_id = p.cycle_id AND s.kode_bps = p.kode_bps AND s.komoditas_kode = p.komoditas_kode
      JOIN ml_training_cycles c ON c.cycle_id = p.cycle_id
     WHERE p.task_type = 'FORECAST' AND NOT p.is_synthetic AND p.run_origin = 'live'
       AND NOT c.is_synthetic AND c.run_origin = 'live' AND c.status IN ('BERHASIL', 'SEBAGIAN')
       AND p.horizon_hari IN (7, 14, 30) AND p.yhat > 0 AND p.yhat_lower > 0 AND p.yhat_upper > 0
       AND p.periode = s.tanggal_terakhir + p.horizon_hari
       AND (p.created_at AT TIME ZONE 'Asia/Jakarta')::date < p.periode
       AND ($1::text IS NULL OR p.komoditas_kode = $1)
     ORDER BY p.kode_bps, p.komoditas_kode, p.periode, p.horizon_hari, p.created_at DESC";

fn ukuran(scope: &Scope, hari: &str, satu: bool) -> Vec<Value> {
    std::iter::once(None)
        .chain(HORIZONS.into_iter().map(Some))
        .filter_map(|h| {
            let (n, ukuran) = scope.json(h, satu)?;
            Some(json!({
                "lingkup_hari": hari, "horizon_hari": h.unwrap_or(0), "n_titik": n, "n_minggu": scope.weeks(h),
                "ukuran": ukuran,
            }))
        })
        .collect()
}

/// Realised figures of the given rows.
fn ringkas(rows: &[Realisasi], satu: bool) -> Value {
    let Some(awal) = rows.iter().map(|r| r.asal).min() else {
        return Value::Null;
    };
    let mut scope = Scope::default();
    let mut model: BTreeMap<&str, usize> = BTreeMap::new();
    let mut seri: Vec<(&str, &str)> = Vec::new();
    for r in rows {
        scope.add(&ScoredPoint {
            h: r.horizon_hari.unsigned_abs(),
            week: usize::try_from((r.asal - awal).num_days() / 7).unwrap_or(0),
            actual: r.aktual,
            model: r.yhat,
            model_lo: r.yhat_lower,
            model_hi: r.yhat_upper,
            last: r.harga_terakhir,
            last_lo: r.harga_terakhir,
            last_hi: r.harga_terakhir,
        });
        *model.entry(r.model_family.as_str()).or_default() += 1;
        seri.push((&r.kode_bps, &r.komoditas_kode));
    }
    seri.sort_unstable();
    seri.dedup();
    let mut ukuran = ukuran(&scope, "SEMUA", satu);
    // The last price was never published with an interval, so nothing about one can be said.
    for u in &mut ukuran {
        for kunci in [
            "cakupan_80_pct",
            "lebar_rentang_pct",
            "pinball_p10_pct",
            "pinball_p90_pct",
        ] {
            u["ukuran"]["harga_terakhir"][kunci] = Value::Null;
        }
    }
    json!({
        "target_dari": rows.iter().map(|r| r.periode).min(),
        "target_sampai": rows.iter().map(|r| r.periode).max(),
        "jumlah_titik": rows.len(),
        "jumlah_seri": seri.len(),
        "model_terbit": model,
        "data_sedikit": scope.weeks(None) < MIN_WEEKS,
        "ukuran": ukuran,
    })
}

impl PgMlEvaluasiOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Both parts for all commodities, or for one user-facing code. `hari_ini` is today in WIB.
    pub async fn baca(&self, komoditas: Option<&str>, hari_ini: NaiveDate) -> Result<Value, KernelError> {
        let (uji, daftar, realisasi) = tokio::try_join!(
            self.uji_mundur(komoditas),
            self.komoditas_tersedia(),
            self.realisasi(komoditas, hari_ini)
        )?;
        Ok(json!({
            "komoditas_kode": komoditas,
            "komoditas_tersedia": daftar,
            "uji_mundur": uji,
            "realisasi": realisasi,
        }))
    }

    async fn uji_mundur(&self, komoditas: Option<&str>) -> Result<Value, KernelError> {
        let baris: Option<Value> = sqlx::query_scalar(
            "SELECT to_jsonb(e) || jsonb_build_object('ukuran', COALESCE((
                        SELECT jsonb_agg(jsonb_build_object(
                                   'lingkup_hari', u.lingkup_hari, 'horizon_hari', u.horizon_hari,
                                   'n_titik', u.n_titik, 'n_minggu', u.n_minggu, 'ukuran', u.ukuran)
                               ORDER BY u.lingkup_hari DESC, u.horizon_hari)
                          FROM ml_evaluasi_model_ukuran u
                         WHERE u.evaluasi_id = e.id AND u.komoditas_kode = $1), '[]'::jsonb))
               FROM ml_evaluasi_model e ORDER BY e.dibuat_pada DESC, e.id DESC LIMIT 1",
        )
        .bind(komoditas.unwrap_or(""))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("uji_mundur", e))?;
        let Some(mut baris) = baris else {
            return Ok(json!({ "tersedia": false, "alasan": BELUM_DIEVALUASI }));
        };
        let ada = baris["ukuran"].as_array().is_some_and(|u| !u.is_empty());
        baris["tersedia"] = json!(ada);
        baris["alasan"] = if ada { Value::Null } else { json!(BELUM_KOMODITAS) };
        Ok(baris)
    }

    /// Commodities with figures in the newest evaluation.
    async fn komoditas_tersedia(&self) -> Result<Vec<Value>, KernelError> {
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(
            "SELECT DISTINCT u.komoditas_kode::text, k.nama::text
               FROM ml_evaluasi_model_ukuran u LEFT JOIN komoditas k ON k.kode = u.komoditas_kode
              WHERE u.komoditas_kode <> ''
                AND u.evaluasi_id = (SELECT id FROM ml_evaluasi_model ORDER BY dibuat_pada DESC, id DESC LIMIT 1)",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("komoditas_evaluasi", e))?;
        let mut daftar: Vec<(String, String)> = rows
            .into_iter()
            .map(|(kode, nama)| {
                let nama = nama_di_luar_master(&kode)
                    .map(str::to_string)
                    .or(nama)
                    .unwrap_or_else(|| kode.clone());
                (nama, kode)
            })
            .collect();
        daftar.sort();
        Ok(daftar
            .into_iter()
            .map(|(nama, kode)| json!({ "kode": kode, "nama": nama }))
            .collect())
    }

    async fn realisasi(&self, komoditas: Option<&str>, hari_ini: NaiveDate) -> Result<Value, KernelError> {
        let kode = match komoditas.map(kode_siklus) {
            Some(None) => return Ok(json!({ "tersedia": false, "alasan": BELUM_KOMODITAS })),
            Some(kode) => kode,
            None => None,
        };
        // A price reaches the database at the end of its day at the earliest.
        let kemarin = hari_ini.checked_sub_days(Days::new(1)).unwrap_or(hari_ini);
        let jatuh_tempo: (Option<NaiveDate>, i64) = sqlx::query_as(&format!(
            "SELECT MIN(periode), COUNT(*) FILTER (WHERE periode <= $2) FROM ({TERHITUNG}) t"
        ))
        .bind(kode)
        .bind(kemarin)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| map_db("realisasi_jatuh_tempo", e))?;
        let (ml, master): (Vec<&str>, Vec<&str>) = pasangan()
            .filter(|(_, tampil)| nama_di_luar_master(tampil).is_none())
            .unzip();
        let di_luar: Vec<&str> = pasangan()
            .filter(|(_, tampil)| nama_di_luar_master(tampil).is_some())
            .map(|(ml, _)| ml)
            .collect();
        // Products outside the master table have no row in harga_eksternal; the newest cycle still carries the prices
        // of their last 90 days, per source.
        let rows: Vec<Realisasi> = sqlx::query_as(&format!(
            "WITH t AS MATERIALIZED (SELECT * FROM ({TERHITUNG}) x WHERE x.periode <= $2),
                  kode AS (SELECT * FROM unnest($3::text[], $4::text[]) AS k(ml, master)),
                  resmi AS (
                      SELECT COALESCE(k.ml, h.komoditas_kode) AS komoditas_kode, h.kabupaten_kode AS kode_bps,
                             s.kode::text AS sumber, h.tanggal, h.harga::float8 AS harga
                        FROM harga_eksternal h
                        JOIN sumber_data s ON s.id = h.sumber_id AND s.kode IN ('SRC-BI', 'SRC-SP2KP')
                        LEFT JOIN kode k ON k.master = h.komoditas_kode
                       WHERE h.tipe = 'KONSUMEN' AND h.harga > 0
                         AND h.tanggal >= (SELECT MIN(asal) FROM t)
                         AND h.komoditas_kode <> ALL($5)
                      UNION ALL
                      SELECT f.komoditas_kode, f.kode_bps, c.sumber, c.tanggal, c.nilai
                        FROM ml_forecast_series f
                       CROSS JOIN LATERAL jsonb_to_recordset(f.seri_sumber -> 'crawler')
                             AS c(tanggal date, nilai float8, sumber text)
                       WHERE f.komoditas_kode = ANY($5) AND c.nilai > 0
                         AND f.cycle_id = (SELECT cycle_id FROM ml_training_cycles
                                            WHERE status IN ('BERHASIL', 'SEBAGIAN') AND NOT is_synthetic
                                              AND run_origin = 'live'
                                            ORDER BY cycle_timestamp DESC LIMIT 1)
                  )
             SELECT t.komoditas_kode::text, t.kode_bps::text, t.asal, t.periode, t.horizon_hari,
                    t.model_family::text, t.yhat, t.yhat_lower, t.yhat_upper, t.harga_terakhir, r.harga AS aktual
               FROM t
              CROSS JOIN LATERAL (
                    SELECT b.harga
                      FROM resmi a JOIN resmi b USING (komoditas_kode, kode_bps, sumber)
                     WHERE a.komoditas_kode = t.komoditas_kode AND a.kode_bps = t.kode_bps
                       AND a.tanggal = t.asal AND b.tanggal = t.periode
                       AND ABS(a.harga / t.harga_terakhir - 1) <= {TOLERANSI_SUMBER}
                     ORDER BY ABS(a.harga / t.harga_terakhir - 1), sumber
                     LIMIT 1) r"
        ))
        .bind(kode)
        .bind(kemarin)
        .bind(&ml)
        .bind(&master)
        .bind(&di_luar)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("realisasi", e))?;
        let (pertama, n_jatuh_tempo) = jatuh_tempo;
        let dasar = json!({
            "jatuh_tempo_pertama": pertama,
            "jumlah_jatuh_tempo": n_jatuh_tempo,
            // Due, but without a price of the same source on the target day (weekend, holiday, late publication).
            "tanpa_harga_pembanding": n_jatuh_tempo - i64::try_from(rows.len()).unwrap_or(n_jatuh_tempo),
        });
        if rows.is_empty() {
            let mut v = dasar;
            v["tersedia"] = json!(false);
            v["alasan"] = json!(match pertama {
                None => "Belum ada prediksi terbit yang bisa dibandingkan dengan harga nyata.",
                Some(d) if d > kemarin => "Belum ada prediksi terbit yang jatuh tempo.",
                Some(_) => "Prediksi yang jatuh tempo belum punya harga nyata dari sumber yang sama.",
            });
            return Ok(v);
        }
        let mut v = ringkas(&rows, kode.is_some());
        for (k, isi) in dasar.as_object().into_iter().flatten() {
            v[k] = isi.clone();
        }
        // Codes of the cycles stay inside; the figures carry none.
        v["komoditas_kode"] = json!(kode.map(kode_tampilan));
        v["tersedia"] = json!(true);
        v["alasan"] = Value::Null;
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn baris(hari: u32, h: i32, yhat: f64, aktual: f64) -> Realisasi {
        let asal = NaiveDate::from_ymd_opt(2026, 12, hari).unwrap();
        Realisasi {
            komoditas_kode: "CBM-KRT".into(),
            kode_bps: "1171".into(),
            asal,
            periode: asal + chrono::TimeDelta::days(i64::from(h)),
            horizon_hari: h,
            model_family: "gabungan_model".into(),
            yhat,
            yhat_lower: yhat * 0.9,
            yhat_upper: yhat * 1.1,
            harga_terakhir: 100.0,
            aktual,
        }
    }

    #[test]
    fn realised_figures_have_their_period_and_no_interval_for_the_last_price() {
        let v = ringkas(&[baris(1, 7, 110.0, 100.0), baris(2, 7, 104.0, 80.0)], true);
        assert_eq!((&v["jumlah_titik"], &v["jumlah_seri"]), (&json!(2), &json!(1)));
        assert_eq!(
            (&v["target_dari"], &v["target_sampai"]),
            (&json!("2026-12-08"), &json!("2026-12-09"))
        );
        assert_eq!(v["data_sedikit"], true);
        let u = v["ukuran"].as_array().unwrap();
        assert_eq!(u.len(), 1, "tanpa gabungan selama 14 dan 30 hari kosong");
        assert_eq!(u[0]["horizon_hari"], 7);
        assert_eq!(u[0]["ukuran"]["model"]["mape"], 20.0);
        assert_eq!(u[0]["ukuran"]["harga_terakhir"]["mape"], 12.5);
        assert_eq!(u[0]["ukuran"]["model"]["cakupan_80_pct"], 50.0);
        assert!(u[0]["ukuran"]["harga_terakhir"]["cakupan_80_pct"].is_null());
        assert!(u[0]["ukuran"]["ik95"].is_null() && u[0]["ukuran"]["ik95_alasan"].is_string());
        assert!(ringkas(&[], true).is_null());
    }
}

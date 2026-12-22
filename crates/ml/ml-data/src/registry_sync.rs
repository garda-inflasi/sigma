//! Publishes the winners of a successful live cycle to the model registry the prediction pages read
//! (`model_registry` + `prediksi_harga`), inside the same transaction as `ml_predictions`.
//!
//! * One `KANDIDAT` row per commodity: `versi = ml-<cycle_id>`, `kode = ML-<cycle_id>-<komoditas>`,
//!   `metrics.sumber = SIKLUS_ML`, the median out-of-sample MAPE of its series and the per-regency champions.
//! * One `prediksi_harga` row per regency and horizon day 1..=30, dated from the series' own last observation.
//! * Only rows this sync owns are ever changed: `PRODUKSI`/`ARSIP` rows and `sumber = 'DEMO'` stay untouched,
//!   and a cycle row referenced by `model_promosi` is never deleted.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{NaiveDate, TimeDelta};
use ml_domain::entities::{CycleOutputs, ForecastResult};
use ml_domain::enums::ModelFamily;
use ml_domain::errors::DomainError;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};

/// `metrics.sumber` of every registry row written here.
pub const SUMBER_SIKLUS: &str = "SIKLUS_ML";
/// Cycles whose candidate rows are kept.
pub const RETAINED_CYCLES: i64 = 3;
pub const PATH_DAYS: usize = 30;

/// (code in the cycle, code shown to users). Same table as `crates/contexts/prediksi/src/komoditas.rs`,
/// repeated because the ML binary must not depend on the web contexts; a test keeps the two in step.
const DISPLAY_CODES: &[(&str, &str)] = &[
    ("BRS-PRE", "BRS-PRM"),
    ("CBR-MRH", "CBR-RWT"),
    ("DGG-AYM", "DAG-AYM"),
    ("DGG-SPI", "DAG-SPI"),
    ("TLR-AYM", "TLR"),
    ("MYK", "MYK-KMS"),
    ("CBM-BSR", "CBM-BSR"),
    ("CBR-HJU", "CBR-HJU"),
];

/// Commodity code of the master table for a code used in the cycle.
pub fn display_code(kode_ml: &str) -> &str {
    DISPLAY_CODES
        .iter()
        .find(|(ml, _)| *ml == kode_ml)
        .map_or(kode_ml, |(_, shown)| shown)
}

/// What one sync wrote.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RegistrySync {
    pub model: usize,
    pub prediksi: usize,
    pub dilewati: Vec<String>,
    pub dihapus: usize,
}

fn round_idr(v: f64) -> i32 {
    v.round().clamp(1.0, f64::from(i32::MAX)) as i32
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    })
}

fn series_mape(fc: &ForecastResult) -> Option<f64> {
    fc.metrics
        .get("mape")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
}

/// Family that won most series of a commodity (ties by key, so the choice is stable).
fn dominant_family(series: &[&ForecastResult]) -> ModelFamily {
    let mut counts: BTreeMap<&'static str, (usize, ModelFamily)> = BTreeMap::new();
    for fc in series {
        counts
            .entry(fc.model_name.as_str())
            .or_insert((0, fc.model_name))
            .0 += 1;
    }
    counts
        .into_values()
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.as_str().cmp(a.1.as_str())))
        .map_or(ModelFamily::Naive, |(_, f)| f)
}

/// Share of every evidence group across the cards of a commodity's series.
fn feature_importance(series: &[&ForecastResult]) -> Value {
    let mut weight: BTreeMap<String, (String, f64)> = BTreeMap::new();
    for fc in series {
        for card in fc.detail.kartu_kendala.as_array().into_iter().flatten() {
            let Some(group) = card["kelompok"].as_str() else {
                continue;
            };
            let w = card["kontribusi_pct"]
                .as_f64()
                .map(f64::abs)
                .or_else(|| card["skor"].as_f64())
                .unwrap_or(0.0);
            let label = card["judul"].as_str().unwrap_or(group).to_string();
            let slot = weight.entry(group.to_string()).or_insert((label, 0.0));
            slot.1 += w.max(0.0);
        }
    }
    let total: f64 = weight.values().map(|(_, w)| w).sum();
    let mut items: Vec<(String, String, f64)> = weight.into_iter().map(|(g, (l, w))| (g, l, w)).collect();
    items.sort_by(|a, b| b.2.total_cmp(&a.2));
    Value::Array(
        items
            .into_iter()
            .filter(|(_, _, w)| total > 0.0 && *w > 0.0)
            .map(|(g, label, w)| json!({ "kelompok": g, "nama": label, "bobot": (w / total * 1000.0).round() / 1000.0 }))
            .collect(),
    )
}

/// One row per horizon day, with the interval kept around the point after rounding.
fn prediction_rows(fc: &ForecastResult, cutoff: NaiveDate) -> Vec<(NaiveDate, i32, i32, i32, i32)> {
    fc.detail
        .path
        .iter()
        .filter(|q| (1..=PATH_DAYS as u32).contains(&q.horizon_days))
        .filter(|q| [q.p10, q.p50, q.p90].iter().all(|v| v.is_finite() && *v > 0.0))
        .map(|q| {
            let nilai = round_idr(q.p50);
            let bawah = round_idr(q.p10).min(nilai);
            let atas = round_idr(q.p90).max(nilai);
            (
                cutoff + TimeDelta::days(i64::from(q.horizon_days)),
                q.horizon_days as i32,
                nilai,
                bawah,
                atas,
            )
        })
        .collect()
}

/// Write the cycle's winners and drop candidate rows of older cycles; see the module docs.
pub async fn sync_registry(
    tx: &mut Transaction<'_, Postgres>,
    outputs: &CycleOutputs,
) -> Result<RegistrySync, DomainError> {
    let storage =
        |what: &str, e: sqlx::Error| DomainError::Storage(format!("gagal {what} registri model: {e}"));
    let ready: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.model_registry') IS NOT NULL AND to_regclass('public.prediksi_harga') IS NOT NULL",
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| storage("memeriksa", e))?;
    let mut report = RegistrySync::default();
    if !ready {
        return Ok(report);
    }
    let master: BTreeSet<String> = sqlx::query_scalar("SELECT kode FROM public.komoditas")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| storage("membaca komoditas", e))?
        .into_iter()
        .collect();
    let regencies: BTreeSet<String> = sqlx::query_scalar("SELECT kode FROM public.kabupaten")
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| storage("membaca kabupaten", e))?
        .into_iter()
        .collect();

    let mut by_commodity: BTreeMap<&str, Vec<&ForecastResult>> = BTreeMap::new();
    for fc in &outputs.forecasts {
        let kode = display_code(&fc.commodity_code);
        let usable = fc.detail.cutoff_data.is_some()
            && fc.detail.path.len() >= PATH_DAYS
            && master.contains(kode)
            && regencies.contains(&fc.regency_code);
        if usable {
            by_commodity.entry(kode).or_default().push(fc);
        }
    }

    let s = &outputs.summary;
    let versi = format!("ml-{}", s.cycle_id);
    for (kode, series) in &by_commodity {
        let Some(mape) = median(series.iter().filter_map(|fc| series_mape(fc)).collect()) else {
            report.dilewati.push(format!("{kode}: belum ada MAPE uji mundur"));
            continue;
        };
        let family = dominant_family(series);
        let cutoff = series.iter().filter_map(|fc| fc.detail.cutoff_data).max();
        let per_series: serde_json::Map<String, Value> = series
            .iter()
            .map(|fc| {
                let entry = json!({
                    "sumber_harga": fc.detail.sumber_harga,
                    "family": fc.model_name.as_str(),
                    "mape": series_mape(fc),
                    "cutoff_data": fc.detail.cutoff_data,
                    "komoditas_siklus": fc.commodity_code,
                });
                (fc.regency_code.clone(), entry)
            })
            .collect();
        let metrics = json!({
            "sumber": SUMBER_SIKLUS,
            "cycle_id": s.cycle_id,
            "cutoff_data": cutoff,
            "seri": per_series,
        });
        let catatan = format!(
            "Dilatih otomatis oleh siklus ML {} dari harga crawler resmi dan entri lapangan tervalidasi. \
             Model per kabupaten/kota dipilih dengan uji mundur walk-forward (refit tiap lipatan); MAPE = median \
             galat luar-sampel {} seri. Bukan jaminan akurasi ke depan.",
            s.cycle_id,
            series.len()
        );
        let row = sqlx::query(
            r#"
            INSERT INTO model_registry (
                komoditas_kode, nama, versi, mape, status, dilatih_pada, algorithm, metrics,
                feature_importance, sumber, catatan, kode, artefak_uri
            ) VALUES ($1, $2, $3, $4, 'KANDIDAT', $5, $6, $7, $8, 'MODEL', $9, $10, $11)
            ON CONFLICT (komoditas_kode, versi) DO UPDATE
            SET nama = EXCLUDED.nama, mape = EXCLUDED.mape, dilatih_pada = EXCLUDED.dilatih_pada,
                algorithm = EXCLUDED.algorithm, metrics = EXCLUDED.metrics,
                feature_importance = EXCLUDED.feature_importance, catatan = EXCLUDED.catatan
            WHERE model_registry.status = 'KANDIDAT' AND model_registry.sumber = 'MODEL'
            RETURNING id
            "#,
        )
        .bind(kode)
        .bind(format!("Siklus ML · {}", family.label()))
        .bind(&versi)
        .bind(mape)
        .bind(s.cycle_timestamp)
        .bind(family.as_str())
        .bind(&metrics)
        .bind(feature_importance(series))
        .bind(&catatan)
        .bind(format!("ML-{}-{kode}", s.cycle_id))
        .bind(format!("ml://siklus/{}", s.cycle_id))
        .fetch_optional(&mut **tx)
        .await
        .map_err(|e| storage("menulis", e))?;
        let Some(row) = row else {
            report.dilewati.push(format!(
                "{kode}: versi {versi} sudah dipromosikan atau bukan milik siklus"
            ));
            continue;
        };
        let model_id: i64 = row.try_get("id").map_err(|e| storage("membaca id", e))?;
        sqlx::query("DELETE FROM prediksi_harga WHERE model_id = $1")
            .bind(model_id)
            .execute(&mut **tx)
            .await
            .map_err(|e| storage("mengganti prediksi", e))?;

        let (mut kab, mut tanggal, mut horizon, mut nilai, mut bawah, mut atas, mut faktor, mut dasar) =
            (vec![], vec![], vec![], vec![], vec![], vec![], vec![], vec![]);
        for fc in series {
            let Some(cut) = fc.detail.cutoff_data else {
                continue;
            };
            let kartu = if fc.detail.kartu_kendala.is_array() {
                fc.detail.kartu_kendala.to_string()
            } else {
                "[]".into()
            };
            for (t, h, n, b, a) in prediction_rows(fc, cut) {
                kab.push(fc.regency_code.clone());
                tanggal.push(t);
                horizon.push(h);
                nilai.push(n);
                bawah.push(b);
                atas.push(a);
                faktor.push(kartu.clone());
                dasar.push(round_idr(fc.latest_price));
            }
        }
        let written = sqlx::query(
            r#"
            INSERT INTO prediksi_harga (
                komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari, nilai, bawah, atas,
                model_versi, faktor, harga_dasar, sumber, model_id
            )
            SELECT $1, u.kab, u.tanggal, u.horizon, u.nilai, u.bawah, u.atas, $2, u.faktor::jsonb, u.dasar, 'MODEL', $3
            FROM UNNEST($4::text[], $5::date[], $6::int4[], $7::int4[], $8::int4[], $9::int4[], $10::text[], $11::int4[])
                 AS u(kab, tanggal, horizon, nilai, bawah, atas, faktor, dasar)
            "#,
        )
        .bind(kode)
        .bind(&versi)
        .bind(model_id)
        .bind(&kab)
        .bind(&tanggal)
        .bind(&horizon)
        .bind(&nilai)
        .bind(&bawah)
        .bind(&atas)
        .bind(&faktor)
        .bind(&dasar)
        .execute(&mut **tx)
        .await
        .map_err(|e| storage("menulis prediksi", e))?;
        report.model += 1;
        report.prediksi += written.rows_affected() as usize;
    }

    report.dihapus = prune_old_cycles(tx).await?;
    Ok(report)
}

/// Delete candidate rows of cycles older than the newest [`RETAINED_CYCLES`], with their predictions.
async fn prune_old_cycles(tx: &mut Transaction<'_, Postgres>) -> Result<usize, DomainError> {
    let storage =
        |what: &str, e: sqlx::Error| DomainError::Storage(format!("gagal {what} registri lama: {e}"));
    let victims: Vec<i64> = sqlx::query_scalar(
        r#"
        WITH siklus AS (
            SELECT versi, max(dilatih_pada) AS waktu
            FROM model_registry
            WHERE sumber = 'MODEL' AND metrics->>'sumber' = $1
            GROUP BY versi
        ), lama AS (
            SELECT versi FROM siklus ORDER BY waktu DESC, versi DESC OFFSET $2
        )
        SELECT r.id
        FROM model_registry r
        JOIN lama USING (versi)
        WHERE r.status = 'KANDIDAT' AND r.sumber = 'MODEL' AND r.metrics->>'sumber' = $1
          AND NOT EXISTS (
              SELECT 1 FROM model_promosi p WHERE p.model_id = r.id OR p.model_digantikan_id = r.id
          )
        "#,
    )
    .bind(SUMBER_SIKLUS)
    .bind(RETAINED_CYCLES)
    .fetch_all(&mut **tx)
    .await
    .map_err(|e| storage("memilih", e))?;
    if victims.is_empty() {
        return Ok(0);
    }
    // Separate statements: `prediksi_harga.model_id` is ON DELETE RESTRICT.
    sqlx::query("DELETE FROM prediksi_harga WHERE model_id = ANY($1)")
        .bind(&victims)
        .execute(&mut **tx)
        .await
        .map_err(|e| storage("menghapus prediksi", e))?;
    let removed = sqlx::query("DELETE FROM model_registry WHERE id = ANY($1)")
        .bind(&victims)
        .execute(&mut **tx)
        .await
        .map_err(|e| storage("menghapus", e))?;
    Ok(removed.rows_affected() as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ml_domain::entities::{ForecastDetail, QuantilePoint};

    #[test]
    fn display_codes_match_the_prediction_context_table() {
        let source = include_str!("../../../contexts/prediksi/src/komoditas.rs");
        let table = &source[source.find("const PETA").unwrap_or(0)..];
        let table = &table[..table.find("];").unwrap_or(table.len())];
        let entries = table
            .lines()
            .filter(|l| l.trim_start().starts_with("(\""))
            .count();
        assert_eq!(
            entries,
            DISPLAY_CODES.len(),
            "tabel kode komoditas berbeda jumlahnya"
        );
        for (ml, shown) in DISPLAY_CODES {
            assert!(
                table.contains(&format!("(\"{ml}\", \"{shown}\"")),
                "{ml} -> {shown} tidak ada di PETA"
            );
        }
        assert_eq!(display_code("BRS-PRE"), "BRS-PRM");
        assert_eq!(display_code("BRS-MED"), "BRS-MED");
    }

    #[test]
    fn prediction_rows_keep_the_interval_around_the_point_after_rounding() {
        let cut = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let path: Vec<QuantilePoint> = (1..=30)
            .map(|h| QuantilePoint {
                horizon_days: h,
                target_date: cut + TimeDelta::days(i64::from(h)),
                p10: 10_000.4,
                p50: 10_000.6,
                p90: if h == 3 { f64::NAN } else { 10_000.7 },
            })
            .collect();
        let fc = ForecastResult {
            commodity_code: "BRS-PRE".into(),
            regency_code: "1171".into(),
            latest_price: 10_000.0,
            latest_date: cut,
            unit: "Rp/kg".into(),
            model_name: ModelFamily::HoltWinters,
            is_fallback: false,
            reason: String::new(),
            metrics: BTreeMap::from([("mape".to_string(), json!(2.5))]),
            quantiles: vec![],
            candidate_count: None,
            cluster_id: None,
            history: vec![],
            detail: ForecastDetail {
                cutoff_data: Some(cut),
                path,
                ..ForecastDetail::default()
            },
        };
        let rows = prediction_rows(&fc, cut);
        assert_eq!(rows.len(), 29, "a non-finite day is left out");
        let (t, h, n, b, a) = rows[0];
        assert_eq!((t, h), (cut + TimeDelta::days(1), 1));
        assert!(b <= n && n <= a);
        assert_eq!(median(vec![3.0, 1.0, 2.0, 10.0]), Some(2.5));
        assert_eq!(dominant_family(&[&fc, &fc]), ModelFamily::HoltWinters);
    }
}

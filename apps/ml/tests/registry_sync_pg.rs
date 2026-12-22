//! Registry sync of a live cycle against real PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeDelta};
use ml_data::serving_writer::commit_to_postgres_with_origin;
use ml_domain::entities::{CycleOutputs, CycleSummary, ForecastDetail, ForecastResult, QuantilePoint};
use ml_domain::enums::{CycleStatus, ModelFamily};
use serde_json::json;
use sqlx::{PgPool, Row};

const CYCLES: [&str; 4] = ["C19991220T01Z", "C19991220T02Z", "C19991220T03Z", "C19991220T04Z"];

fn forecast(kode: &str, kab: &str, cutoff: NaiveDate, mape: f64) -> ForecastResult {
    let path: Vec<QuantilePoint> = (1..=30)
        .map(|h| QuantilePoint {
            horizon_days: h,
            target_date: cutoff + TimeDelta::days(i64::from(h)),
            p10: 39_000.4,
            p50: 40_000.0 + f64::from(h),
            p90: 41_000.6,
        })
        .collect();
    ForecastResult {
        commodity_code: kode.into(),
        regency_code: kab.into(),
        latest_price: 40_000.0,
        latest_date: cutoff,
        unit: "Rp/kg".into(),
        model_name: ModelFamily::HoltWinters,
        is_fallback: false,
        reason: "uji".into(),
        metrics: BTreeMap::from([
            ("mape".to_string(), json!(mape)),
            ("rmse".to_string(), json!(500.0)),
        ]),
        quantiles: path
            .iter()
            .filter(|q| [7, 14, 30].contains(&q.horizon_days))
            .copied()
            .collect(),
        candidate_count: Some(7),
        cluster_id: None,
        history: vec![],
        detail: ForecastDetail {
            cutoff_data: Some(cutoff),
            path,
            sumber_harga: "FUSI".into(),
            model_terpilih: json!({ "family": "holt_winters", "kandidat": [] }),
            seri_sumber: json!({ "crawler": [], "lapangan": [] }),
            kartu_kendala: json!([
                { "kelompok": "TREN", "judul": "Tren harga", "kontribusi_pct": 1.5, "skor": 0.6 },
                { "kelompok": "CUACA", "judul": "Cuaca & iklim", "kontribusi_pct": -1.0, "skor": 0.4 }
            ]),
            peringatan: json!([]),
        },
    }
}

fn outputs(cycle_id: &str, hour: i64) -> CycleOutputs {
    let at = DateTime::parse_from_rfc3339("1999-12-20T00:00:00Z")
        .unwrap()
        .to_utc()
        + TimeDelta::hours(hour);
    let cutoff = NaiveDate::from_ymd_opt(1999, 12, 19).unwrap();
    CycleOutputs {
        summary: CycleSummary {
            cycle_id: cycle_id.into(),
            cycle_timestamp: at,
            data_cutoff: cutoff + TimeDelta::days(1),
            duration_ms: Some(1),
            status: CycleStatus::Succeeded,
            message: "uji registri".into(),
            code_version: "uji".into(),
            target_inflasi: Some("INDEKS_PANGAN".into()),
            counts: BTreeMap::new(),
            model_metrics: json!({}),
        },
        forecasts: vec![
            forecast("CBM-KRT", "1171", cutoff, 4.0),
            forecast("CBM-KRT", "1106", cutoff, 6.0),
            forecast("CBM-KRT", "1108", cutoff - TimeDelta::days(1), 8.0),
            // Cycle code of premium rice; shown as BRS-PRM.
            forecast("BRS-PRE", "1171", cutoff, 2.0),
            // Display code MYK-KMS is not in the master table: no registry row for it.
            forecast("MYK", "1171", cutoff, 1.0),
        ],
        clusters: vec![],
        risk_predictions: vec![],
        xai: vec![],
        ews_signals: vec![],
        macro_indicators: vec![],
    }
}

async fn commit(pool: &PgPool, cycle: &str, hour: i64, synthetic: bool) {
    let origin = if synthetic { "shadow" } else { "live" };
    commit_to_postgres_with_origin(
        pool,
        &outputs(cycle, hour),
        "uji",
        "s3://uji",
        "s3://uji/m",
        synthetic,
        origin,
    )
    .await
    .unwrap();
}

async fn clear(pool: &PgPool) {
    let versions: Vec<String> = CYCLES.iter().map(|c| format!("ml-{c}")).collect();
    sqlx::query("DELETE FROM model_promosi WHERE kode LIKE 'UJI-SIKLUS-%'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM prediksi_harga WHERE model_versi = ANY($1)")
        .bind(&versions)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM model_registry WHERE versi = ANY($1)")
        .bind(&versions)
        .execute(pool)
        .await
        .unwrap();
    for table in [
        "ml_forecast_series",
        "ml_predictions",
        "ml_xai_explanations",
        "ml_training_cycles",
    ] {
        let sql = format!("DELETE FROM {table} WHERE cycle_id = ANY($1)");
        let _ = sqlx::query(&sql).bind(CYCLES).execute(pool).await;
    }
}

async fn cycle_rows(pool: &PgPool) -> BTreeMap<(String, String), (i64, String, i64)> {
    let rows = sqlx::query(
        r#"
        SELECT r.versi, r.komoditas_kode, r.id, r.status::text AS status,
               (SELECT count(*) FROM prediksi_harga p WHERE p.model_id = r.id) AS n
        FROM model_registry r WHERE r.metrics->>'sumber' = 'SIKLUS_ML' AND r.versi LIKE 'ml-C1999%'
        "#,
    )
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|r| {
            let key = (r.get::<String, _>("versi"), r.get::<String, _>("komoditas_kode"));
            (key, (r.get("id"), r.get("status"), r.get("n")))
        })
        .collect()
}

#[tokio::test]
async fn live_cycles_sync_candidates_with_retention_and_never_touch_other_rows_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    clear(&pool).await;
    let others = |pool: PgPool| async move {
        sqlx::query_scalar::<_, String>(
            "SELECT string_agg(id || ':' || status || ':' || versi || ':' || mape, ',' ORDER BY id) FROM model_registry \
             WHERE coalesce(metrics->>'sumber', '') <> 'SIKLUS_ML'",
        )
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let before = others(pool.clone()).await;

    // A synthetic cycle never reaches the registry.
    commit(&pool, CYCLES[0], 1, true).await;
    assert!(cycle_rows(&pool).await.is_empty());
    clear(&pool).await;

    commit(&pool, CYCLES[0], 1, false).await;
    let rows = cycle_rows(&pool).await;
    let first = format!("ml-{}", CYCLES[0]);
    let krt = &rows[&(first.clone(), "CBM-KRT".to_string())];
    assert_eq!(
        (krt.1.as_str(), krt.2),
        ("KANDIDAT", 90),
        "three regencies × 30 days"
    );
    assert_eq!(
        rows[&(first.clone(), "BRS-PRM".to_string())].2,
        30,
        "cycle code mapped to the master code"
    );
    let reg = sqlx::query(
        "SELECT mape::float8 AS mape, algorithm, sumber, kode, nama, metrics, feature_importance FROM model_registry WHERE id = $1",
    )
    .bind(krt.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        (reg.get::<f64, _>("mape") - 6.0).abs() < 1e-9,
        "median of 4, 6, 8"
    );
    assert_eq!(reg.get::<String, _>("sumber"), "MODEL");
    assert_eq!(reg.get::<String, _>("kode"), format!("ML-{}-CBM-KRT", CYCLES[0]));
    assert_eq!(reg.get::<String, _>("algorithm"), "holt_winters");
    let metrics: serde_json::Value = reg.get("metrics");
    assert_eq!(metrics["seri"]["1108"]["cutoff_data"], "1999-12-18");
    assert_eq!(metrics["seri"]["1171"]["sumber_harga"], "FUSI");
    let importance: serde_json::Value = reg.get("feature_importance");
    assert_eq!(importance[0]["kelompok"], "TREN");
    let p = sqlx::query(
        "SELECT tanggal_target, nilai, bawah, atas, harga_dasar, faktor, model_versi FROM prediksi_harga \
         WHERE model_id = $1 AND kabupaten_kode = '1108' AND horizon_hari = 1",
    )
    .bind(krt.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        p.get::<NaiveDate, _>("tanggal_target"),
        NaiveDate::from_ymd_opt(1999, 12, 19).unwrap()
    );
    let (nilai, bawah, atas): (i32, i32, i32) = (p.get("nilai"), p.get("bawah"), p.get("atas"));
    assert!(bawah <= nilai && nilai <= atas && nilai == 40_001);
    assert_eq!(p.get::<i32, _>("harga_dasar"), 40_000);
    assert_eq!(p.get::<serde_json::Value, _>("faktor")[0]["kelompok"], "TREN");
    assert_eq!(p.get::<String, _>("model_versi"), first);
    let series = sqlx::query("SELECT model_terpilih, cutoff_data FROM ml_forecast_series WHERE cycle_id = $1 AND kode_bps = '1108'")
        .bind(CYCLES[0])
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        series.get::<serde_json::Value, _>("model_terpilih")["family"],
        "holt_winters"
    );
    assert_eq!(
        series.get::<Option<NaiveDate>, _>("cutoff_data"),
        NaiveDate::from_ymd_opt(1999, 12, 18)
    );

    // The first cycle's chili row is promoted elsewhere in the audit trail: it must survive retention.
    let user: Option<String> = sqlx::query_scalar("SELECT id::text FROM pengguna LIMIT 1")
        .fetch_optional(&pool)
        .await
        .unwrap();
    let promoted = user.is_some();
    if let Some(user) = user {
        sqlx::query(
            "INSERT INTO model_promosi (model_id, komoditas_kode, aksi, status_lama, status_baru, oleh, kode) \
             VALUES ($1, 'CBM-KRT', 'PROMOSI', 'KANDIDAT', 'KANDIDAT', $2::uuid, 'UJI-SIKLUS-1')",
        )
        .bind(krt.0)
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    }
    commit(&pool, CYCLES[1], 2, false).await;
    // An archived cycle row is no longer the sync's: a rerun leaves it alone and retention never deletes it.
    let second = format!("ml-{}", CYCLES[1]);
    sqlx::query("UPDATE model_registry SET status = 'ARSIP' WHERE versi = $1 AND komoditas_kode = 'BRS-PRM'")
        .bind(&second)
        .execute(&pool)
        .await
        .unwrap();
    commit(&pool, CYCLES[1], 2, false).await;
    commit(&pool, CYCLES[2], 3, false).await;
    commit(&pool, CYCLES[3], 4, false).await;
    commit(&pool, CYCLES[3], 4, false).await; // idempotent rerun of the same hour

    let rows = cycle_rows(&pool).await;
    let has = |cycle: &str, kode: &str| rows.contains_key(&(format!("ml-{cycle}"), kode.to_string()));
    assert_eq!(has(CYCLES[0], "CBM-KRT"), promoted, "referenced by model_promosi");
    assert!(!has(CYCLES[0], "BRS-PRM"), "outside the newest three cycles");
    assert!(rows.keys().all(|(_, kode)| kode != "MYK" && kode != "MYK-KMS"));
    assert_eq!(rows[&(second.clone(), "BRS-PRM".to_string())].1, "ARSIP");
    for cycle in &CYCLES[1..] {
        let r = &rows[&(format!("ml-{cycle}"), "CBM-KRT".to_string())];
        assert_eq!(r.2, 90, "{cycle}: predictions replaced, not duplicated");
    }
    assert_eq!(
        others(pool.clone()).await,
        before,
        "DEMO, PRODUKSI and other MODEL rows untouched"
    );
    clear(&pool).await;
}

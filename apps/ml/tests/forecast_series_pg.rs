//! Per-series facts written next to the predictions, against real PostgreSQL. Skipped unless `TEST_DATABASE_URL` is set.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use ml_data::serving_writer::commit_to_postgres_with_origin;
use ml_domain::entities::{CycleOutputs, CycleSummary, ForecastResult, ObservedPrice, QuantilePoint};
use ml_domain::enums::{CycleStatus, ModelFamily};
use serde_json::{Value, json};
use sqlx::PgPool;

const REGENCY: &str = "1171";

fn outputs(cycle_id: &str, at: DateTime<Utc>, mape: Option<f64>) -> CycleOutputs {
    let day = NaiveDate::from_ymd_opt(1999, 12, 20).unwrap();
    CycleOutputs {
        summary: CycleSummary {
            cycle_id: cycle_id.into(),
            cycle_timestamp: at,
            data_cutoff: day,
            duration_ms: Some(1),
            status: CycleStatus::Succeeded,
            message: "uji".into(),
            code_version: "uji".into(),
            target_inflasi: Some("INDEKS_PANGAN".into()),
            counts: BTreeMap::new(),
            model_metrics: json!({}),
        },
        forecasts: vec![ForecastResult {
            commodity_code: "CBM-KRT".into(),
            regency_code: REGENCY.into(),
            latest_price: 51_500.0,
            latest_date: day - TimeDelta::days(1),
            unit: "Rp/kg".into(),
            model_name: ModelFamily::Naive,
            is_fallback: true,
            reason: "uji".into(),
            metrics: BTreeMap::from([
                ("mape".to_string(), json!(mape)),
                ("mape_baseline".to_string(), json!(mape)),
                ("psi".to_string(), json!(0.2)),
            ]),
            quantiles: vec![QuantilePoint {
                horizon_days: 7,
                target_date: day + TimeDelta::days(7),
                p10: 50_000.0,
                p50: 51_500.0,
                p90: 53_000.0,
            }],
            candidate_count: Some(2),
            cluster_id: None,
            history: vec![ObservedPrice {
                tanggal: day - TimeDelta::days(1),
                harga: 51_500.0,
            }],
            detail: Default::default(),
        }],
        clusters: vec![],
        risk_predictions: vec![],
        xai: vec![],
        ews_signals: vec![],
        macro_indicators: vec![],
    }
}

#[tokio::test]
async fn cycle_commit_stores_the_last_price_and_keeps_history_of_the_newest_cycle_only_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    // Old timestamps, so that no reader of the shared test database picks these up as the latest cycle.
    let at = DateTime::parse_from_rfc3339("1999-12-20T01:00:00Z")
        .unwrap()
        .to_utc();
    let ids = ["C19991220T01Z", "C19991220T02Z"];
    let clear = async || {
        sqlx::query("DELETE FROM ml_predictions WHERE cycle_id = ANY($1)")
            .bind(ids)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM ml_training_cycles WHERE cycle_id = ANY($1)")
            .bind(ids)
            .execute(&pool)
            .await
            .unwrap();
    };
    clear().await;

    commit_to_postgres_with_origin(&pool, &outputs(ids[0], at, None), "uji", "p", "m", false, "live")
        .await
        .unwrap();
    let newer = outputs(ids[1], at + TimeDelta::hours(1), Some(4.5));
    // The same cycle twice: rows are replaced, not duplicated.
    for _ in 0..2 {
        commit_to_postgres_with_origin(&pool, &newer, "uji", "p", "m", false, "live")
            .await
            .unwrap();
    }

    let rows: Vec<Value> = sqlx::query_scalar(
        "SELECT to_jsonb(t) FROM (
             SELECT cycle_id, harga_terakhir, tanggal_terakhir, mape, mape_baseline, is_fallback, riwayat
             FROM ml_forecast_series WHERE cycle_id = ANY($1) ORDER BY cycle_id) t",
    )
    .bind(ids)
    .fetch_all(&pool)
    .await
    .unwrap();
    clear().await;
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ml_forecast_series WHERE cycle_id = ANY($1)")
        .bind(ids)
        .fetch_one(&pool)
        .await
        .unwrap();

    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0]["mape"],
        Value::Null,
        "an untested model has no error, not 0%"
    );
    assert_eq!(rows[0]["riwayat"], json!([]));
    assert_eq!(rows[1]["harga_terakhir"], 51_500.0);
    assert_eq!(rows[1]["tanggal_terakhir"], "1999-12-19");
    assert_eq!(rows[1]["mape_baseline"], 4.5);
    assert_eq!(
        rows[1]["riwayat"],
        json!([{ "tanggal": "1999-12-19", "harga": 51_500.0 }])
    );
    assert_eq!(left, 0, "rows follow their cycle");
}

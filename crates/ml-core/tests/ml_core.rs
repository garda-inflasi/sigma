//! Pure unit tests for `ml-core` (`#22`–`#28`): schema guard, medallion, feature coverage,
//! model registry (`gnn` flag), TreeSHAP efficiency & non-silent attribution, and 5-stage DAG.
#![allow(clippy::expect_used)]

use chrono::NaiveDate;
use ml_core::data::gold_writer::gold_partition_key;
use ml_core::data::raw_reader::group_raw_to_series;
use ml_core::domain::cycle::{CycleContext, RunOrigin, StageStatus};
use ml_core::domain::dataset::{PriceSeries, RawPriceRecord};
use ml_core::domain::model::{MlCoreError, ModelFamily};
use ml_core::eval::promotion_gate::evaluate_promotion_gate;
use ml_core::eval::metrics::compute_metrics;
use ml_core::features::panel::build_panel;
use ml_core::models::kmeans::KmeansClusterer;
use ml_core::models::registry::resolve_forecaster;
use ml_core::domain::ports::RegionClusterer;
use ml_core::pipeline::orchestrator::run_dag;
use ml_core::post::attribution::build_attribution_summary;
use ml_core::post::treeshap::{check_efficiency_axiom, compute_linear_shap};

fn sample_series() -> Vec<PriceSeries> {
    let base = NaiveDate::from_ymd_opt(2026, 12, 1).expect("date");
    let dates: Vec<NaiveDate> = (0..10)
        .filter_map(|d| base.checked_add_signed(chrono::TimeDelta::days(d)))
        .collect();
    let values: Vec<f64> = (0..10).map(|i| 14_000.0 + (i as f64) * 50.0).collect();
    vec![PriceSeries {
        commodity_code: "CBM-KRT".into(),
        regency_code: "1171".into(),
        dates,
        values,
    }]
}

#[test]
fn medallion_schema_guard_and_gold_key() {
    let d = NaiveDate::from_ymd_opt(2026, 12, 21).expect("date");
    let valid = vec![RawPriceRecord {
        komoditas_kode: "BRS-MED".into(),
        kabupaten_kode: "1171".into(),
        tanggal: d,
        harga: 14_500.0,
        sumber: "PIHPS".into(),
    }];
    assert_eq!(group_raw_to_series(&valid).expect("ok").len(), 1);

    let invalid = vec![RawPriceRecord {
        komoditas_kode: "BRS-MED".into(),
        kabupaten_kode: "1171".into(),
        tanggal: d,
        harga: -1.0,
        sumber: "PIHPS".into(),
    }];
    assert!(matches!(
        group_raw_to_series(&invalid),
        Err(MlCoreError::Validation(_))
    ));

    let ctx = CycleContext::new("cyc-1", RunOrigin::Shadow);
    assert!(ctx.is_synthetic);
    assert_eq!(
        gold_partition_key(&ctx, "predictions").expect("ok"),
        "gold/shadow/predictions/cycle=cyc-1/part-0.parquet"
    );
}

#[test]
fn features_panel_tracks_missing_weather_and_model_registry_guards_gnn() {
    let s = sample_series();
    let empty_weather = build_panel("cyc-1", &s, &[]);
    assert!(!empty_weather.metadata.has_weather);
    assert_eq!(empty_weather.metadata.weather_coverage_pct, 0.0);
    assert!(empty_weather.rows[0].rain_7d_sum.is_none());

    let with_weather = build_panel("cyc-2", &s, &[12.5]);
    assert!(with_weather.metadata.has_weather);
    assert_eq!(with_weather.rows[0].rain_7d_sum, Some(12.5));

    let km = KmeansClusterer { k: 2 };
    let clusters = km
        .fit_predict(&["1171".into(), "1174".into()], &[vec![1.0], vec![2.0]])
        .expect("ok");
    assert_eq!(clusters.len(), 2);

    #[cfg(not(feature = "gnn"))]
    assert!(matches!(
        resolve_forecaster(ModelFamily::PytorchGnn),
        Err(MlCoreError::UnsupportedModelFamily(_))
    ));
}

#[test]
fn treeshap_efficiency_and_non_silent_attribution() {
    let shap = compute_linear_shap(&[10.0, 4.0], &[6.0, 4.0], &[0.5, 2.0]).expect("ok");
    assert!(check_efficiency_axiom(100.0, &shap, 102.0, 1e-6).is_ok());

    let xai = build_attribution_summary(
        "CBM-KRT",
        "1171",
        "treeshap",
        &[("lag_7", Some(0.05)), ("cuaca_hujan_7", None)],
    );
    assert_eq!(xai.factors.len(), 1);
    assert_eq!(xai.missing_features, vec!["cuaca_hujan_7"]);

    let m = compute_metrics(&[100.0, 200.0], &[102.0, 198.0]).expect("ok");
    assert!(evaluate_promotion_gate(&m, 5.0, 2).approved);
    assert!(!evaluate_promotion_gate(&m, 5.0, 10).approved);
}

#[test]
fn dag_records_all_five_checkpoints_and_isolates_train_failure() {
    let ctx = CycleContext::new("cyc-dag", RunOrigin::Live);
    let s = sample_series();

    let ok = run_dag(&ctx, &s, &[], ModelFamily::Naive, &[7, 14]).expect("ok");
    assert_eq!(ok.checkpoints.len(), 5);
    assert_eq!(ok.checkpoints[0].stage, "ingest");
    assert_eq!(ok.checkpoints[4].stage, "post");
    assert!(ok.xai[0].missing_features.contains(&"cuaca_hujan_7".to_string()));

    // Force train failure via Kmeans (unsupported as forecaster) -> eval & post are Skipped.
    let (_err, cps) =
        run_dag(&ctx, &s, &[], ModelFamily::Kmeans, &[7, 14]).expect_err("must fail");
    assert_eq!(cps[2].stage, "train");
    assert_eq!(cps[2].status, StageStatus::Failed);
    assert_eq!(cps[3].stage, "eval");
    assert_eq!(cps[3].status, StageStatus::Skipped);
    assert_eq!(cps[4].stage, "post");
    assert_eq!(cps[4].status, StageStatus::Skipped);
}

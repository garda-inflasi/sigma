use std::path::PathBuf;

use ml_domain::constants::*;
use ml_domain::enums::*;
use ml_domain::model_specs::*;
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/python_parity")
        .join(name);
    let raw = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("gagal baca fixture {}: {e}", path.display()));
    serde_json::from_str(&raw).expect("JSON fixture valid")
}

#[test]
fn constants_and_enums_match_python_garda_ml_verbatim() {
    let f = fixture("constants_and_enums.json");

    assert_eq!(f["version"].as_str().unwrap(), ml_domain::VERSION);

    let horizons: Vec<u32> = serde_json::from_value(f["horizons"].clone()).unwrap();
    assert_eq!(horizons, DEFAULT_HORIZONS);

    let quantiles: Vec<f64> = serde_json::from_value(f["quantiles"].clone()).unwrap();
    assert_eq!(quantiles, DEFAULT_QUANTILES);

    let lags: Vec<u32> = serde_json::from_value(f["lags"].clone()).unwrap();
    assert_eq!(lags, DEFAULT_LAGS);

    for (k, v) in f["field_status_weights"].as_object().unwrap() {
        assert_eq!(field_status_weight(k), Some(v.as_f64().unwrap()));
    }
    assert_eq!(field_status_weight("DITOLAK"), None);

    let sources: Vec<String> = serde_json::from_value(f["official_price_sources"].clone()).unwrap();
    assert_eq!(sources, OFFICIAL_PRICE_SOURCES);

    assert_eq!(
        f["weather_availability_lag_days"].as_u64().unwrap() as u32,
        WEATHER_AVAILABILITY_LAG_DAYS
    );
    for (k, v) in f["release_lag_days"].as_object().unwrap() {
        assert_eq!(release_lag_days(k), Some(v.as_u64().unwrap() as u32));
    }

    assert_eq!(f["min_points"]["forecast"].as_u64().unwrap() as usize, FORECAST_MIN_POINTS);
    assert_eq!(
        f["min_points"]["holt_winters"].as_u64().unwrap() as usize,
        HOLT_WINTERS_MIN_POINTS
    );
    assert_eq!(f["min_points"]["sarimax"].as_u64().unwrap() as usize, SARIMAX_MIN_POINTS);
    assert_eq!(f["min_points"]["global"].as_u64().unwrap() as usize, GLOBAL_MIN_POINTS);
    assert_eq!(f["min_points"]["gnn"].as_u64().unwrap() as usize, GNN_MIN_POINTS);

    assert_eq!(
        f["walk_forward"]["min_baseline_margin"].as_f64().unwrap(),
        MIN_BASELINE_MARGIN
    );
    assert_eq!(
        f["walk_forward"]["n_selection_folds"].as_u64().unwrap() as usize,
        N_SELECTION_FOLDS
    );
    assert_eq!(
        f["walk_forward"]["n_holdout_folds"].as_u64().unwrap() as usize,
        N_HOLDOUT_FOLDS
    );
    assert_eq!(
        f["classification"]["min_roc_auc_eligible"].as_f64().unwrap(),
        MIN_ROC_AUC_ELIGIBLE
    );
    assert_eq!(
        f["classification"]["pressure_threshold"].as_f64().unwrap(),
        PRESSURE_THRESHOLD
    );
    assert_eq!(
        f["classification"]["surplus_threshold"].as_f64().unwrap(),
        SURPLUS_THRESHOLD
    );

    // Hyperparameter specs parity.
    let grid: Vec<BoostingParams> = serde_json::from_value(f["model_specs"]["boosting_grid"].clone()).unwrap();
    assert_eq!(grid, BOOSTING_PARAM_GRID);
    let rf: RandomForestParams = serde_json::from_value(f["model_specs"]["rf_defaults"].clone()).unwrap();
    assert_eq!(rf, RF_PARAM_DEFAULTS);
    let alphas: Vec<f64> = serde_json::from_value(f["model_specs"]["ridge_alphas"].clone()).unwrap();
    assert_eq!(alphas, RIDGE_ALPHAS);
    let kmeans: Vec<usize> = serde_json::from_value(f["model_specs"]["kmeans_range"].clone()).unwrap();
    assert_eq!(kmeans, KMEANS_CLUSTER_RANGE);

    // Enum parity: every Python ModelFamily key deserializes cleanly. The blend was added after the move to Rust.
    let py_models: Vec<ModelFamily> = serde_json::from_value(f["enums"]["model_family"].clone()).unwrap();
    assert_eq!(py_models.len() + 1, ModelFamily::ALL.len());
    assert!(!py_models.contains(&ModelFamily::Gabungan));
    for m in py_models {
        assert!(ModelFamily::ALL.contains(&m));
    }
    let _: Vec<BoostingBackend> = serde_json::from_value(f["enums"]["boosting_backend"].clone()).unwrap();
    let _: Vec<TaskType> = serde_json::from_value(f["enums"]["task_type"].clone()).unwrap();
    let _: Vec<CycleStatus> = serde_json::from_value(f["enums"]["cycle_status"].clone()).unwrap();
    let _: Vec<SeverityLevel> = serde_json::from_value(f["enums"]["severity_level"].clone()).unwrap();
    let _: Vec<EligibilityStatus> = serde_json::from_value(f["enums"]["eligibility_status"].clone()).unwrap();
}

#[test]
fn golden_inference_and_walk_forward_fixtures_match_rust_implementations() {
    let inf = fixture("inference_golden.json");
    let pts = inf["input_points"].as_array().unwrap();
    assert_eq!(pts.len(), 420);
    let y: Vec<f64> = pts.iter().map(|p| p["nilai"].as_f64().unwrap()).collect();

    let alg = inf["train_output"]["algoritma"].as_str().unwrap();
    let py_params = &inf["train_output"]["params"];
    let rust_params = ml_models::forecasting::SmoothingParams {
        alpha: py_params["alpha"].as_f64().unwrap_or(0.5),
        beta: py_params["beta"].as_f64().unwrap_or(0.05),
        gamma: py_params["gamma"].as_f64().unwrap_or(0.0),
        phi: py_params["phi"].as_f64().unwrap_or(0.95),
    };
    if matches!(alg, "naive" | "seasonal_naive" | "holt" | "holt_winters") {
        // Verify grid search selects identical hyperparameters as Python `inference_api.py`.
        if alg == "holt_winters" || alg == "holt" {
            let fitted = ml_models::forecasting::fit_smoothing_params(&y, alg == "holt_winters").unwrap();
            assert!((fitted.alpha - rust_params.alpha).abs() < 1e-12);
            assert!((fitted.beta - rust_params.beta).abs() < 1e-12);
            assert!((fitted.gamma - rust_params.gamma).abs() < 1e-12);
            assert!((fitted.phi - rust_params.phi).abs() < 1e-12);
        }

        let traj = ml_models::forecasting::forecast_smoothing_path(alg, &y, rust_params, 30).unwrap();
        assert_eq!(traj.values.len(), 30);
        // Verify projected value matches Python `nilai` (rounded IDR) within 1.0 Rp.
        for item in inf["predict_output"]["ramalan"].as_array().unwrap() {
            let h = item["horizon_hari"].as_u64().unwrap() as usize;
            let py_val = item["nilai"].as_f64().unwrap();
            let rust_val = traj.values[h - 1];
            assert!(
                (rust_val - py_val).abs() < 1.0,
                "horizon {h}: rust={rust_val}, python={py_val}"
            );
        }
    }

    // Exact date-for-date walk-forward fold parity.
    let wf = fixture("walk_forward_and_anomaly.json");
    let end_ts = chrono::NaiveDate::parse_from_str(wf["end_ts"].as_str().unwrap(), "%Y-%m-%d").unwrap();
    let rust_folds: Vec<Vec<String>> = ml_eval::walk_forward::build_walk_forward_folds(end_ts)
        .into_iter()
        .map(|block| block.into_iter().map(|d| d.format("%Y-%m-%d").to_string()).collect())
        .collect();
    let py_folds: Vec<Vec<String>> = serde_json::from_value(wf["folds"].clone()).unwrap();
    assert_eq!(rust_folds, py_folds);

    // Exact anomaly severity classification parity.
    for case in wf["severity_cases"].as_array().unwrap() {
        let z = case["z"].as_f64().unwrap();
        let dev_pct = case["dev_pct"].as_f64().unwrap();
        let is_if = case["is_if_outlier"].as_bool().unwrap();
        let expected = case["expected"].as_str();
        let got = ml_post::anomaly_detector::classify_anomaly_severity(z, dev_pct, is_if)
            .map(SeverityLevel::as_str);
        assert_eq!(got, expected, "case z={z}, dev_pct={dev_pct}, is_if={is_if}");
    }
}

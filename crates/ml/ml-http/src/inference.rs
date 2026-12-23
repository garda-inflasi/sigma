//! Stateless HTTP inference & simulation API (`:8000`).
//!
//! Full contract parity with `apps/ml/src/garda_ml/entrypoints/inference_api.py`, plus `/refresh` and `/evaluate`.
//! The service holds no database: the caller sends the real series and stores what comes back.

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::{
    INFERENCE_MAX_BODY_BYTES, INFERENCE_MAX_HORIZON, INFERENCE_MAX_POINTS, INFERENCE_MAX_SERIES,
    INFERENCE_MIN_COVERAGE, INFERENCE_MIN_FOLDS, INFERENCE_MIN_TRAIN_DAYS, INFERENCE_ORIGIN_STEP,
    INFERENCE_Z_80,
};
use ml_domain::errors::DomainError;
use ml_models::forecasting::{SmoothingParams, fit_smoothing_params, forecast_smoothing_path};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const CANDIDATES: [&str; 4] = ["naive", "seasonal_naive", "holt", "holt_winters"];
const BASELINE_MODEL: &str = "naive";

#[derive(Debug, Clone, Deserialize)]
pub struct PointInput {
    pub tanggal: String,
    pub nilai: f64,
    #[serde(default)]
    pub hujan_lebat: bool,
    #[serde(default)]
    pub hari_libur: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TrainSeriesItem {
    pub id: String,
    pub titik: Vec<PointInput>,
    /// Public holidays after the last point. Only these days get the estimated holiday effect.
    #[serde(default)]
    pub hari_libur_mendatang: Vec<NaiveDate>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TrainRequest {
    #[serde(default)]
    pub komoditas_kode: String,
    #[serde(default = "default_horizons")]
    pub horizon: Vec<u32>,
    pub seri: Vec<TrainSeriesItem>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PredictSeriesItem {
    pub id: String,
    pub algoritma: String,
    pub params: BTreeMap<String, f64>,
    pub galat_rmse: BTreeMap<String, f64>,
    pub titik: Vec<PointInput>,
    /// See [`TrainSeriesItem::hari_libur_mendatang`].
    #[serde(default)]
    pub hari_libur_mendatang: Vec<NaiveDate>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PredictRequest {
    #[serde(default)]
    pub komoditas_kode: String,
    #[serde(default = "default_horizons")]
    pub horizon: Vec<u32>,
    pub seri: Vec<PredictSeriesItem>,
}

/// `POST /refresh`: new projections for the series of an already trained model.
#[derive(Debug, Clone, Deserialize)]
pub struct RefreshRequest {
    #[serde(default)]
    pub komoditas_kode: String,
    #[serde(default = "default_horizons")]
    pub horizon: Vec<u32>,
    #[serde(default)]
    pub seri: Vec<PredictSeriesItem>,
}

/// One due projection next to the price that was actually observed.
#[derive(Debug, Clone, Deserialize)]
pub struct EvaluationPair {
    pub id: String,
    pub nilai: f64,
    pub realisasi: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EvaluateRequest {
    #[serde(default)]
    pub pasangan: Vec<EvaluationPair>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FactorEntry {
    pub nama: String,
    pub kontribusi: f64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForecastEntry {
    pub horizon_hari: u32,
    pub tanggal_target: String,
    pub nilai: i64,
    pub bawah: i64,
    pub atas: i64,
    pub faktor: Vec<FactorEntry>,
}

fn default_horizons() -> Vec<u32> {
    vec![7, 14, 30]
}

fn validate_horizons(raw: &[u32]) -> Result<Vec<u32>, DomainError> {
    let mut set: BTreeSet<u32> = raw.iter().copied().collect();
    if set.is_empty() || *set.iter().next().unwrap() == 0 {
        return Err(DomainError::InvalidPayload(
            "horizon harus berisi bilangan bulat positif".into(),
        ));
    }
    let max_h = *set.iter().next_back().unwrap();
    if max_h > INFERENCE_MAX_HORIZON {
        return Err(DomainError::InvalidPayload(format!(
            "horizon maksimal {INFERENCE_MAX_HORIZON} hari"
        )));
    }
    Ok(std::mem::take(&mut set).into_iter().collect())
}

/// Convert irregular `{tanggal, nilai}` points into a continuous daily series via linear fill.
pub fn regularize_series(points: &[PointInput]) -> Result<(NaiveDate, Vec<f64>), DomainError> {
    if points.is_empty() {
        return Err(DomainError::InsufficientHistory("riwayat kosong".into()));
    }
    if points.len() > INFERENCE_MAX_POINTS {
        return Err(DomainError::InvalidPayload(format!(
            "maksimal {INFERENCE_MAX_POINTS} titik per seri"
        )));
    }

    let mut by_day: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for pt in points {
        let day = NaiveDate::parse_from_str(pt.tanggal.get(..10).unwrap_or(&pt.tanggal), "%Y-%m-%d")
            .map_err(|_| DomainError::InvalidPayload(format!("tanggal tidak valid: {}", pt.tanggal)))?;
        if !pt.nilai.is_finite() || pt.nilai <= 0.0 {
            return Err(DomainError::InvalidPayload(format!(
                "nilai harus positif dan hingga: {}",
                pt.nilai
            )));
        }
        if by_day.insert(day, pt.nilai).is_some() {
            return Err(DomainError::InvalidPayload(format!("tanggal ganda: {day}")));
        }
    }

    let start = *by_day.keys().next().unwrap();
    let end = *by_day.keys().next_back().unwrap();
    let span = ((end - start).num_days() + 1) as usize;
    if (by_day.len() as f64) / (span as f64) < INFERENCE_MIN_COVERAGE {
        return Err(DomainError::InsufficientHistory(format!(
            "cakupan data {}/{} hari di bawah {}%",
            by_day.len(),
            span,
            (INFERENCE_MIN_COVERAGE * 100.0) as u32
        )));
    }

    let mut dense = Vec::with_capacity(span);
    for i in 0..span {
        let day = start + TimeDelta::days(i as i64);
        if let Some(&v) = by_day.get(&day) {
            dense.push(v);
            continue;
        }
        let mut right = i + 1;
        while !by_day.contains_key(&(start + TimeDelta::days(right as i64))) {
            right += 1;
        }
        let y_left = dense[i - 1];
        let y_right = by_day[&(start + TimeDelta::days(right as i64))];
        dense.push(y_left + (y_right - y_left) / ((right - i + 1) as f64));
    }
    Ok((start, dense))
}

fn compute_mape(actual: &[f64], predicted: &[f64]) -> f64 {
    let sum: f64 = actual
        .iter()
        .zip(predicted.iter())
        .map(|(a, f)| (a - f).abs() / a)
        .sum();
    100.0 * sum / actual.len() as f64
}

fn compute_rmse(actual: &[f64], predicted: &[f64]) -> f64 {
    let sum: f64 = actual
        .iter()
        .zip(predicted.iter())
        .map(|(a, f)| (a - f).powi(2))
        .sum();
    (sum / actual.len() as f64).sqrt()
}

fn params_from_map(map: &BTreeMap<String, f64>) -> SmoothingParams {
    SmoothingParams {
        alpha: map.get("alpha").copied().unwrap_or(0.5),
        beta: map.get("beta").copied().unwrap_or(0.05),
        gamma: map.get("gamma").copied().unwrap_or(0.0),
        phi: map.get("phi").copied().unwrap_or(0.95),
    }
}

fn round_1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round_pct_parts(parts: &[f64], total: f64) -> Vec<f64> {
    let mut rounded: Vec<f64> = parts.iter().map(|&p| round_1(p)).collect();
    let sum_r: f64 = rounded.iter().sum();
    let rem = round_1(round_1(total) - sum_r);
    if let Some((idx, _)) = parts
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    {
        rounded[idx] = round_1(rounded[idx] + rem);
    }
    rounded
}

fn factor_label(key: &str) -> (&'static str, &'static str) {
    match key {
        "level" => ("Penyesuaian level harga", "Selisih level terpulus dengan harga terakhir"),
        "tren" => ("Tren harga", "Kemiringan harga terkini yang diteruskan (teredam)"),
        "musiman" => ("Pola musiman mingguan", "Pola harga per hari dalam sepekan"),
        "cuaca" => (
            "Anomali cuaca & hujan lebat",
            "Efek historis curah hujan tinggi terhadap harga pangan",
        ),
        "hari_libur" => (
            "Hari besar & libur nasional",
            "Pola permintaan musiman hari libur/keagamaan",
        ),
        _ => ("Harga terakhir dipertahankan", "Model naif: tidak ada perubahan struktural"),
    }
}

/// What is known about the days after the last price.
struct Outlook<'a> {
    latest_rain: bool,
    holidays: &'a [NaiveDate],
}

fn format_forecasts(
    alg: &str,
    y: &[f64],
    params_map: &BTreeMap<String, f64>,
    rmse_map: &BTreeMap<String, f64>,
    horizons: &[u32],
    base_date: NaiveDate,
    outlook: &Outlook<'_>,
) -> Result<Vec<ForecastEntry>, DomainError> {
    let max_h = *horizons.last().unwrap() as usize;
    let params = params_from_map(params_map);
    let mut traj = forecast_smoothing_path(alg, y, params, max_h)?;

    let weather_eff = params_map.get("efek_cuaca").copied().unwrap_or(0.0);
    let holiday_eff = params_map.get("efek_libur").copied().unwrap_or(0.0);
    let mut weather_vec = vec![0.0_f64; max_h];
    let mut holiday_vec = vec![0.0_f64; max_h];

    if weather_eff != 0.0 && outlook.latest_rain {
        for (k, val) in traj.values.iter_mut().enumerate().take(3.min(max_h)) {
            let eff = (weather_eff * 0.7_f64.powi(k as i32) * 100.0).round() / 100.0;
            *val += eff;
            weather_vec[k] = eff;
        }
    }
    if holiday_eff != 0.0 {
        let eff = (holiday_eff * 100.0).round() / 100.0;
        for (k, val) in traj.values.iter_mut().enumerate() {
            if !outlook.holidays.contains(&(base_date + TimeDelta::days(k as i64 + 1))) {
                continue;
            }
            *val += eff;
            holiday_vec[k] = eff;
        }
    }

    let base_price = *y.last().unwrap();
    let mut out = Vec::with_capacity(horizons.len());
    for &h in horizons {
        let step = h as usize - 1;
        let raw = traj.values[step];
        let val = raw.round().max(1.0) as i64;
        let sd = rmse_map.get(&h.to_string()).copied().unwrap_or(0.0);
        let lower = (raw - INFERENCE_Z_80 * sd).floor().max(1.0).min(val as f64) as i64;
        let upper = (raw + INFERENCE_Z_80 * sd).ceil().max(val as f64) as i64;

        let mut raw_comp: Vec<(&str, f64)> = match alg {
            "naive" => vec![("tetap", 0.0)],
            "seasonal_naive" => vec![("musiman", traj.seasonal_delta[step])],
            "holt" => vec![("level", traj.level_delta[step]), ("tren", traj.trend_delta[step])],
            _ => vec![
                ("level", traj.level_delta[step]),
                ("tren", traj.trend_delta[step]),
                ("musiman", traj.seasonal_delta[step]),
            ],
        };
        if weather_eff != 0.0 && outlook.latest_rain {
            raw_comp.push(("cuaca", weather_vec[step]));
        }
        if holiday_eff != 0.0 {
            raw_comp.push(("hari_libur", holiday_vec[step]));
        }

        let parts: Vec<f64> = raw_comp.iter().map(|(_, v)| v / base_price * 100.0).collect();
        let total = (raw - base_price) / base_price * 100.0;
        let rounded = round_pct_parts(&parts, total);
        let faktor = raw_comp
            .into_iter()
            .zip(rounded)
            .map(|((k, _), contrib)| {
                let (nama, detail) = factor_label(k);
                FactorEntry {
                    nama: nama.into(),
                    kontribusi: contrib,
                    detail: detail.into(),
                }
            })
            .collect();

        out.push(ForecastEntry {
            horizon_hari: h,
            tanggal_target: (base_date + TimeDelta::days(i64::from(h)))
                .format("%Y-%m-%d")
                .to_string(),
            nilai: val,
            bawah: lower,
            atas: upper,
            faktor,
        });
    }
    Ok(out)
}

fn extract_exogenous(points: &[PointInput], start: NaiveDate, n: usize) -> (Vec<bool>, Vec<bool>) {
    let mut rain = vec![false; n];
    let mut holiday = vec![false; n];
    for pt in points {
        if let Ok(day) = NaiveDate::parse_from_str(pt.tanggal.get(..10).unwrap_or(&pt.tanggal), "%Y-%m-%d") {
            let idx = (day - start).num_days();
            if idx >= 0 && (idx as usize) < n {
                if pt.hujan_lebat {
                    rain[idx as usize] = true;
                }
                if pt.hari_libur {
                    holiday[idx as usize] = true;
                }
            }
        }
    }
    (rain, holiday)
}

fn estimate_exogenous_effects(y: &[f64], rain: &[bool], holiday: &[bool]) -> (f64, f64) {
    let n = y.len();
    if n < 14 || *y.last().unwrap_or(&0.0) <= 0.0 {
        return (0.0, 0.0);
    }
    let cap = 0.05 * *y.last().unwrap();
    let mean_diff = |flags: &[bool], min_samples: usize| -> f64 {
        let mut flagged = Vec::new();
        let mut normal = Vec::new();
        for i in 7..n {
            let ma7 = y[i - 7..i].iter().sum::<f64>() / 7.0;
            let diff = y[i] - ma7;
            if flags[i] {
                flagged.push(diff);
            } else {
                normal.push(diff);
            }
        }
        if flagged.len() < min_samples || normal.len() < 3 {
            return 0.0;
        }
        let eff = (flagged.iter().sum::<f64>() / flagged.len() as f64)
            - (normal.iter().sum::<f64>() / normal.len() as f64);
        ((eff * 100.0).round() / 100.0).clamp(-cap, cap)
    };
    (mean_diff(rain, 3), mean_diff(holiday, 2))
}

type FoldPair = (Vec<f64>, Vec<f64>);

fn backtest(alg: &str, y: &[f64], origins: &[usize], max_h: usize) -> Result<Vec<FoldPair>, DomainError> {
    let mut folds = Vec::with_capacity(origins.len());
    for &o in origins {
        let train_y = &y[..o];
        let params = match alg {
            "holt" => fit_smoothing_params(train_y, false)?,
            "holt_winters" => fit_smoothing_params(train_y, true)?,
            _ => SmoothingParams {
                alpha: 0.5,
                beta: 0.05,
                gamma: 0.0,
                phi: 0.95,
            },
        };
        let fc = forecast_smoothing_path(alg, train_y, params, max_h)?.values;
        folds.push((y[o..o + max_h].to_vec(), fc));
    }
    Ok(folds)
}

fn score_folds(folds: &[(Vec<f64>, Vec<f64>)], horizons: &[u32]) -> (f64, f64, BTreeMap<String, f64>) {
    let mut actual = Vec::new();
    let mut pred = Vec::new();
    let mut per_h = BTreeMap::new();
    for &h in horizons {
        let idx = h as usize - 1;
        let ah: Vec<f64> = folds.iter().map(|(a, _)| a[idx]).collect();
        let fh: Vec<f64> = folds.iter().map(|(_, f)| f[idx]).collect();
        per_h.insert(h.to_string(), compute_mape(&ah, &fh));
        actual.extend(ah);
        pred.extend(fh);
    }
    (compute_mape(&actual, &pred), compute_rmse(&actual, &pred), per_h)
}

/// Core training logic for one series (matching Python `train_series`).
pub fn train_series(points: &[PointInput], horizons: &[u32], holidays: &[NaiveDate]) -> Result<Value, DomainError> {
    let (start, y) = regularize_series(points)?;
    let max_h = *horizons.last().unwrap() as usize;
    let base_date = start + TimeDelta::days((y.len() - 1) as i64);

    let origins: Vec<usize> = (INFERENCE_MIN_TRAIN_DAYS..=y.len().saturating_sub(max_h))
        .step_by(INFERENCE_ORIGIN_STEP)
        .collect();
    if origins.len() < INFERENCE_MIN_FOLDS {
        return Err(DomainError::InsufficientHistory(format!(
            "riwayat {} hari kurang untuk backtest horizon {} hari",
            y.len(),
            max_h
        )));
    }

    let n_test = origins.len() / 3;
    let optimistic = n_test == 0;
    let sel_end = origins.len() - n_test;
    let sel_idx: Vec<usize> = (0..sel_end).collect();
    let test_idx: Vec<usize> = if optimistic {
        sel_idx.clone()
    } else {
        (sel_end..origins.len()).collect()
    };

    let mut fold_preds: BTreeMap<&str, Vec<FoldPair>> = BTreeMap::new();
    let mut sel_scores: BTreeMap<String, f64> = BTreeMap::new();
    for &alg in &CANDIDATES {
        let folds = backtest(alg, &y, &origins, max_h)?;
        let sel_slice: Vec<_> = sel_idx.iter().map(|&i| folds[i].clone()).collect();
        let (mape, _, _) = score_folds(&sel_slice, horizons);
        sel_scores.insert(alg.into(), mape);
        fold_preds.insert(alg, folds);
    }

    let chosen = CANDIDATES
        .iter()
        .copied()
        .min_by(|&a, &b| sel_scores[a].total_cmp(&sel_scores[b]))
        .unwrap_or(BASELINE_MODEL);

    let chosen_test: Vec<_> = test_idx.iter().map(|&i| fold_preds[chosen][i].clone()).collect();
    let base_test: Vec<_> = test_idx.iter().map(|&i| fold_preds[BASELINE_MODEL][i].clone()).collect();
    let (test_mape, test_rmse, per_h) = score_folds(&chosen_test, horizons);
    let (base_mape, base_rmse, _) = score_folds(&base_test, horizons);

    let mut params_map: BTreeMap<String, f64> = BTreeMap::new();
    if matches!(chosen, "holt" | "holt_winters") {
        let p = fit_smoothing_params(&y, chosen == "holt_winters")?;
        params_map.insert("alpha".into(), p.alpha);
        params_map.insert("beta".into(), p.beta);
        params_map.insert("gamma".into(), p.gamma);
        params_map.insert("phi".into(), p.phi);
    }

    let (rain, holiday) = extract_exogenous(points, start, y.len());
    let (w_eff, h_eff) = estimate_exogenous_effects(&y, &rain, &holiday);
    if w_eff != 0.0 {
        params_map.insert("efek_cuaca".into(), w_eff);
    }
    if h_eff != 0.0 {
        params_map.insert("efek_libur".into(), h_eff);
    }

    let mut rmse_errors = BTreeMap::new();
    for &h in horizons {
        let idx = h as usize - 1;
        let sq: f64 = fold_preds[chosen]
            .iter()
            .map(|(a, f)| (a[idx] - f[idx]).powi(2))
            .sum();
        rmse_errors.insert(h.to_string(), (sq / fold_preds[chosen].len() as f64).sqrt());
    }

    let ramalan = format_forecasts(
        chosen,
        &y,
        &params_map,
        &rmse_errors,
        horizons,
        base_date,
        &Outlook { latest_rain: rain.last().copied().unwrap_or(false), holidays },
    )?;

    Ok(json!({
        "algoritma": chosen,
        "params": params_map,
        "galat_rmse": rmse_errors,
        "metrik": {
            "mape": test_mape,
            "rmse": test_rmse,
            "baseline_mape": base_mape,
            "baseline_rmse": base_rmse,
            "mape_per_horizon": per_h,
            "n_lipatan_seleksi": sel_idx.len(),
            "n_lipatan_uji": test_idx.len(),
            "optimistis": optimistic,
            "mape_seleksi": sel_scores,
        },
        "harga_dasar": y.last().unwrap().round() as i64,
        "tanggal_dasar": base_date.format("%Y-%m-%d").to_string(),
        "n_hari": y.len(),
        "ramalan": ramalan,
    }))
}

/// Core stateless predict logic for one series using pretrained parameters.
pub fn predict_series(
    points: &[PointInput],
    algorithm: &str,
    params: &BTreeMap<String, f64>,
    rmse_errors: &BTreeMap<String, f64>,
    horizons: &[u32],
    holidays: &[NaiveDate],
) -> Result<Value, DomainError> {
    if !CANDIDATES.contains(&algorithm) {
        return Err(DomainError::InvalidPayload(format!("algoritma tidak dikenal: {algorithm}")));
    }
    for &h in horizons {
        let ok = rmse_errors.get(&h.to_string()).is_some_and(|v| v.is_finite());
        if !ok {
            return Err(DomainError::InvalidPayload(format!(
                "galat_rmse harus berisi angka untuk horizon {h}"
            )));
        }
    }
    if matches!(algorithm, "holt" | "holt_winters") {
        for k in ["alpha", "beta", "gamma", "phi"] {
            if !params.get(k).is_some_and(|v| v.is_finite()) {
                return Err(DomainError::InvalidPayload(format!(
                    "params harus berisi angka {k}"
                )));
            }
        }
    }
    let (start, y) = regularize_series(points)?;
    let (rain, _) = extract_exogenous(points, start, y.len());
    let base_date = start + TimeDelta::days((y.len() - 1) as i64);
    let ramalan = format_forecasts(
        algorithm,
        &y,
        params,
        rmse_errors,
        horizons,
        base_date,
        &Outlook { latest_rain: rain.last().copied().unwrap_or(false), holidays },
    )?;
    Ok(json!({
        "algoritma": algorithm,
        "harga_dasar": y.last().unwrap().round() as i64,
        "tanggal_dasar": base_date.format("%Y-%m-%d").to_string(),
        "ramalan": ramalan,
    }))
}

fn summarize_batch(results: &[Value]) -> Value {
    let ok: Vec<&Value> = results.iter().filter(|r| r["status"] == "OK").collect();
    let skipped = results.len() - ok.len();
    if ok.is_empty() {
        return json!({ "n_seri_ok": 0, "n_seri_dilewati": skipped });
    }
    let mean = |k: &str| ok.iter().map(|r| r["metrik"][k].as_f64().unwrap_or(0.0)).sum::<f64>() / ok.len() as f64;
    json!({
        "n_seri_ok": ok.len(),
        "n_seri_dilewati": skipped,
        "mape": mean("mape"),
        "rmse": mean("rmse"),
        "baseline_mape": mean("baseline_mape"),
        "baseline_rmse": mean("baseline_rmse"),
    })
}

/// Build the Axum router for the stateless inference API (`:8000`).
pub fn build_inference_router() -> Router {
    Router::new()
        .route("/health", get(health_handler))
        .route("/train", post(train_handler))
        .route("/predict", post(predict_handler))
        .route("/refresh", post(refresh_handler))
        .route("/evaluate", post(evaluate_handler))
        .layer(DefaultBodyLimit::max(INFERENCE_MAX_BODY_BYTES))
}

async fn health_handler() -> impl IntoResponse {
    Json(json!({ "status": "ok", "versi": ml_domain::VERSION }))
}

async fn train_handler(body: Bytes) -> Response {
    let req: TrainRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };
    if req.seri.len() > INFERENCE_MAX_SERIES {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("maksimal {INFERENCE_MAX_SERIES} seri") })),
        )
            .into_response();
    }
    let horizons = match validate_horizons(&req.horizon) {
        Ok(h) => h,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    };

    let mut results = Vec::with_capacity(req.seri.len());
    for item in req.seri {
        match train_series(&item.titik, &horizons, &item.hari_libur_mendatang) {
            Ok(mut v) => {
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("id".into(), json!(item.id));
                    obj.insert("status".into(), json!("OK"));
                }
                results.push(v);
            }
            Err(DomainError::InsufficientHistory(msg)) => {
                results.push(json!({ "id": item.id, "status": "DILEWATI", "alasan": msg }));
            }
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": format!("seri {}: {e}", item.id) })),
                )
                    .into_response();
            }
        }
    }

    let summary = summarize_batch(&results);
    (
        StatusCode::OK,
        Json(json!({
            "versi_layanan": ml_domain::VERSION,
            "komoditas_kode": req.komoditas_kode,
            "seri": results,
            "ringkasan": summary,
        })),
    )
        .into_response()
}

fn rejected(message: impl std::fmt::Display) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message.to_string() }))).into_response()
}

/// Forecast every series; one with too little history is reported as skipped instead of failing the batch.
fn predict_batch(req: PredictRequest) -> Result<Value, String> {
    if req.seri.len() > INFERENCE_MAX_SERIES {
        return Err(format!("maksimal {INFERENCE_MAX_SERIES} seri"));
    }
    let horizons = validate_horizons(&req.horizon).map_err(|e| e.to_string())?;
    let mut results = Vec::with_capacity(req.seri.len());
    for item in req.seri {
        let answer = predict_series(
            &item.titik,
            &item.algoritma,
            &item.params,
            &item.galat_rmse,
            &horizons,
            &item.hari_libur_mendatang,
        );
        match answer {
            Ok(mut v) => {
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("id".into(), json!(item.id));
                    obj.insert("status".into(), json!("OK"));
                }
                results.push(v);
            }
            Err(DomainError::InsufficientHistory(msg)) => {
                results.push(json!({ "id": item.id, "status": "DILEWATI", "alasan": msg }));
            }
            Err(e) => return Err(format!("seri {}: {e}", item.id)),
        }
    }
    Ok(json!({
        "versi_layanan": ml_domain::VERSION,
        "komoditas_kode": req.komoditas_kode,
        "seri": results,
    }))
}

async fn predict_handler(body: Bytes) -> Response {
    match serde_json::from_slice(&body).map_err(|e| e.to_string()).and_then(predict_batch) {
        Ok(answer) => Json(answer).into_response(),
        Err(e) => rejected(e),
    }
}

/// Same answer as `/predict` plus `proyeksi`, the number of projections produced. No series means no projection:
/// the service never makes up a history.
async fn refresh_handler(body: Bytes) -> Response {
    let req: RefreshRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => return rejected(e),
    };
    let batch = PredictRequest { komoditas_kode: req.komoditas_kode, horizon: req.horizon, seri: req.seri };
    match predict_batch(batch) {
        Ok(mut answer) => {
            let count: usize = answer["seri"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["ramalan"].as_array().map(Vec::len))
                .sum();
            answer["proyeksi"] = json!(count);
            if count == 0 {
                answer["pesan"] = json!("Tidak ada seri dengan riwayat harga yang cukup untuk diproyeksikan.");
            }
            Json(answer).into_response()
        }
        Err(e) => rejected(e),
    }
}

/// Signed percentage error of due projections against the observed prices, and their MAPE.
async fn evaluate_handler(body: Bytes) -> Response {
    let req: EvaluateRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => return rejected(e),
    };
    if let Some(bad) = req
        .pasangan
        .iter()
        .find(|p| !(p.nilai.is_finite() && p.nilai > 0.0 && p.realisasi.is_finite() && p.realisasi > 0.0))
    {
        return rejected(format!("pasangan {}: nilai dan realisasi harus positif", bad.id));
    }
    let round_2 = |v: f64| (v * 100.0).round() / 100.0;
    let errors: Vec<f64> =
        req.pasangan.iter().map(|p| (p.nilai - p.realisasi) / p.realisasi * 100.0).collect();
    let mape = (!errors.is_empty())
        .then(|| round_2(errors.iter().map(|e| e.abs()).sum::<f64>() / errors.len() as f64));
    let results: Vec<Value> = req
        .pasangan
        .iter()
        .zip(&errors)
        .map(|(p, e)| json!({ "id": p.id, "galat_pct": round_2(*e) }))
        .collect();
    let mut answer = json!({ "dievaluasi": results.len(), "mape": mape, "hasil": results });
    if errors.is_empty() {
        answer["pesan"] = json!("Belum ada proyeksi jatuh tempo yang punya harga realisasi.");
    }
    Json(answer).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_holiday_effect_falls_on_real_holidays_only() {
        let base = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let params = BTreeMap::from([("efek_libur".to_string(), 500.0)]);
        let rmse = BTreeMap::new();
        let nilai = |libur: &[NaiveDate]| -> Vec<i64> {
            format_forecasts("naive", &[10_000.0; 60], &params, &rmse, &[6, 7, 8], base, &Outlook { latest_rain: false, holidays: libur })
                .unwrap()
                .iter()
                .map(|f| f.nilai)
                .collect()
        };
        // Christmas is seven days ahead.
        let natal = base + TimeDelta::days(7);
        assert_eq!(nilai(&[natal]), [10_000, 10_500, 10_000]);
        assert_eq!(nilai(&[]), [10_000, 10_000, 10_000]);
    }

    #[test]
    fn requests_without_future_holidays_stay_valid() {
        let body = json!({ "seri": [{ "id": "1171", "titik": [], "algoritma": "naive", "params": {}, "galat_rmse": {} }] });
        let req: PredictRequest = serde_json::from_value(body).unwrap();
        assert!(req.seri[0].hari_libur_mendatang.is_empty());
    }
}

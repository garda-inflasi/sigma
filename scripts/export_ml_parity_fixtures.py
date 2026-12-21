#!/usr/bin/env python3
"""Export golden parity fixtures from Python `apps/ml` (archived in `sold.zip`) for Rust `apps/ml` verification.

Usage:
    apps/ml/.venv/bin/python scripts/export_ml_parity_fixtures.py
"""

from __future__ import annotations

import json
import random
import sys
from datetime import date, timedelta
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "apps" / "ml" / "src"))

import pandas as pd

from garda_ml import __version__
from garda_ml.config import constants, model_specs
from garda_ml.domain.enums import (
    BoostingBackend,
    CycleStatus,
    EligibilityStatus,
    ModelFamily,
    SeverityLevel,
    TaskType,
)
from garda_ml.entrypoints.inference_api import predict_series, train_series
from garda_ml.evaluation.walk_forward import build_walk_forward_folds
from garda_ml.postprocessing.anomaly_detector import classify_anomaly_severity

OUT_DIR = ROOT / "apps" / "ml" / "tests" / "fixtures" / "python_parity"


def _write(name: str, payload: object) -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    path = OUT_DIR / name
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {path.relative_to(ROOT)}")


def main() -> None:
    _write(
        "constants_and_enums.json",
        {
            "version": __version__,
            "horizons": list(constants.DEFAULT_HORIZONS),
            "quantiles": list(constants.DEFAULT_QUANTILES),
            "lags": list(constants.DEFAULT_LAGS),
            "field_status_weights": constants.FIELD_STATUS_WEIGHTS,
            "official_price_sources": list(constants.OFFICIAL_PRICE_SOURCES),
            "weather_availability_lag_days": constants.WEATHER_AVAILABILITY_LAG_DAYS,
            "release_lag_days": constants.RELEASE_LAG_DAYS,
            "min_points": {
                "forecast": constants.FORECAST_MIN_POINTS,
                "holt_winters": constants.HOLT_WINTERS_MIN_POINTS,
                "sarimax": constants.SARIMAX_MIN_POINTS,
                "global": constants.GLOBAL_MIN_POINTS,
                "gnn": constants.GNN_MIN_POINTS,
            },
            "staleness_days": {
                "train_row": constants.MAX_TRAIN_ROW_STALE_DAYS,
                "label": constants.MAX_LABEL_STALE_DAYS,
                "inference": constants.MAX_INFERENCE_STALE_DAYS,
                "forecast": constants.MAX_FORECAST_STALE_DAYS,
            },
            "walk_forward": {
                "min_baseline_margin": constants.MIN_BASELINE_MARGIN,
                "n_selection_folds": constants.N_SELECTION_FOLDS,
                "n_holdout_folds": constants.N_HOLDOUT_FOLDS,
                "min_selection_folds": constants.MIN_SELECTION_FOLDS,
                "selection_step_days": constants.SELECTION_STEP_DAYS,
                "n_origins_per_fold": constants.N_ORIGINS_PER_FOLD,
                "origin_step_days": constants.ORIGIN_STEP_DAYS,
            },
            "classification": {
                "min_official_months": constants.CLASSIFICATION_MIN_OFFICIAL_MONTHS,
                "min_aux_rows": constants.CLASSIFICATION_MIN_AUX_ROWS,
                "index_horizon_days": constants.CLASSIFICATION_INDEX_HORIZON_DAYS,
                "official_embargo_days": constants.CLASSIFICATION_OFFICIAL_EMBARGO_DAYS,
                "min_roc_auc_eligible": constants.MIN_ROC_AUC_ELIGIBLE,
                "pressure_threshold": constants.PRESSURE_THRESHOLD,
                "surplus_threshold": constants.SURPLUS_THRESHOLD,
            },
            "model_specs": {
                "default_boosting": model_specs.DEFAULT_BOOSTING_PARAMS,
                "boosting_grid": list(model_specs.BOOSTING_PARAM_GRID),
                "ridge_alphas": list(model_specs.RIDGE_ALPHAS),
                "rf_defaults": model_specs.RF_PARAM_DEFAULTS,
                "kmeans_range": list(model_specs.KMEANS_CLUSTER_RANGE),
            },
            "enums": {
                "model_family": [m.value for m in ModelFamily],
                "boosting_backend": [b.value for b in BoostingBackend],
                "task_type": [t.value for t in TaskType],
                "cycle_status": [c.value for c in CycleStatus],
                "severity_level": [s.value for s in SeverityLevel],
                "eligibility_status": [e.value for e in EligibilityStatus],
            },
        },
    )

    start = date(2025, 5, 1)
    rng = random.Random(42)
    points = []
    val = 40_000.0
    for i in range(420):
        seasonal = 800.0 if (i % 7 in (5, 6)) else 0.0
        val = max(1_000.0, val + rng.uniform(-250.0, 270.0))
        points.append({"tanggal": (start + timedelta(days=i)).isoformat(), "nilai": round(val + seasonal, 2)})

    train_out = train_series(points, [7, 14, 30])
    predict_out = predict_series(
        points,
        train_out["algoritma"],
        train_out["params"],
        train_out["galat_rmse"],
        [7, 14, 30],
    )
    _write(
        "inference_golden.json",
        {
            "input_points": points,
            "horizons": [7, 14, 30],
            "train_output": train_out,
            "predict_output": predict_out,
        },
    )

    end_ts = pd.Timestamp("2026-06-30")
    folds = build_walk_forward_folds(end_ts)
    severity_cases = [
        {"z": 3.6, "dev_pct": 26.0, "is_if_outlier": False, "expected": classify_anomaly_severity(3.6, 26.0, False)},
        {"z": 6.1, "dev_pct": 16.0, "is_if_outlier": False, "expected": classify_anomaly_severity(6.1, 16.0, False)},
        {"z": 3.6, "dev_pct": 12.0, "is_if_outlier": False, "expected": classify_anomaly_severity(3.6, 12.0, False)},
        {"z": 2.6, "dev_pct": 6.0, "is_if_outlier": False, "expected": classify_anomaly_severity(2.6, 6.0, False)},
        {"z": 2.1, "dev_pct": 5.5, "is_if_outlier": True, "expected": classify_anomaly_severity(2.1, 5.5, True)},
        {"z": 1.5, "dev_pct": 2.0, "is_if_outlier": False, "expected": classify_anomaly_severity(1.5, 2.0, False)},
    ]
    _write(
        "walk_forward_and_anomaly.json",
        {
            "end_ts": end_ts.strftime("%Y-%m-%d"),
            "folds": [[ts.strftime("%Y-%m-%d") for ts in block] for block in folds],
            "severity_cases": severity_cases,
        },
    )


if __name__ == "__main__":
    main()

# 25 — `mlv2` Model, Hyperparameter & Training Registry

**Gelombang:** M3 (🟡 Core Pure-Rust ✅ — backend native `liblightgbm`, `sarimax` MLE, `random_forest` tree, dan `pytorch_gnn` `deep` masih pending)
**Sumber Python:** `apps/ml/src/garda_ml/models/{registry,backend_resolver}.py`, `models/{forecasting,classification,clustering}/*`, `config/model_specs.py`
**Crate Rust:** `crates/ml/ml-models`

---

## 1. Katalog Lengkap 12 Model (`ModelFamily` Enum)

### A. Forecasting (Harga P10, P50, P90 — Horizon 7, 14, 30)

| `ModelFamily` | Min Observasi | Hyperparameter / Spesifikasi (`model_specs.py`) | Implementasi Rust |
| ------------- | :-----------: | ----------------------------------------------- | ----------------- |
| `naive` | `8` | Persistensi nilai terakhir | Pure Rust |
| `seasonal_naive` | `8` (min 7 utk seasonal) | Nilai `t - 7` (periode mingguan) | Pure Rust |
| `holt_winters` | `30` | Exponential smoothing (grid α, β, γ, φ) | Pure Rust |
| `sarimax` | `90` | State-space ARIMA + musiman + eksogen | Pure Rust MLE (`nalgebra`) + fixture parity `statsmodels` |
| `ridge_quantile` | `90` | `RIDGE_ALPHAS = (0.1, 1.0, 10.0)`, quantiles `0.1 / 0.5 / 0.9` | Pure Rust |
| `random_forest_quantile` | `90` | `n_estimators=150`, `max_depth=10`, `min_samples_leaf=10` | Pure Rust deterministic tree ensemble |
| `lightgbm_quantile` | `90` | Grid: `(120, 0.06, 15, 40)`, `(200, 0.04, 31, 30)`, `(300, 0.03, 63, 20)` | `liblightgbm` C FFI (feature flag `lightgbm`) |
| `hgb_quantile` | `90` | Fallback histogram GBDT bila `liblightgbm` tidak tersedia | Pure Rust GBDT (`forust`) |
| `pytorch_gnn` | `180` | Spatio-temporal GNN di atas `SpatialGraph` (`bandwidth_km=120.0`) | `burn` / `candle` atau `tch-rs` (feature flag `deep`) |

### B. Classification (Tekanan Inflasi / Risiko — `RESMI_BPS` vs `INDEKS_PANGAN`)

- Target `RESMI_BPS` bila data resmi mencukupi (`CLASSIFICATION_MIN_OFFICIAL_MONTHS=24`, embargo `31` hari).
- Fallback `INDEKS_PANGAN` dari indeks harga pangan PIHPS (`CLASSIFICATION_MIN_AUX_ROWS=30`), label: **`MA7(indeks)[t+30] > indeks[t]`**.

| `ModelFamily` | Spesifikasi | Catatan |
| ------------- | ----------- | ------- |
| `lightgbm` (utama) | `n_jobs=2`, `seed=42`, + kalibrasi probabilitas | `liblightgbm` C FFI |
| `hist_gradient_boosting` (fallback) | `seed=42`, + kalibrasi probabilitas | Pure Rust GBDT (`forust`) |
| `logistic_regression` | `C=1.0`, `seed=42`, + kalibrasi probabilitas | Pure Rust (`linfa-logistic` / L-BFGS) |
| `random_forest_classifier` | `n_estimators=150`, `max_depth=10`, `min_samples_leaf=10`, `n_jobs=2`, `seed=42` | Pure Rust deterministic ensemble |

### C. Clustering (Segmentasi Wilayah)

| `ModelFamily` | Spesifikasi | Catatan |
| ------------- | ----------- | ------- |
| `kmeans` | `KMEANS_CLUSTER_RANGE = (2, 3, 4)`, `seed=42` | Pilih `k` terbaik (silhouette), tulis `region_clusters` |

---

## 2. Daftar Task

- [x] **25.1 — `registry.rs` (backend resolver + 12 `ModelFamily`)**
  - Deteksi runtime feature flag `lightgbm`/`deep` & fallback transparan ke `hgb_quantile`, registrasi seluruh 12 `ModelFamily` beserta threshold `8/30/90/180`.
- [x] **25.2 — Forecasting Baselines, Exponential Smoothing & Ridge Quantile**
  - Port `naive`, `seasonal_naive`, `holt`, `holt_winters` (grid search α/β/γ/φ — **paritas penuh terhadap `inference_golden.json` Python!**), `forecast_naive_quantiles` (non-crossing), dan `RidgeQuantileModel` (pinball + L2).
  - [x] Port penuh `sarimax` state-space CSS `(1,1,1)(0,1,1,7)` + eksogen + non-crossing P10/P50/P90 (`sarimax.rs`).
- [x] **25.3 — Forecasting Tree & Deep** *(pure-Rust `RandomForestQuantile` + `HgbQuantileModel` dgn `continue_fit` selesai; backend FFI opsional `liblightgbm` & `pytorch_gnn` `deep` menyusul)*
  - Implementasi pure-Rust `RandomForestQuantile` & `HgbQuantileModel` (`trees.rs`, deterministik seed=42, tanpa C FFI). Backend opsional `lightgbm` & `deep` tetap di balik feature flag.
- [x] **25.4 — Classification (`logistic_regression`, `random_forest_classifier`, `hist_gradient_boosting` + label `INDEKS_PANGAN`)**
  - `LogisticRiskModel` (L2, `C=1.0`, standardization) + `auxiliary_pressure_label` (`MA7[t+30] > indeks[t]`).
  - [x] Port pure-Rust `RandomForestClassifier` & `HistGradientBoostingClassifier` (`trees.rs`, binary log-loss boosting). *(backend `liblightgbm` C FFI opsional)*
- [x] **25.5 — Clustering (`clustering.rs`)**
  - `fit_regency_clusters` (K-Means++ deterministik, `k in [2, 3, 4]`, seleksi skor silhouette standar Rousseeuw 1987 / scikit-learn).
- [x] **25.6 — Unit & Parity Test**
  - **5/5 unit test `ml-models` lulus** + **exact hyperparameter & `< 1.0 Rp` forecast parity** melawan `inference_golden.json` Python di `apps/mlv2/tests/parity_harness.rs`.

---

## 3. Acceptance Criteria

- [x] Seluruh 12 `ModelFamily` terdaftar dengan kunci kanonik identik (`ml_predictions` & `model_metrics`).
- [x] Fallback `lightgbm` → `hgb_quantile` berjalan transparan.
- [x] Tidak ada crossing quantile (`p10 > p50` atau `p50 > p90`) pada output `sort_quantiles` / `forecast_naive_quantiles`.

---

## 4. Progress Log (20 Des 2026)

- **Crate `crates/ml/ml-models`:** `registry.rs`, `forecasting.rs`, `classification.rs`, `clustering.rs`.
- **Bug ditemukan & diperbaiki:** `silhouette_score` pada `clustering.rs` semula memberi skor `1.0` pada singleton cluster; diperbaiki menjadi `0.0` sesuai definisi Rousseeuw 1987 / scikit-learn sehingga memilih `k=2` dengan benar.
- **Pembaruan 20 Des 2026 (pure-Rust tree & SARIMAX):**
  - `crates/ml/ml-models/src/sarimax.rs`: estimator CSS `(1,1,1)(0,1,1,7)` + ridge exogen + interval non-crossing `Z_80 = 1.2816`.
  - `crates/ml/ml-models/src/trees.rs`: `RegressionTree` (node ber-`cover` utk TreeSHAP), `RandomForestQuantile`, `HgbQuantileModel` (pinball-loss boosting + `continue_fit` warm-start), `RandomForestClassifier`, dan `HistGradientBoostingClassifier`.
  - **Verifikasi:** clippy `-D warnings` bersih, **7/7 unit test `ml-models` lulus**, `./scripts/check_ml_boundaries.sh` OK.
  - **Opsional tersisa:** feature flag `lightgbm` C FFI dan `deep` (`pytorch_gnn`).

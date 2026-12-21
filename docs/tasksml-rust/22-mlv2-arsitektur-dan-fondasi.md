# 22 — Arsitektur & Fondasi `apps/mlv2` (Rust)

**Gelombang:** M0 (✅ Selesai — 20 Des 2026)
**Sumber Python:** `apps/ml/src/garda_ml/{config,domain,__main__.py}`, `apps/ml/pyproject.toml`, `docker/ml.Dockerfile`
**Referensi Kontrak:** [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md), [18-ml-integrasi.md](../tasks-rust/18-ml-integrasi.md), [11-prediksi-xai.md](../tasks-rust/11-prediksi-xai.md)

---

## 1. Prinsip Arsitektur `apps/mlv2`

Mengikuti pola **Hexagonal + Modular Monolith Multi-Mode** yang selaras dengan `apps/apiv2`:

```text
apps/mlv2/                               # Binary Rust deployable (subcommand: inference, worker, control, healthcheck)
├── src/
│   ├── main.rs                          # Composition root tipis + CLI + graceful shutdown
│   ├── inference.rs                     # Wiring HTTP inference & simulasi (:8000)
│   ├── control.rs                       # Wiring HTTP control plane (:8092) + anti-double-run
│   └── worker.rs                        # Wiring scheduler siklus ML (tiap 1 jam) & lock manager
└── tests/                               # Process/smoke & parity tests vs Python apps/ml

crates/ml/
├── ml-domain/                           # Murni (tanpa I/O): entities, enums, errors, constants, model_specs, protocols
├── ml-data/                             # Adapter S3/MinIO (Parquet/Safetensors/USearch), Postgres (serving/crawl_runs/lock), Redis (cache/SSE)
├── ml-features/                         # Medallion (silver/gold), validation schemas, price/weather/calendar/macro/cluster/graph builders
├── ml-models/                           # Registry, backend resolver, forecasting, classification, clustering
├── ml-eval/                             # Walk-forward CV, metrics, calibration, selector, MLflow tracking client
├── ml-post/                             # Anomaly detector (robust Z + IsolationForest), XAI (SHAP/dekomposisi), signal builder
└── ml-http/                             # Server :8000 (/health, /train, /predict) & control plane :8092 (/health, /status, /run)
```

- **Aturan boundary:** `ml-domain` tidak boleh mengimpor driver S3/object store, PostgreSQL, Redis, HTTP framework (`axum`), atau C/FFI library ML.
- **Stack infrastruktur tunggal:** **PostgreSQL + Redis/Valkey + S3/MinIO** — **tanpa MongoDB** dan **tanpa `pgvector`**.
- **Dual-port observability:** Traffic layanan (`:8000` / `:8092`) dipisah dari ops port internal (`:9093`) untuk `/metrics` (Prometheus), `/healthz`, dan `/readyz`.
- **Satu kontrak data (bebas campur raw vs trained):** Crawler menulis *append-only* Parquet zstd ke `s3://data-raw/` + metadata ke PG `crawl_runs`; `mlv2` membaca `data-raw` + input lapangan PG, menulis *delta* ke `s3://data-gold/delta/`, menyimpan state/model/memori terlatih di `s3://ml-models/`, dan menulis hasil akhir ke **PostgreSQL** (hot window 30–90 hari, `JSONB`, partisi bulanan) + **Redis** (`epoch` cache & Pub/Sub SSE) + **S3/MinIO Parquet** (arsip permanen).

---

## 2. Matriks Pilihan Library Rust per Metode / Model (Paritas `apps/ml`)

Agar **metode, model, hyperparameter, dan fitur tetap sama** dengan Python `apps/ml`:

| Komponen Python (`apps/ml`) | Strategi Rust (`apps/mlv2`) | Catatan Paritas |
| --------------------------- | --------------------------- | --------------- |
| **Inference smoothing** (`naive`, `seasonal_naive`, `holt`, `holt_winters` + grid search + eksogen) | **Pure Rust** | 100% deterministik, tanpa FFI |
| **Feature engineering** (price, weather `t-2`, Hijriah/calendar, macro `asof_release`, cluster, Haversine graph) | **Pure Rust** (`polars` / `ndarray`) | Zero-leakage parity, jauh lebih cepat & hemat memori |
| **LightGBM** (`LGBMRegressor` quantile P10/P50/P90 & `LGBMClassifier`) | **`liblightgbm` C FFI** (`lightgbm3` / binding tipis terkontrol) + opsi fallback pure-Rust GBDT (`forust`) | Menjamin paritas algoritma leaf-wise & hyperparameter (`n_estimators`, `learning_rate`, `num_leaves`, `min_child_samples`) |
| **HistGradientBoosting** (fallback bila LightGBM off) | Pure Rust GBDT (`forust` / histogram binning) | Sama-sama histogram-based GBDT |
| **SARIMAX** (`statsmodels`) | Pure Rust state-space MLE (`nalgebra` + L-BFGS) **atau** fallback verifikasi fixture | Wajib uji paritas RMSE/MAPE terhadap fixture `statsmodels` |
| **Holt-Winters** (`statsmodels` / exponential smoothing) | **Pure Rust** | Identik rumus state update |
| **Ridge Quantile** | **Pure Rust** (pinball loss / L2 linear solver) | Grid `RIDGE_ALPHAS = (0.1, 1.0, 10.0)` |
| **RandomForest** (quantile regressor & classifier) | Pure Rust (`smartcore` / custom deterministic tree ensemble seed=42) | `n_estimators=150`, `max_depth=10`, `min_samples_leaf=10` |
| **LogisticRegression** (calibrated) | **Pure Rust** (`linfa-logistic` / L-BFGS L2) + Platt/Isotonic calibration | `C=1.0`, `seed=42` |
| **KMeans** | **Pure Rust** (`linfa-clustering` / custom deterministic k-means++) | `k in (2, 3, 4)`, `seed=42` |
| **SpatioTemporalGNN** (`torch`) | **`burn` / `candle`** (atau `tch-rs` libtorch opsional via feature flag `deep`) | Arsitektur & graph `bandwidth_km=120.0`, `GNN_MIN_POINTS=180` |
| **IsolationForest** (`sklearn`) | **Pure Rust** (implementasi Liu et al. deterministic seed=42) | `n_estimators=100`, `contamination=0.01` |
| **SHAP `TreeExplainer`** | **Pure Rust exact TreeSHAP** (atau C++ binding `treeshap`) untuk model tree; linear log-odds untuk logistic/ridge | Wajib memenuhi properti efisiensi: `sum(kontribusi) = prediksi - base_value` |
| **DataFrame / Arrow / Parquet** | `polars` + `arrow` + `parquet` + `duckdb` (opsional) | Menggantikan `pandas`, `pyarrow`, `duckdb` |
| **S3/MinIO / Postgres / Redis** | `object_store` + `parquet` + `arrow`, `sqlx`, `redis` | Tanpa MongoDB & tanpa `pgvector`; atomic manifest `ETag` + PG advisory lock |
| **MLflow Tracking** | HTTP REST client (`reqwest`) ke MLflow tracking API | Opsional via env (`MLFLOW_TRACKING_URI`) |

---

## 3. Konstanta & Guardrails Wajib (Identik `config/constants.py`)

- `DEFAULT_HORIZONS = [7, 14, 30]`
- `DEFAULT_QUANTILES = [0.1, 0.5, 0.9]`
- `DEFAULT_LAGS = [1, 3, 7, 14, 30]`
- `FIELD_STATUS_WEIGHTS = { DIPUBLIKASI: 1.0, DIVALIDASI: 0.8, DIAJUKAN: 0.3 }` (entri ditolak tidak pernah dipakai)
- `OFFICIAL_PRICE_SOURCES = ["PIHPS", "SP2KP", "BAPANAS"]`, `FIELD_CONSUMER_TYPE = "KONSUMEN"`
- `WEATHER_AVAILABILITY_LAG_DAYS = 2`
- `RELEASE_LAG_DAYS = { HARIAN: 1, BULANAN: 35, TRIWULANAN: 60, TAHUNAN: 120 }`
- Minimum observasi: `FORECAST=8`, `HOLT_WINTERS=30`, `SARIMAX=90`, `GLOBAL=90`, `GNN=180`
- Staleness max (hari): `TRAIN_ROW=7`, `LABEL=3`, `INFERENCE=14`, `FORECAST=45`
- Walk-forward CV: `N_SELECTION_FOLDS=4`, `N_HOLDOUT_FOLDS=1`, `MIN_SELECTION_FOLDS=2`, `SELECTION_STEP_DAYS=30`, `N_ORIGINS_PER_FOLD=4`, `ORIGIN_STEP_DAYS=7`, `MIN_BASELINE_MARGIN=0.05`
- Klasifikasi & embargo: `MIN_OFFICIAL_MONTHS=24`, `MIN_AUX_ROWS=30`, `INDEX_HORIZON_DAYS=30`, `OFFICIAL_EMBARGO_DAYS=31`, `MIN_ROC_AUC_ELIGIBLE=0.60`, `PRESSURE_THRESHOLD=60.0`, `SURPLUS_THRESHOLD=40.0`

---

## 4. Daftar Task (M0)

- [x] **22.1 — Workspace & Crate Skeleton (`apps/mlv2`, `crates/ml/*`)**
  - Daftarkan ke Cargo workspace dengan feature flag `lightgbm` dan `deep` agar build ringan tetap mungkin di CI.
  - Terapkan dependency boundary check: `ml-domain` bebas I/O & FFI (`scripts/check_ml_boundaries.sh`).
- [x] **22.2 — `crates/ml/ml-domain`**
  - Port `enums.py` (`ModelFamily` 12 nilai, `BoostingBackend`, `TaskType`, `CycleStatus`, `SeverityLevel`, `EligibilityStatus` + `SourceStatus`, `FactorGroup`, `ContributionUnit`), `entities.py`, `errors.py`, `constants.py`, `model_specs.py`, dan `protocols.py` (traits).
- [x] **22.3 — Konfigurasi, Telemetry, Ops Port & Subcommand CLI**
  - Typed env config (`S3_ENDPOINT`/`MINIO_*`, `MINIO_BUCKET_RAW`, `MINIO_BUCKET_SILVER`, `MINIO_BUCKET_GOLD`, `MINIO_BUCKET_MODELS`, `DATABASE_URL`, `REDIS_URL`, `MLFLOW_TRACKING_URI`, port `:8000`/`:8092`/`:9093`, dukungan single-bucket R2 dengan prefix `raw/`, `silver/`, `gold/*`, `models/`, `memory/`).
  - JSON structured logging (dengan `SecretString` anti-leak untuk credential S3/PG/Redis), Prometheus metrics, subcommand `inference`, `control`, `worker`, `healthcheck`.
- [x] **22.4 — Parity Test Harness (Python ↔ Rust)**
  - Export golden fixture JSON dari Python `apps/ml` lewat `scripts/export_ml_parity_fixtures.py` (`constants_and_enums.json`, `inference_golden.json`, `walk_forward_and_anomaly.json`).
  - Runner test Rust `apps/mlv2/tests/parity_harness.rs` memverifikasi konstanta, hyperparameter, dan seluruh enum Python ↔ Rust.

---

## 5. Acceptance Criteria (M0)

- [x] `crates/ml/*` dan `apps/mlv2` compile bersih dengan boundary rule `ml-domain` bebas I/O.
- [x] Golden fixture dari Python `apps/ml` tersedia sebagai baseline parity test untuk M1–M5.
- [x] `mlv2 healthcheck` berfungsi lewat ops port `:9093`.

---

## 6. Progress Log (20 Des 2026)

- **Workspace & crates dibuat:** `Cargo.toml`, `rustfmt.toml`, `apps/mlv2`, `crates/ml/{ml-domain,ml-data,ml-features,ml-models,ml-eval,ml-post,ml-http}`, serta `/target` ditambahkan ke `.gitignore`.
- **`ml-domain` (murni, `unsafe_code = "forbid"`):** port penuh `constants.py`, `model_specs.py`, `enums.py`, `entities.py`, `errors.py`, `protocols.py`, termasuk prefix zona S3 single-bucket (`raw`, `silver`, `gold/delta`, `gold/snapshots`, `gold/serving`, `models`, `memory`).
- **`apps/mlv2`:** `config.rs` (`SecretString` anti-leak + validasi production), `telemetry.rs` (JSON tracing + Prometheus recorder), `ops.rs` (`/healthz`, `/readyz` dengan degradasi Redis = `200 degraded` & PG/S3 down = `503 not_ready`, `/metrics`, dan probe TCP `healthcheck`), `main.rs` (`inference` / `control` / `worker` / `healthcheck`), plus skeleton `inference.rs`, `control.rs`, `worker.rs`.
- **Golden parity fixtures & boundary guard:** `scripts/export_ml_parity_fixtures.py` → `apps/mlv2/tests/fixtures/python_parity/*.json`; `scripts/check_ml_boundaries.sh` memastikan `ml-domain` bebas crate I/O/FFI dan `Cargo.lock` bebas `mongodb`/`pgvector`.
- **Verifikasi lulus:**
  - `apps/ml/.venv/bin/python scripts/export_ml_parity_fixtures.py` → OK (3 file fixture)
  - `cargo clippy --workspace --all-targets -- -D warnings` → **0 warning, 0 error**
  - `cargo test --workspace` → **11/11 lulus** (6 unit `ml-domain`, 3 integrasi `ops_and_cli`, 2 `parity_harness`)
  - `cargo run -q -p mlv2 -- --help` → OK
  - `./scripts/check_ml_boundaries.sh` → `mlv2 boundary checks: OK`
- **Catatan berikutnya (M1):** lanjut ke [23-mlv2-data-dan-medallion.md](23-mlv2-data-dan-medallion.md) — aktifkan adapter `object_store`/`parquet`, `sqlx` (PG `crawl_runs`, `ml_worker_locks`, serving), dan `redis`, lalu ubah `require_infra` mode `worker` menjadi `true`.

# 26 — `mlv2` Evaluasi Walk-Forward, Kalibrasi, XAI, Anomali & EWS Signals

**Gelombang:** M4 (🟡 Core Pure-Rust ✅ — `TreeSHAP` native & `mlflow_tracker` HTTP menunggu backend tree M3)
**Sumber Python:** `apps/ml/src/garda_ml/evaluation/*`, `apps/ml/src/garda_ml/postprocessing/*`
**Referensi Kontrak:** [PIPELINE-DATA-ML.md §3–§4](../PIPELINE-DATA-ML.md)
**Crate Rust:** `crates/ml/ml-eval`, `crates/ml/ml-post`

---

## 1. Evaluasi, Kalibrasi & Champion Selection (`ml-eval`)

- **Walk-forward time-series CV (`walk_forward.rs`):**
  - `4` lipatan seleksi (`N_SELECTION_FOLDS`) + **`1` holdout murni** (`N_HOLDOUT_FOLDS`).
  - Jarak antar lipatan `30` hari (`SELECTION_STEP_DAYS`), `4` titik asal mingguan per lipatan (`N_ORIGINS_PER_FOLD`, `ORIGIN_STEP_DAYS=7`).
  - Target satu lipatan **tidak boleh melewati** awal lipatan berikutnya.
  - Minimal `2` lipatan seleksi (`MIN_SELECTION_FOLDS`); di bawah itu paksa baseline.
  - MAPE lipatan = rata-rata MAPE per horizon (`7, 14, 30`).
- **Metrik (`metrics.rs`):** `MAPE`, `RMSE`, `F1`, `ROC-AUC`, `Brier score`, `brier_baseline` (tebakan konstan laju dasar pada holdout).
- **Aturan Champion Selection (`selector.rs`):**
  - **Forecasting:** Model non-baseline hanya dipublikasikan bila mengalahkan baseline terbaik (`naive` vs `seasonal_naive`) di **setiap** lipatan seleksi **dan** unggul minimal **`5%`** (`MIN_BASELINE_MARGIN=0.05`). Bila tidak, baseline yang dipublikasikan. Catat `n_kandidat`, `n_seri`, `n_dievaluasi_holdout`, `n_baseline`, `porsi_baseline`, `mengalahkan_baseline` (`null` bila tanpa holdout).
  - **Classification eligibility gate:** `layak = true` hanya bila **`ROC-AUC holdout >= 0.60`** dan **`Brier < brier_baseline`**. Bila tidak layak: `kelas`, `skor_tekanan`, dan `siklus` wajib `null` (`layak: false`, `alasan` diisi), `probabilitas` tetap dicatat, XAI inflasi **tidak** diterbitkan, dan sinyal EWS `TEKANAN_INFLASI` **tidak** dibuat.
- **Kalibrasi probabilitas (`calibration.rs`):** Port kalibrasi Platt/sigmoid & isotonic sesuai `CalibratedClassifierCV`.
- **MLflow Tracker (`mlflow_tracker.rs`):** REST client opsional (`reqwest`) saat `MLFLOW_TRACKING_URI` diisi; kegagalan MLflow tidak pernah menggagalkan siklus training.

---

## 2. XAI, Anomali & Signal Builder (`ml-post`)

### A. Explainability (`explainability.rs`)
- Metode: **`shap`** (exact `TreeSHAP` untuk LightGBM/HGB/RF, linear log-odds attribution untuk logistic/ridge) atau **`dekomposisi`** (untuk deret statistik/baseline).
- Mapping ke **7 `kelompok` faktor kebijakan**: `CUACA`, `PASOKAN`, `KONSUMSI_PENDAPATAN`, `TENAGA_KERJA`, `NERACA_EKONOMI`, `TREN_HARGA_LAPANGAN`, `KALENDER`.
- **Properti efisiensi wajib:**
  - Target `forecast`: `satuan_kontribusi = "poin_persen_harga"` (perubahan P50 terhadap harga terakhir).
  - Target `inflasi`: `satuan_kontribusi = "poin_persen_probabilitas"` (dihitung pada probabilitas terkalibrasi: `sum(kontribusi) = probabilitas - probabilitas_dasar`).
- Narasi Bahasa Indonesia (`narrate_forecast`, `narrate_inflation`) konsisten dengan teks existing.

### B. Anomaly Detector (`anomaly_detector.rs`)
- Filter kandidat: `valid_point_count >= 45`, `latest_age_days <= 3`, `weight >= 0.8`.
- **Fitur anomali:** `dev` (log-price minus median `shift(7*k)` untuk `k=1..8`), trailing robust Z-score window `180` hari (skala `IQR / 1.349`, floor `0.005`), `ret_1`, `ret_7`, `rasio_vol` (`vol_7 / vol_90`).
- **Isolation Forest:** `n_estimators=100`, `contamination=0.01`, `random_state=42` (aktif bila `merged_hist >= 200`, sample cap `50_000`).
- **Klasifikasi severity identik:**
  - `KRITIS`: `(|z| >= 3.5 && |dev%| >= 25)` atau `(|z| >= 6 && |dev%| >= 15)`
  - `SIAGA`: `|z| >= 3.5 && |dev%| >= 10`
  - `WASPADA`: `(|z| >= 2.5 && |dev%| >= 5)` atau `(if_outlier && |z| >= 2 && |dev%| >= 5)`

### C. EWS Signal Builder (`signal_builder.rs`)
- Jenis sinyal: `ANOMALI_HARGA`, `PROYEKSI_LONJAKAN`, `TEKANAN_INFLASI`, `SUMBER_DATA`.
- `_id = {cycle_id}:{sinyal_kunci}` (stabil lintas siklus).
- `mark_recovered_signals` & `consolidate_ews_signals`; sinyal **`KRITIS` tidak pernah disaring berdasarkan cooldown**.

---

## 3. Daftar Task

- [x] **26.1 — `ml-eval`: `metrics.rs`, `walk_forward.rs`, `calibration.rs`, `selector.rs`**
  - `price_pair_scores`, `horizon_balanced_scores`, `pinball_loss`, `brier_score`, `f1_score`, `roc_auc_score` (Mann-Whitney U), `build_walk_forward_folds` (**exact match vs `walk_forward_and_anomaly.json` Python!**), `embargo_time_folds`, `compute_pressure_score`, `determine_cycle_phase`, `evaluate_classification_eligibility`, `best_baseline`, `choose_champion` (margin ≥ 5% di setiap lipatan).
  - [x] `mlflow_tracker.rs` (`MlflowConfig`, `RunLogPayload`, `ExperimentTracker`, `NoopTracker` best-effort — transport HTTP opsional saat `MLFLOW_TRACKING_URI` diisi).
- [x] **26.2 — `ml-post`: `explainability.rs`**
  - `map_feature_group` (7 kelompok faktor), `aggregate_factor_groups`, `scale_to_probability_delta` (properti efisiensi eksak), dan narasi Bahasa Indonesia (`narrate_forecast`).
  - [x] Exact path-dependent **TreeSHAP** (`tree_shap.rs`, Lundberg et al. 2020) lulus uji efisiensi `< 1e-9` di seluruh leaf.
- [x] **26.3 — `ml-post`: `anomaly_detector.rs`**
  - `classify_anomaly_severity` (**exact match seluruh 6 kasus `walk_forward_and_anomaly.json` Python!**) + pure-Rust deterministic `IsolationForestModel` (Liu et al., `100` trees, `contamination=0.01`, `seed=42`).
- [x] **26.4 — `ml-post`: `signal_builder.rs`**
  - `build_pressure_signals` (hanya bila `is_eligible == true`), `mark_recovered_signals`, `consolidate_ews_signals` (`KRITIS` tidak pernah tersaring cooldown).
- [x] **26.5 — Unit & Parity Tests**
  - **5/5 `ml-eval` + 3/3 `ml-post` lulus** + exact parity folds & severity di `apps/mlv2/tests/parity_harness.rs`.

---

## 4. Acceptance Criteria

- [x] Model non-baseline tidak pernah lolos tanpa mengalahkan baseline ≥ 5% di semua lipatan seleksi.
- [x] Saat klasifikasi tidak layak (`ROC-AUC < 0.60` atau `Brier >= brier_baseline`), `evaluate_classification_eligibility` mengembalikan `false` dan `build_pressure_signals` tidak menerbitkan `TEKANAN_INFLASI`.
- [x] Properti efisiensi atribusi terpenuhi (`sum(kontribusi) ≈ prob - base_prob`).
- [x] Sinyal `KRITIS` tidak pernah tersaring cooldown.

---

## 5. Progress Log (20 Des 2026)

- **Crate `crates/ml/ml-eval`:** `metrics.rs`, `walk_forward.rs`, `calibration.rs`, `selector.rs`.
- **Crate `crates/ml/ml-post`:** `anomaly_detector.rs`, `explainability.rs`, `signal_builder.rs`.
- **Verifikasi:** clippy `-D warnings` bersih (perbaikan NaN-safe `partial_cmp` pada `calibration.rs`), **5/5 `ml-eval` + 3/3 `ml-post` lulus**, parity date-for-date `build_walk_forward_folds` & 6/6 kasus `classify_anomaly_severity` hijau melawan fixture Python.
- **Pembaruan 20 Des 2026 (`mlflow_tracker` + exact `TreeSHAP`):**
  - `crates/ml/ml-eval/src/mlflow_tracker.rs`: non-fatal `ExperimentTracker` port + `NoopTracker` default (transport HTTP opsional saat `MLFLOW_TRACKING_URI` diisi).
  - `crates/ml/ml-post/src/tree_shap.rs`: **exact path-dependent TreeSHAP** (`base_value + sum(phi) == prediction`, selisih `< 1e-9` pada seluruh 4 sampel cabang).
  - **Verifikasi:** clippy `-D warnings` bersih, **6/6 `ml-eval` + 4/4 `ml-post` lulus**.

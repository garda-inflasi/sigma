
Saya baru mengukur langsung komponen `apps/ml` di mesin ini (**12 CPU core, 24 GB RAM**, `n_jobs=2` sesuai default [settings.py](apps/ml/src/garda_ml/config/settings.py), batas penuh **23 kabupaten × 14 komoditas = 322 seri**, `max_train_rows = 150.000`).

> **Catatan:** angka **Python** adalah hasil ukur nyata di `apps/ml/.venv` + ekstrapolasi linear ke 322 seri. Angka **Rust (`mlv2`)** adalah **estimasi engineering** karena `apps/mlv2` belum ditulis (akan diverifikasi langsung pada tahap M5).

---

### 1. Hasil Ukur Komponen Python vs Estimasi Rust

| Komponen (`apps/ml`) | Python (Terukur) | Estimasi Rust (`mlv2`) | Kenapa? |
| --- | --- | --- | --- |
| **LightGBM Quantile** (3 quantile `P10/P50/P90`, 200 trees, `150k` baris × 28 fitur, `n_jobs=2`) | **2,84 dtk** *(15k: 1,10 dtk · 60k: 1,69 dtk)* | **~2,4 – 2,9 dtk** *(~1,0–1,2×)* | Python sudah memakai C++ (`lib_lightgbm`). Jika Rust pakai `liblightgbm` C FFI, kecepatannya hampir sama. |
| **SHAP `TreeExplainer`** (322 titik inferensi) | **0,07 dtk** | **~0,03 – 0,07 dtk** *(~1–2×)* | Sudah berjalan di C++ di balik layar. |
| **IsolationForest** (cap `50k` baris, 100 trees, `n_jobs=1`) | **0,18 dtk** | **~0,05 – 0,12 dtk** *(~1,5–3×)* | Sudah Cython/C; Rust sedikit lebih cepat karena tanpa overhead Python/pandas. |
| **RandomForest** (`15k` baris, 150 trees, `n_jobs=2`) | **12,08 dtk** | **~1,5 – 4 dtk** *(~3–8×)* | Paralelisasi penuh `rayon` tanpa GIL dan alokasi memori lebih rapat. |
| **Inference API `train_series`** (1 seri 420 hari → ×322 seri sekuensial) | **31,12 ms/seri → ~10,0 dtk** | **~0,3 – 1,0 dtk** *(~10–30×)* | Di Python ini loop murni + grid search; di Rust pure code + `rayon` 12 core. |
| **Inference API `predict_series`** (×322 seri) | **0,22 ms/seri → ~0,07 dtk** | **~0,005 – 0,015 dtk** | Latensi mikro-detik per request. |
| **SARIMAX `(1,1,1)(0,1,1,7)`** (20-origin CV dgn `apply`, 1 seri → ×322 sekuensial) | **141,5 ms/seri → ~45,6 dtk** | **~3 – 8 dtk** *(~6–15×)* | Paralelisasi lintas seri di 12 core + tanpa overhead Python/statsmodels wrapper. |
| **Holt-Winters** (20-origin CV, 1 seri → ×322 sekuensial) | **652,3 ms/seri → ~210,0 dtk (~3,5 mnt)** | **~5 – 15 dtk** *(~14–40×)* | **Bottleneck terbesar #1.** Fit ulang 20× per seri dalam loop sekuensial Python. |

*(Feature engineering Pandas, I/O S3/Postgres, dan klasifikasi menambah sekitar ~10–30 dtk di Python vs ~2–6 dtk di Rust dengan Polars/ndarray.)*

---

### 2. Total Waktu per Siklus Training (322 Seri Penuh)

Pipeline [cycle_runner.py](apps/ml/src/garda_ml/orchestration/cycle_runner.py) memiliki 2 mode:

| Mode Siklus | Python `apps/ml` (default sekuensial, `n_jobs=2`) | Rust `apps/mlv2` (estimasi, `rayon` paralel) | Penghematan |
| --- | --- | --- | --- |
| **`FIT_ULANG` (tiap 1 jam)** — refit model terpilih + LightGBM global + XAI + anomali + I/O | **~25 – 60 dtk** *(~0,5–1 menit)* | **~8 – 18 dtk** | **~3× lebih cepat** |
| **`PENUH` (tiap 24 jam)** — walk-forward CV 5 fold (4 seleksi + 1 holdout) untuk 322 seri (`Holt-Winters` + `SARIMAX` + global LightGBM + klasifikasi + I/O) | **~5 – 6,5 menit** *(didominasi HW ~3,5 mnt + SARIMAX ~45 dtk + grid LGBM)* | **~25 – 55 dtk** *(< 1 menit)* | **~6× – 12× lebih cepat** |

*(Jika jumlah seri di produksi lebih kecil dari 322 — misal hanya 50–100 seri aktif dengan histori ≥ 90 hari — waktu siklus penuh Python turun proporsional ke ~1–2 menit, dan Rust ke ~10–20 detik.)*

---

### 3. Kesimpulan Praktis (Biar Ekspektasi Realistis)

1. **Jangan berharap Rust mempercepat LightGBM.** Bagian LightGBM, SHAP, dan IsolationForest di Python sudah C++/Cython — waktunya bakal hampir identik (`~2,5–3 dtk`).
2. **Keuntungan kecepatan Rust terbesar ada di:**
   - **Per-series loop** (`Holt-Winters`, `SARIMAX`, `inference_api` grid search) karena bebas GIL dan mudah diparalelkan dengan `rayon` di 12 core.
   - **Feature engineering** (`pandas` → `polars`/`ndarray`) & serialisasi BSON/JSON/Parquet.
3. **Catatan penting:** `torch` tidak terpasang di `.venv` lokal saat ini — bila nanti `pytorch_gnn` diaktifkan, waktu training akan jauh didominasi GPU/CPU deep learning di kedua bahasa.
4. **Bonus non-kecepatan dari `mlv2`:** penggunaan RAM jauh lebih kecil (ratusan MB–GB dengan stack Python/pandas/sklearn → puluhan MB–ratusan MB), startup instan, dan satu binary tanpa `.venv`/dependensi Python.

Kalau mau, saya juga bisa mencantumkan target *baseline benchmark* ini ke [27-mlv2-serving-control-dan-cutover.md](docs/tasksml-rust/27-mlv2-serving-control-dan-cutover.md) supaya nanti saat implementasi M5 ada patokan ukur yang jelas.

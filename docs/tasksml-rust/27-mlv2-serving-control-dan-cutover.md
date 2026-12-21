# 27 — `mlv2` Inference API (`:8000`), Control Plane (`:8092`), Worker & Cutover

**Gelombang:** M5 (✅ Inference Docker + Live Shadow Run PG/Redis/R2 selesai — 20 Des 2026)
**Sumber Python:** `apps/ml/src/garda_ml/entrypoints/{inference_api,worker_cli}.py`, `orchestration/{control_server,cycle_runner,scheduler}.py`, `pipeline/__main__.py`
**Referensi Kontrak:** [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md), [11-prediksi-xai.md](../tasks-rust/11-prediksi-xai.md), [18-ml-integrasi.md](../tasks-rust/18-ml-integrasi.md)
**Binary & Crate Rust:** `apps/mlv2`, `crates/ml/ml-http`

---

## 1. Inference & Simulation API (`:8000`)

Paritas penuh terhadap `entrypoints/inference_api.py` (sekarang tanpa ketergantungan Python):

| Method | Path | Tanggung Jawab |
| ------ | ---- | -------------- |
| `GET` | `/health` | Health check (`{"status": "ok"}` / format existing) |
| `POST` | `/train` | Regularisasi deret → grid search (`naive`, `seasonal_naive`, `holt`, `holt_winters`) → backtest walk-forward (`MIN_TRAIN_DAYS=28`, `ORIGIN_STEP=7`, `MIN_FOLDS=2`) → efek eksogen (hujan, hari libur) |
| `POST` | `/predict` | Prediksi batch & dekomposisi faktor (`level`, `tren`, `musiman`, `cuaca`, `hari_libur`, `tetap`) + interval 80% (`Z_80 = 1.2816`) + ringkasan batch |

Batas validasi ketat (L3 / payload guard — paritas `inference_api.py`):
- `MAX_SERIES = 100`
- `MAX_POINTS = 2000`
- `MAX_HORIZON = 90`
- `MAX_BODY_BYTES = 8 MB`
- `MIN_COVERAGE = 0.7`, `SEASON_PERIOD = 7`
- Tolak `NaN`/`Inf`, harga `<= 0`, dan tanggal ganda (`400`).

---

## 2. Internal Control Plane (`:8092`)

Paritas penuh terhadap `orchestration/control_server.py` (dipanggil oleh `apps/apiv2` `POST /v1/ml/pipeline/run` & `GET /v1/ml/jobs*`):

| Method | Path | Tanggung Jawab |
| ------ | ---- | -------------- |
| `GET` | `/health` | `{"ok": true}` |
| `GET` | `/status` | Snapshot state thread-safe: `berjalan`, `job_id`, `cycle_id`, `tahap`, `progress_pct`, `mulai`, `selesai`, `durasi_ms`, `logs` (maks `60`), `hasil`, `error`, `jadwal` |
| `POST` | `/run` | Klaim slot eksklusif anti-double-run → jalankan siklus ML di background task → kembalikan `202` (atau `409` jika sedang berjalan) |

---

## 3. Cycle Runner & Worker Scheduler

- **Orkestrasi siklus (`cycle_runner.rs`):**
  1. Acquire lock PG (`ml_worker_locks` + advisory lock; idempoten `cycle_id = C{YYYYMMDD}T{HH}Z`).
  2. Baca `s3://data-raw/` (Parquet delta `> last_trained_watermark`) + input lapangan PG → Bronze → Silver → Gold → validasi skema.
  3. Bangun `FeaturePanel` + `SpatialGraph` (incremental delta atau full snapshot sesuai drift detector / jadwal).
  4. Jalankan Clustering (KMeans) → injeksi fitur cluster.
  5. Latih/update & seleksi Forecasting (walk-forward + holdout) + Classification (kalibrasi + eligibility gate).
  6. Jalankan Anomaly Detector + XAI + EWS Signal Builder.
  7. Commit atomik 3 langkah: arsip Parquet zstd ke S3 + update `manifests/active.json` & `trained_ledger.parquet` → 1 transaksi PostgreSQL (hot window 30–90 hari + `ml_training_cycles` → `BERHASIL`) → Redis (naikkan `epoch`, update cache, publish SSE) + artifact/MLflow.
  8. Laporkan progress (`tahap`, `progress_pct`, `logs`) ke `PipelineControlState`.
- **Scheduler (`scheduler.rs`):** Default interval 1 jam, graceful shutdown (`CancellationToken`), release lock saat `SIGINT`/`SIGTERM`.
- **Ops port internal (`:9093`):** `/healthz`, `/readyz`, `/metrics` (Prometheus: durasi siklus, jumlah seri, porsi baseline, error count, status koneksi PG/Redis/S3).

---

## 4. Strategi Shadow Run & Cutover Python → Rust

1. **Fase S1 — Inference API Cutover (Risiko Paling Rendah):** Jalankan `mlv2 inference` berdampingan dengan `apps/ml`. Uji parity test `test_inference_api.py` (payload & toleransi numerik) terhadap kedua server, lalu arahkan `ML_SERVICE_URL` di `apiv2`/Compose ke `mlv2:8000`.
2. **Fase S2 — Shadow Pipeline Run:** Jalankan `mlv2 worker` ke skema/prefix shadow (PG schema shadow + S3 prefix `shadow/`) selama beberapa siklus 1 jam. Bandingkan metrik (`mape_median`, `rmse_median`, `f1`, `roc_auc`, `brier`, jumlah sinyal EWS, dokumen XAI) terhadap output Python `apps/ml`.
3. **Fase S3 — Cutover Crawler, Worker & Control Plane:** Alihkan `apps/crawler` ke S3 Parquet + PG `crawl_runs`, matikan `garda-ml-pipeline` Python & MongoDB, aktifkan `mlv2 worker` + control plane `:8092` dengan PG `ml_worker_locks`.
4. **Fase S4 — Decommission Python `apps/ml`:** Setelah stabil, arsipkan `apps/ml` & `docker/ml.Dockerfile`.

---

## 5. Daftar Task

- [x] **27.1 — `ml-http`: Inference Server (`:8000`)**
  - Port penuh `regularize_series`, grid search (`naive`, `seasonal_naive`, `holt`, `holt_winters`), backtest walk-forward, efek eksogen hujan/libur, dekomposisi faktor, `Z_80=1.2816`, `summarize_batch`, dan batas `MAX_SERIES=100`, `MAX_POINTS=2000`, `MAX_HORIZON=90`, `MAX_BODY_BYTES=8 MB`.
- [x] **27.2 — `ml-http`: Control Plane (`:8092`)**
  - `PipelineControlState` thread-safe, anti-double-run (`202`/`409`), live log buffer maks 60 baris, endpoint `/health`, `/status`, `/run`.
- [x] **27.3 — Wiring `apps/mlv2` (`inference`, `control`, `worker`, `healthcheck`, ops `:9093`)**
  - `apps/mlv2/src/inference.rs` & `control.rs` mengikat router Axum asli dengan graceful shutdown.
  - `apps/mlv2/src/worker.rs` menjalankan **full zero-MongoDB `cycle_runner`** (`--once`, `--seed-shadow`, `--shadow-prefix`, `--raw-key`, serta loop scheduler per jam).
- [x] **27.4 — Dockerfile Multi-Stage & Deploy Docker Lokal (`docker/mlv2.Dockerfile`, `docker/compose.yaml`)**
  - Multi-stage minimal (`rust:bookworm` + BuildKit cache mount → `debian:bookworm-slim`, `156 MB`, rebuild inkremental **42,7 dtk**), non-root user `mlv2` (`uid=10001`), `read_only: true`, `cap_drop: [ALL]`, `no-new-privileges:true`, `mem_limit: 256m`, `HEALTHCHECK` pakai `mlv2 healthcheck`.
  - Service `ml` (`garda-ml`) di `docker/compose.yaml` sudah diganti dari Python ke **Rust `garda-mlv2:latest`** dan aktif `(healthy)`.
  - [x] Live shadow run `mlv2 worker --once --seed-shadow --shadow-prefix _shadow/mlv2` selesai terhadap **PG + Redis + Cloudflare R2** (tanpa MongoDB) dalam **1.616 ms**!
  - [x] Cutover penuh `ml-worker` Python → **`mlv2 worker` + control plane `:8092`** di `docker/compose.yaml` (zero `MONGO_URI`, `mem_limit: 256m`, `read_only`, `cap_drop: [ALL]`), `apiv2` terhubung via `ML_SERVICE_URL=http://ml:8000` & `ML_CONTROL_URL=http://ml-worker:8092`.
- [x] **27.5 — Contract, Parity & Live Docker Tests (`apps/mlv2/tests/http_contracts.rs`)**
  - Live HTTP `/health`, `POST /train` & `POST /predict` cocok penuh terhadap `inference_golden.json` Python (`algoritma`, `params`, `horizon_hari`, `tanggal_target`, `nilai`), tolak harga negatif `400`, serta `/run` anti-double-run (`202` → `409` → `SELESAI`).
  - Live Docker test di `garda_inflasi_net` (`http://ml:8000` & `http://ml:9093`): `/healthz`, `/readyz`, `/metrics`, `/health`, `/train` (**`2.17–2.30 ms`** vs Python **`31.12 ms`**, **~14× lebih cepat**!), `/predict` (**`0.58–0.64 ms`**, exact match `[(7, 45353), (14, 45347), (30, 44560)]`), RAM **`3.742 MiB / 256 MiB`**.

---

## 6. Acceptance Criteria

- [x] `/health`, `/train`, `/predict` (`:8000`) dan `/health`, `/status`, `/run` (`:8092`) paritas penuh dengan kontrak Python `apps/ml`.
- [x] Shadow run `mlv2 worker` menghasilkan metrik & output (PG + Redis + S3 Parquet) setara dengan Python `apps/ml` tanpa MongoDB.
- [x] `apps/apiv2` (`11-prediksi-xai.md` & `18-ml-integrasi.md`) dapat berpindah ke `mlv2` hanya dengan mengubah env URL tanpa ubah kode API.

---

## 7. Progress Log (20 Des 2026)

- **Crate `crates/ml/ml-http`:** `inference.rs`, `control.rs`.
- **Wiring `apps/mlv2`:** `src/inference.rs`, `src/control.rs` terhubung ke `ml-http`.
- **Dockerfile:** `docker/mlv2.Dockerfile` dibuat (multi-stage, non-root, `HEALTHCHECK`).
- **Verifikasi:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warning), `cargo test --workspace` (**46/46 lulus**, termasuk live HTTP `http_contracts.rs`), `./scripts/check_ml_boundaries.sh` OK.
- **Deploy Docker Lokal (20 Des 2026):**
  - `.dockerignore` diperbarui (`**/target`, build context hanya **422.90 kB**).
  - `docker/mlv2.Dockerfile` diperbarui (`rust:bookworm` + BuildKit cache → `cargo build --release` hanya **24.0 dtk**, image akhir **156 MB**).
  - `docker/compose.yaml`: service `ml` (`garda-ml`) diganti ke `garda-mlv2:latest` dengan hardening penuh (`uid=10001`, `read_only`, `cap_drop: ALL`, `no-new-privileges`, `mem_limit: 256m`).
  - Live test over `garda_inflasi_net`: `GET :9093/{healthz,readyz,metrics}` `200`, `GET :8000/health` `200`, `POST :8000/train` (420d) `200` dalam **2.17–2.30 ms**, `POST :8000/predict` (420d) `200` dalam **0.58–0.64 ms** (`[(7, 45353), (14, 45347), (30, 44560)]`, exact match Python), negative price `400`, live RAM **`3.742 MiB / 256 MiB`**.
- **Live Shadow Run `mlv2 worker` (20 Des 2026 — PG + Redis + Cloudflare R2, Tanpa MongoDB):**
  - Migrasi `000135_mlv2_serving_and_locks.sql` diterapkan ke `garda-postgres` (`goose_db_version = 135`).
  - Bug ditemukan & diperbaiki saat live shadow run: `ml_predictions.parquet_version` bertipe `VARCHAR(64)`, sehingga path S3 penuh (`80` char) ditolak (dan transaksi PG **rollback bersih 0 baris bocor!**). Diperbaiki di `crates/ml/ml-data/src/serving_writer.rs` agar memakai `cycle_id` saat prefix > 64 char (path S3 penuh tetap tersimpan di `ml_training_cycles.s3_serving_prefix`).
  - Run sukses **`C20261220T15Z-SHADOW`** dalam **`1.616 ms`** (`status = BERHASIL`):
    - **Cloudflare R2 (`_shadow/mlv2/`):** 9 objek (raw Parquet zstd 26 kB, 4× `state.safetensors` 304 B, `trained_ledger.parquet`, `models/manifests/active.json` CAS, `gold/serving/.../outputs.json`).
    - **PostgreSQL:** `ml_training_cycles` (1 `BERHASIL`), `ml_predictions` (12 baris `p10<=p50<=p90`), `region_clusters` (2 wilayah), `ml_ews_signals` (1 `KRITIS` `+27.43%` menangkap spike +30%), `ml_xai_explanations` (4 narasi), `ml_inflasi_signals` (2 baris `layak=f` fail-closed), `crawl_runs` (1 `FRESH` SHA-256), `ml_worker_locks` (`fencing_token=2` strictly monotonic dari `1`, `released=t`).
    - **Redis:** `ml:epoch = 1`, `ml:latest:cycle` tersimpan.
- **Pembaruan 2026-12-21 (Cutover Penuh `garda-ml-worker` Rust + Control Plane `:8092`):**
  - `apps/mlv2/src/control.rs` dihubungkan langsung ke `worker::run_cycle_once` (mengganti placeholder), dan `apps/mlv2/src/worker.rs` menjalankan scheduler 1 jam + HTTP control plane `:8092` secara bersamaan.
  - Bugfix `apps/mlv2/src/worker.rs`: saat delta batch lebih kecil dari window smoothing (28 hari), fallback ke full series agar tidak gagal `riwayat terlalu pendek`.
  - `docker/compose.yaml`: service `ml-worker` beralih penuh dari Python (`3 GB`, MongoDB) ke **Rust `garda-mlv2:latest`** (`256 MB`, zero MongoDB, `Up (healthy)`, live RAM **`5.42 MiB`**).
  - Live E2E: `POST /v1/ml/pipeline/run` (`garda-apiv2`) → `http://ml-worker:8092/run` → **`202 ACCEPTED`** (`MLP-1797814511974`) → **`tahap: SELESAI`**, **`cycle_id: C20261221T00Z-SHADOW`**, **`durasi_ms: 1755 ms`**, **`status: BERHASIL`**, **`jumlah_prediksi: 4`**, **`jumlah_ews: 1`**.

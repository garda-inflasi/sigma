# Tasks Refactor `apps/mlv2` (Rust)

Daftar task refactor **`apps/ml` (Python) → `apps/mlv2` (Rust)** dengan paritas penuh terhadap metode, 12 `ModelFamily`, hyperparameter, aturan anti-leakage, dan seluruh fitur existing di `apps/ml/src/garda_ml/`.

> **Stack Tunggal:** **PostgreSQL + Redis/Valkey + S3/MinIO** — **tanpa MongoDB** dan **tanpa `pgvector`**.
>
> **Referensi Kontrak & Dokumen Terkait:**
> - Pipeline Data & ML (referensi lama; transisi MongoDB → S3 Parquet dicatat di [23](23-mlv2-data-dan-medallion.md)): [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md)
> - Integrasi `apiv2` ↔ ML (PG Hot Serving, Redis `epoch`/SSE, S3 Parquet & Pengaya): [18-ml-integrasi.md](../tasks-rust/18-ml-integrasi.md)
> - Endpoint Prediksi & XAI di `apiv2`: [11-prediksi-xai.md](../tasks-rust/11-prediksi-xai.md)
> - Indeks Tasks `apps/apiv2` (Rust): [docs/tasks-rust/README.md](../tasks-rust/README.md)

---

## Ringkasan Indeks

| # | Modul `mlv2` | Sumber Python (`apps/ml/src/garda_ml/...`) | Crate Rust (`crates/ml/...`) | Gelombang | Berkas |
| - | ------------ | ------------------------------------------ | ---------------------------- | :-------: | ------ |
| 22 | Arsitektur, Matriks Library Model, Konstanta & Parity Harness | `config/*`, `domain/*`, `__main__.py` | `ml-domain` | M0 ✅ | [22-mlv2-arsitektur-dan-fondasi.md](22-mlv2-arsitektur-dan-fondasi.md) |
| 23 | Data Layer (`s3://data-raw/` Parquet, PG `crawl_runs`/Lock/Hot Serving, Redis `epoch`, Medallion) | `data/*`, `apps/crawler/*`, `features/{silver_transformer,gold_builder,pandera_schemas}.py` | `ml-data`, `ml-features` | M1 ✅ (live PG/Redis/R2) | [23-mlv2-data-dan-medallion.md](23-mlv2-data-dan-medallion.md) |
| 24 | Feature Engineering (Price, Weather `t-2`, Hijriah, Macro `asof`, Cluster, Graph) | `features/{alignment,builder,calendar,cluster,graph,macro,price,weather}*` | `ml-features` | M2 ✅ | [24-mlv2-feature-engineering.md](24-mlv2-feature-engineering.md) |
| 25 | 12 Model, Hyperparameter & Registry (Forecasting, Classification, Clustering) | `models/*`, `config/model_specs.py` | `ml-models` | M3 🟡 (core + parity ✅) | [25-mlv2-model-dan-training.md](25-mlv2-model-dan-training.md) |
| 26 | Walk-Forward CV, Kalibrasi, XAI (TreeSHAP), Anomali & EWS Signals | `evaluation/*`, `postprocessing/*` | `ml-eval`, `ml-post` | M4 🟡 (core + parity ✅) | [26-mlv2-evaluasi-xai-dan-ews.md](26-mlv2-evaluasi-xai-dan-ews.md) |
| 27 | Inference API (`:8000`), Control Plane (`:8092`), Worker & Cutover | `entrypoints/*`, `orchestration/*`, `pipeline/*` | `ml-http`, `apps/mlv2` | M5 ✅ (`ml` Docker + Shadow Run) | [27-mlv2-serving-control-dan-cutover.md](27-mlv2-serving-control-dan-cutover.md) |
| 28 | AI Incremental, TSFM & S3-Native RAG 500k (`USearch` + `Safetensors` + `Parquet`) | *(Arsitektur baru M6, 4 zona terpisah di S3/MinIO + PG + Redis)* | `ml-incremental`, `ml-memory`, `ml-tsfm` | M6 ✅ (usearch `mmap` 500k `p95=0.216ms` + R2 Parquet) | [28-arsitektur-ai-incremental-rag-tsfm.md](28-arsitektur-ai-incremental-rag-tsfm.md) |

---

## Urutan Gelombang Eksekusi (M0–M5)

1. **M0 — Fondasi & Parity Harness ([22](22-mlv2-arsitektur-dan-fondasi.md)):** `ml-domain`, matriks library model (LightGBM FFI, GBDT pure Rust, GNN opsional), konstanta identik, golden fixture dari Python `apps/ml`.
2. **M1 — Data Layer & Medallion ([23](23-mlv2-data-dan-medallion.md)):** Kontrak hasil crawler Parquet zstd di `s3://data-raw/` + PG `crawl_runs`, Bronze → Silver → Gold (`delta/`), PG `ml_worker_locks`, atomic serving (S3 arsip Parquet + PG hot window + Redis `epoch`/SSE).
3. **M2 — Feature Engineering ([24](24-mlv2-feature-engineering.md)):** Price, weather (`t-2`), calendar/Hijriah, macro (`asof_release`), cluster, dan Haversine spatial graph.
4. **M3 — 12 Model & Training ([25](25-mlv2-model-dan-training.md)):** Forecasting (9 model), classification (4 backend/model), dan clustering (KMeans).
5. **M4 — Evaluasi, XAI, Anomali & EWS ([26](26-mlv2-evaluasi-xai-dan-ews.md)):** Walk-forward 4+1 lipatan, margin 5%, eligibility gate (`ROC-AUC >= 0.60`), kalibrasi, TreeSHAP, robust Z + IsolationForest, dan signal builder.
6. **M5 — Serving, Control Plane & Cutover ([27](27-mlv2-serving-control-dan-cutover.md)):** Inference API (`:8000`), control plane (`:8092`), scheduler 1 jam, shadow run, cutover & decommission `apps/ml`.
7. **M6 — AI Incremental, TSFM & S3-Native RAG 500k ([28](28-arsitektur-ai-incremental-rag-tsfm.md)):** 4 zona terpisah (Raw / Delta / Trained / Serving), `trained_ledger.parquet`, state update `O(1)` (`state.safetensors`), LightGBM continuation, reconciliation gate & drift detector, memori RAG 500k (**`USearch` + `embeddings.safetensors` + `metadata.parquet`** di S3, `mmap` lokal), dan kandidat zero-shot TSFM (`ort`/`candle`).

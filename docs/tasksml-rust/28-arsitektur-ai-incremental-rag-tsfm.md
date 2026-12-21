# 28 — Arsitektur AI Incremental, TSFM & S3-Native RAG (`USearch` + `Safetensors` + `Parquet`)

**Gelombang:** M6 (✅ Selesai — `ml-incremental`, `ml-memory` + native C++ `usearch` `mmap` 500k, `ml-tsfm`, & integrasi RAG `policy-brief`)
**Referensi Kontrak:** [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md), [22-mlv2-arsitektur-dan-fondasi.md](22-mlv2-arsitektur-dan-fondasi.md), [23-mlv2-data-dan-medallion.md](23-mlv2-data-dan-medallion.md), [27-mlv2-serving-control-dan-cutover.md](27-mlv2-serving-control-dan-cutover.md), [15-policy-brief.md](../tasks-rust/15-policy-brief.md)
**Crate Rust Baru:** `crates/ml/ml-incremental`, `crates/ml/ml-memory` (opsional `crates/ml/ml-tsfm`)

> **Keputusan Arsitektur Final (Target 500k, Stack Tunggal):**
> - **Stack:** **PostgreSQL + Redis/Valkey + S3/MinIO** (**tanpa MongoDB**, **tanpa `pgvector`**, **tanpa server vector DB**, **tanpa Lance**).
> - **Target 500k vektor RAG / memori:** **`USearch` (`.usearch`, HNSW `i8`/`f16`, `mmap` lokal) + `.safetensors` (source of truth & state $O(1)$) + `.parquet` zstd (metadata & delta tabular)** + kolom filter kompak di RAM (~10–20 MB).
> - **Pemisahan 4 zona ketat:** data mentah (`data-raw`) **tidak pernah** digabung/dicampur dengan data delta, state/memori terlatih, atau hasil akhir serving.

---

## 1. Peran Setiap Format (Target 500k Data)

| Format | Dipakai Untuk | Ukuran & Performa di 500k |
| --- | --- | --- |
| **`.usearch` (HNSW `i8`/`f16`)** | Serving index pencarian vektor (ANN) di `s3://ml-models/memory/index/` → cache disk lokal **`mmap`** | **~450 MiB (`i8`) / ~800 MiB (`f16`, `D=768`)** atau **~430 MiB (`f16`, `D=384`)**; query **`~1–3 ms` p95** |
| **`.safetensors`** | Source of truth shard embedding (immutable, untuk rebuild HNSW saat compaction/delete) + `state.safetensors` update $O(1)$ + bobot neural/TSFM | Zero-copy `mmap`, aman tanpa pickle RCE, load sub-ms via crate `safetensors` |
| **`.parquet` (zstd)** | Data mentah crawler (`data-raw`), delta harian (`data-gold/delta`), metadata dokumen/intervensi (`metadata.parquet`), `trained_ledger.parquet`, arsip serving permanen | 500k × 28 kolom `f32` ≈ **10–25 MB**; kompresi 5–10× lebih hemat dari BSON |
| **`.txt` (LightGBM native)** | `booster.txt` untuk *incremental continuation* (`init_model`) | Format native `liblightgbm` |
| **Compact Filter Columns (RAM)** | Array kompak `(id, kabupaten, komoditas, timestamp, source_type)` dari `metadata.parquet` untuk pre-filter cepat | **~10–20 MB** di RAM untuk 500k baris |
| **`manifest.json` (atomik `ETag`)** | Pointer versi aktif model, state, ledger, dan indeks memori | Swap versi tanpa downtime & rollback instan |

*(Lance ditunda sampai korpus vektor melewati **> 2–5 juta** dan tidak lagi nyaman di-`mmap` satu node.)*

---

## 2. Tata Letak 4 Zona Terpisah (Raw Tidak Pernah Dicampur Trained)

```text
# ── ZONA 1: RAW (MENTAH, IMMUTABLE, APPEND-ONLY) ─────────────────────────
s3://data-raw/
├── sumber=PIHPS/dataset=harga_pangan_harian/dt=YYYY-MM-DD/run_id=<id>/part-000.parquet
├── sumber=BMKG/dataset=prakiraan_cuaca_adm4/dt=YYYY-MM-DD/run_id=<id>/part-000.parquet
├── sumber=BPS/dataset=inflasi_bulanan/dt=YYYY-MM-DD/run_id=<id>/part-000.parquet
└── _manifests/run_id=<id>.json                  # Checksum, row count, schema_version
# + Metadata run & freshness di PostgreSQL: tabel `crawl_runs`

# ── ZONA 2: DELTA & FITUR SIAP TRAIN (HANYA DATA BARU > WATERMARK) ───────
s3://data-silver/                                # Hasil bersih dari raw (silver_*.parquet)
s3://data-gold/
├── delta/batch_id=<id>/features.parquet         # Hanya baris baru setelah last_trained_watermark
├── snapshots/dt=YYYY-MM-DD/*.parquet            # Snapshot penuh untuk full retrain berkala
└── serving/dt=YYYY-MM-DD/cycle_id=<id>/*.parquet # Arsip permanen hasil akhir (cold archive)

# ── ZONA 3: TRAINED (MODEL, STATE, MEMORI LAMA & LEDGER) ─────────────────
s3://ml-models/
├── manifests/
│   ├── active.json                              # Pointer atomik versi aktif (ETag If-Match)
│   └── history/<cycle_id>.json                  # Arsip rollback
├── trained_ledger.parquet                       # Watermark & daftar batch_id yang sudah dilatih
├── state/<model_key>/<cycle_id>/
│   ├── state.safetensors                        # State Kalman / Holt-Winters / RLS (O(1) update)
│   ├── booster.txt                              # LightGBM model untuk continuation (`init_model`)
│   └── drift_ref.parquet                        # Referensi distribusi untuk deteksi drift (PSI)
├── tsfm/<model_name>/
│   ├── model.onnx                               # Chronos / TimesFM / Moirai (zero-shot)
│   └── model.safetensors
└── memory/                                      # S3-Native RAG & Outcome Memory (500k target)
    ├── manifest.json                            # Daftar shard aktif + indeks .usearch aktif + SHA-256
    ├── shards/
    │   └── dt=YYYY-MM-DD_<uuid>/
    │       ├── embeddings.safetensors           # float16 / int8 [M, D] (append-only, immutable)
    │       └── metadata.parquet                 # [id, source_type, wilayah, komoditas, ts, text, outcome_json]
    └── index/
        └── ann_<version>.usearch                # Indeks HNSW terkompaksi (mmap lokal!)

# ── ZONA 4: HASIL AKHIR / SERVING (HOT & REAL-TIME) ──────────────────────
PostgreSQL (primary_db):   hot window 30–90 hari (partisi bulanan + JSONB) -> dibaca apiv2 & JOIN master
Redis / Valkey:            cache snapshot `ml:latest:*` (invalidasi `epoch`) + Pub/Sub SSE
```

---

## 3. Alur "Train Data Baru Saja & Cocokkan ke Hasil Akhir"

1. **Ambil Delta Saja:** bandingkan run baru di `s3://data-raw/` + `crawl_runs` + input lapangan PG terhadap **`last_trained_watermark`** di `trained_ledger.parquet`. Tulis hanya baris baru ke `s3://data-gold/delta/batch_id=<id>/`.
2. **Incremental Update (bukan full retrain):**
   - **State-space (`Holt-Winters` / `Kalman` / `RLS`):** muat `state.safetensors` lama → update $O(1)$ dari delta → simpan versi baru.
   - **LightGBM:** muat `booster.txt` lama → lanjutkan training (`init_model`) pada delta (+ *experience replay* kecil dari snapshot Gold untuk mencegah lupa pola musiman).
   - **Memori RAG (500k):** buat embedding **hanya** untuk teks/dokumen/hasil intervensi baru → append shard `embeddings.safetensors` + `metadata.parquet` → `.add()` ke `ann.usearch`.
   - **TSFM Zero-Shot (`ml-tsfm`, opsional):** Chronos / TimesFM / Moirai via `ort`/`candle` langsung prediksi dari konteks terbaru tanpa training ulang (khusus *cold-start* seri pendek `< 30` hari).
3. **Reconciliation Gate (Cocokkan ke Hasil Akhir):**
   - Uji model/state baru terhadap validasi terbaru & **drift detector (`PSI` / `Page-Hinkley`)**.
   - **Lulus:** update atomik `manifests/active.json` (`ETag If-Match`), tulis arsip S3 Parquet + 1 transaksi PG (hot window) + Redis (`epoch` & Pub/Sub SSE), lalu majukan `trained_ledger.parquet`.
   - **Gagal / memburuk:** tolak update, versi lama tetap aktif, kirim alert drift.
4. **Full Retrain & Compaction Terjadwal:**
   - Hanya dijalankan saat **drift terdeteksi**, ada **revisi data historis**, atau jadwal berkala (mingguan/bulanan) dari `s3://data-gold/snapshots/`.
   - Di 500k baris tabular × 28 fitur, full retrain LightGBM di Rust (~8–12 core) tetap sangat cepat (~5–12 detik).
   - Compaction mingguan me-rebuild `.usearch` dari shard `.safetensors` aktif (bersih dari data terhapus).

---

## 4. Rekomendasi Crate Rust

- **S3 / MinIO:** `object_store` (native Arrow/Parquet) atau `aws-sdk-s3`
- **Tensor & Zero-Copy:** `safetensors` + `memmap2` + `half` (`f16`)
- **Columnar / Delta:** `arrow` + `parquet` + `polars`
- **Indeks Vektor 500k:** `usearch` (HNSW, `i8`/`f16`, `mmap`, incremental add)
- **Inference TSFM / Embedding Lokal:** `ort` (ONNX Runtime) atau `candle`
- **SIMD Cosine Fallback (shard kecil):** `simsimd`

---

## 5. Daftar Task (M6)

- [x] **28.1 — `manifest.json`, `trained_ledger.parquet` & S3 Cache Manager (`ml-data`)**
  - Atomic manifest read/write (`ETag If-Match` terverifikasi live di Cloudflare R2!), `TrainedLedger` Parquet zstd roundtrip, SHA-256 verification.
  - [x] Local NVMe cache garbage collector (`cache_gc.rs`: `plan_cache_gc` melindungi seluruh shard aktif di `manifest.json` & memangkas shard kedaluwarsa/di atas budget byte).
- [x] **28.2 — Incremental State & Drift Detector (`ml-incremental`)**
  - `IncrementalSmoothingState` ($O(1)$ `update_one` + serialize/deserialize **`.safetensors`** resmi).
  - `population_stability_index` (`PSI`), `PageHinkley` streaming detector, dan `evaluate_reconciliation_gate` (`PromoteIncremental` / `RejectRegression` / `TriggerFullRetrain`).
  - [x] Warm-start tree continuation pure-Rust (`HgbQuantileModel::continue_fit` di `ml-models/src/trees.rs`; backend `liblightgbm` `init_model` opsional).
- [x] **28.3 — S3-Native RAG Memory (`ml-memory`, tanpa `pgvector`)**
  - Encoder/decoder **`float16` `embeddings.safetensors`** (hemat 50% RAM/S3), `MemoryManifest`, `MemoryMetadata` kompak di RAM, `MemoryFilter`, dan `LocalMemoryStore` (incremental `append` + pre-filtered cosine search).
  - [x] Pure-Rust **HNSW ANN index** (`hnsw_index.rs`: incremental `add()`, filtered search via `MemoryFilter`, `compact_from` rebuild dari shard immutable; backend C++ `usearch` opsional untuk skala 500k+ `mmap`).
- [x] **28.4 — Zero-Shot TSFM Candidate (`ml-tsfm`, feature flag `tsfm`)** *(crate `crates/ml/ml-tsfm` selesai di balik feature flag `tsfm`: `TsfmModelManifest`, `validate_safetensors_header`, `LocalTsfmAdapter` untuk cold-start `< 30` hari; `cargo check -p ml-tsfm --features tsfm` & unit test lulus)*
- [x] **28.5 — Integrasi Tool-Use LLM & Policy Brief (`apiv2`)** *(`BriefMemoryRetriever` di `http-api/src/brief_memory.rs` memakai `ml-memory` `HnswIndex` + `f16` `.safetensors`, live terintegrasi di `POST /v1/policy-brief/generate` → `201`, top-3 `rag_context` `MEM-INT-001`)*
- [x] **28.6 — Benchmark Target 500k & Parity Verification** *(release `--features usearch` **500.000 vektor penuh** `dim=128`: `i8` file **`131.88 MiB`**, `mmap_load=11.64 ms`, `p50=0.103 ms` / **`p95=0.216 ms`** / `p99=0.517 ms`; `f16` file **`192.91 MiB`**, `mmap_load=11.53 ms`, `p50=0.173 ms` / **`p95=0.260 ms`** / `p99=0.526 ms`; `incremental_vs_full_parity` Δ MAPE `0.0000%`, **9.7× lebih cepat**)*

---

## 6. Acceptance Criteria

- [x] Seluruh stack berjalan hanya dengan **PostgreSQL + Redis/Valkey + S3/MinIO** (tanpa MongoDB, `pgvector`, maupun Lance).
- [x] Data mentah (`s3://data-raw/`) terpisah total dan tidak pernah termodifikasi oleh proses training.
- [x] `evaluate_reconciliation_gate` menahan promosi `manifests/active.json` jika metrik memburuk.
- [x] Artefak `.safetensors` (`state.safetensors` & `embeddings.safetensors` `f16`) terverifikasi roundtrip tanpa pickle.
- [x] Benchmark query RAG 500k vektor `< 3–5 ms` p95 via `.usearch` HNSW `mmap` lokal. *(diverifikasi `--release --features usearch` pada **500.000 vektor penuh `dim=128`**: `i8` **`p95=0.216 ms`** / `f16` **`p95=0.260 ms`**, `mmap_load ~11.5 ms`)*

---

## 7. Progress Log (20 Des 2026)

- **Crate `crates/ml/ml-incremental`:** `state.rs` (`IncrementalSmoothingState` $O(1)$ + `.safetensors`), `drift.rs` (`PSI`, `PageHinkley`, `evaluate_reconciliation_gate`).
- **Crate `crates/ml/ml-memory`:** `shard.rs` (`f16` `embeddings.safetensors` + `MemoryManifest` + `MemoryFilter` + `LocalMemoryStore` incremental append & filtered cosine search; feature flag `usearch` disiapkan).
- **Pembaruan 20 Des 2026 (`cache_gc` + `hnsw_index` + warm tree continuation):**
  - `crates/ml/ml-incremental/src/cache_gc.rs`: `plan_cache_gc` (shard aktif `manifest.json` tidak pernah di-evict).
  - `crates/ml/ml-memory/src/hnsw_index.rs`: pure-Rust `HnswIndex` (incremental `add`, pre-filtered cosine search, `compact_from` rebuild) — lulus uji recall (`score > 0.85`) & latency (`< 20 ms` debug) pada 300 vektor terfilter.
  - **Verifikasi:** clippy `-D warnings` bersih, **3/3 `ml-incremental` + 2/2 `ml-memory` lulus**, `./scripts/check_ml_boundaries.sh` OK.
- **Pembaruan 2026-12-21 (`ml-tsfm`, integrasi RAG `policy-brief`, benchmark & parity `28.6`):**
  - Crate `crates/ml/ml-tsfm` ditambahkan (behind `--features tsfm`, header `.safetensors` validator, `LocalTsfmAdapter` cold-start `< 30` hari).
  - `crates/adapters/http-api/src/brief_memory.rs` (`BriefMemoryRetriever`): `ml-memory` `HnswIndex` + roundtrip `f16` `.safetensors` dihubungkan ke `POST /v1/policy-brief/generate` (`201`, top hit `MEM-INT-001` skor `0.542`, ditambah fix constraint `kode`/`rekomendasi`/`halaman`/`sumber_narasi` di `save_generated_brief_tx`).
  - `crates/ml/ml-incremental/tests/incremental_vs_full_parity.rs`: `mape_full=0.4164% (455.4 µs)` vs `mape_inc=0.4164% (46.9 µs)` (**9.7× lebih cepat**, `state.safetensors = 304 B`, Δ MAPE `0.0000%`).
  - `crates/ml/ml-memory/examples/bench_500k.rs` (`--release`): `HnswIndex` `N=5000, dim=64, ef_search=160` (`build=297 ms`, `nonempty=200/200`, `p50=0.128 ms`, **`p95=0.151 ms`**, `p99=0.175 ms`) + 500k compact filter (`RAM=1.91 MiB`, `matched=680`, **`scan=0.163 ms`**).
- **Pembaruan 2026-12-21 (native C++ `usearch v2.26.6` `mmap` 500k penuh + verifikasi live `S3ParquetRawWriter` R2):**
  - `crates/ml/ml-memory/src/usearch_index.rs` (`--features usearch`): `USearchIndex` (`F16`/`I8`), `add`, `save(.usearch)`, `view_mmap`, `search`, dan `search_filtered`; `cargo test -p ml-memory --features usearch` **3/3 passed**.
  - **Benchmark `--release --features usearch` (`N=500.000`, `dim=128`, Apple clang 17.0.0):**
    | Quant | Build (1 thread) | Save | File `.usearch` | `mmap_load` | `p50` (k=10) | **`p95` (k=10)** | `p99` (k=10) |
    | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
    | **`i8`** | `46.88 s` | `168 ms` | **`131.88 MiB`** | **`11.64 ms`** | `0.103 ms` | **`0.216 ms`** | `0.517 ms` |
    | **`f16`** | `96.08 s` | `260 ms` | **`192.91 MiB`** | **`11.53 ms`** | `0.173 ms` | **`0.260 ms`** | `0.526 ms` |
  - **Catatan `search_filtered`:** hasil uji filter tak ada match (`1171` di luar `1101..=1123`) membuktikan *exhaustive scan* (`~183 ms` jika 0 kandidat cocok); produksi wajib melakukan pre-check di array filter kompak RAM (`0.163 ms`) sebelum memanggil `filtered_search`.
  - **Verifikasi live `apps/crawler` `S3ParquetRawWriter` → Cloudflare R2 + PG `crawl_runs` (tanpa MongoDB):** `PARQUET_WRITTEN` (`rows=2`, `5578 B`, `codec=ZSTD`, `cols=18`), `MANIFEST_READBACK_OK` (`495 B`), `PG_CRAWL_RUNS_OK` (`status='FRESH'`, `pemicu='JADWAL'`, `schema_version='v1'`), lalu artefak uji dibersihkan. *(Catatan operasional: image container `garda-crawler` dan `apps/crawler/.venv` masih perlu di-sync/rebuild agar memuat `pyarrow>=18,<21` yang sudah tercantum di `pyproject.toml`.)*

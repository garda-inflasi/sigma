# 23 — `mlv2` Data Layer, Kontrak Crawler S3 Parquet & Medallion Pipeline

**Gelombang:** M1 (✅ Core Rust + Live R2 + Live PG/Redis — migrasi `000135` aktif; cutover writer `apps/crawler` menunggu fase cutover)
**Sumber Python:** `apps/ml/src/garda_ml/data/*`, `apps/ml/src/garda_ml/features/{silver_transformer,gold_builder,pandera_schemas}.py`, `apps/crawler/*`
**Referensi Kontrak:** [PIPELINE-DATA-ML.md §1–§3](../PIPELINE-DATA-ML.md), [28-arsitektur-ai-incremental-rag-tsfm.md](28-arsitektur-ai-incremental-rag-tsfm.md)
**Crate Rust:** `crates/ml/ml-data`, `crates/ml/ml-features`

---

## 1. Kontrak Penyimpanan Hasil Crawler (Best Practices, Tanpa MongoDB)

Hasil crawler **tidak pernah digabung atau dicampur** dengan data yang sudah di-training:

```text
s3://data-raw/                                   # Zona 1 — RAW (immutable, append-only, zstd)
├── sumber=PIHPS/dataset=harga_pangan_harian/dt=YYYY-MM-DD/run_id=<id>/part-000.parquet
├── sumber=BMKG/dataset=prakiraan_cuaca_adm4/dt=YYYY-MM-DD/run_id=<id>/part-000.parquet
├── sumber=BPS/dataset=inflasi_bulanan/dt=YYYY-MM-DD/run_id=<id>/part-000.parquet
├── sumber=SP2KP/...
├── sumber=BAPANAS/...
├── sumber=OPEN_METEO/...
└── _manifests/run_id=<id>.json                  # Checksum SHA-256, jumlah baris, schema_version, last_available_date
```

- **Parquet zstd** dipartisi ala Hive (`sumber=.../dataset=.../dt=YYYY-MM-DD/run_id=.../`) — *idempoten* saat crawl ulang, *predicate pushdown* cepat, dan *vintage* revisi sumber tetap tersimpan terpisah.
- **Metadata & freshness crawler → PostgreSQL (`crawl_runs`):**
  - Menyimpan `_id/run_id`, `crawler`, `sumber`, `dataset`, `crawl_date` (WIB), `mulai`, `selesai`, `status` (`FRESH`, `STALE_CARRIED_FORWARD`, `ERROR`), `jumlah_baru`, `jumlah_diteruskan`, `last_available_date`, `s3_prefix`, `schema_version`, `pesan`, `pemicu` (`JADWAL`, `MANUAL`, `BACKFILL`).
  - Memudahkan query `/v1/ml/freshness` dan monitoring di `apiv2` secara instan tanpa melakukan `LIST` S3.
- **Kompresi & ukuran file:** Target ukuran file ~16–128 MB per partisi saat *compaction* (hindari jutaan file Parquet kecil).

---

## 2. Pemisahan 4 Zona Data di `ml-data`

| Zona | Lokasi | Akses `mlv2` | Isi |
| --- | --- | --- | --- |
| **1. Raw** | `s3://data-raw/` (Parquet) + PG `crawl_runs` + input lapangan PG (`entri_harga`) | **Read-only** | Data mentah asli, *append-only*, tidak pernah dimodifikasi atau dicampur ke hasil training |
| **2. Delta / Fitur** | `s3://data-silver/` & `s3://data-gold/delta/batch_id=.../*.parquet` | Read/Write | Hanya baris baru setelah `last_trained_watermark` + Silver/Gold snapshot |
| **3. Trained & Memory** | `s3://ml-models/` (`state.safetensors`, `booster.txt`, `drift_ref.parquet`, `trained_ledger.parquet`, `memory/shards/`, `memory/index/ann_<ver>.usearch`, `manifests/active.json`) | Read/Write (atomic `ETag`) | State model lama, memori vektor 500k, ledger batch yang sudah dilatih, arsip rollback |
| **4. Hasil Akhir (Serving)** | **PostgreSQL** (hot window 30–90 hari + `JSONB` + partisi bulanan) + **Redis** (cache `epoch` & Pub/Sub SSE) + **S3 Parquet** (`s3://data-gold/serving/dt=YYYY-MM-DD/cycle_id=.../`) | Write atomik | Prediksi, XAI, sinyal inflasi, EWS, region clusters, macro indicators |

---

## 3. Aturan Baca & Tulis Wajib di `ml-data`

1. **Reader Raw S3 (`raw_reader.rs` — pengganti `unseen_reader.py`):**
   - Baca partisi Parquet sesuai `last_trained_watermark` (hanya file/run baru yang belum tercatat di `trained_ledger.parquet`).
   - **Aturan anti-bias & anti-leakage (tetap identik dengan kontrak lama):**
     - Saring `is_carried_forward = false` dan `nilai IS NOT NULL` untuk titik latih asli (dokumen carried-forward hanya untuk umur data & freshness).
     - Saring `sumber` (BMKG vs OPEN_METEO); kecualikan `jenis_data = 'PRAKIRAAN'` dari fitur historis.
     - Ambil `crawled_at` terbaru per `(kunci_seri, periode)` (vintage revisi terbaru).
     - Abaikan `crawl_runs` dengan `pemicu = 'BACKFILL'` saat menghitung kesegaran sumber.
     - Abaikan run berawalan `DILEWATI:` sesuai kontrak.
     - Khusus input `LAPANGAN`: baca langsung dari PostgreSQL (`status_validasi` `DIPUBLIKASI`/`DIVALIDASI`/`DIAJUKAN`; entri demo `HRG-Dnn` tidak pernah dipakai).
2. **Medallion Transformer (`silver_transformer.rs`, `gold_builder.rs`, `schemas.rs`):**
   - Bronze → Silver → Gold dalam **Arrow/Polars** → tulis Parquet zstd ke `s3://data-silver/` dan `s3://data-gold/delta/`.
   - Validator skema typed Rust menggantikan `pandera_schemas.py`.
3. **Lock Manager (`lock_manager.rs`):**
   - Gunakan **PostgreSQL advisory lock + tabel `ml_worker_locks`** (menggantikan koleksi MongoDB) dengan lease TTL, heartbeat, fencing token, dan release aman saat graceful shutdown.
4. **Atomic Serving Writer (`serving_writer.rs` — PG + Redis + S3 Arsip):**
   - `cycle_id` berformat `C{YYYYMMDD}T{HH}Z` (idempoten).
   - **Urutan commit atomik (3 langkah):**
     1. Tulis arsip permanen Parquet zstd ke `s3://data-gold/serving/dt=YYYY-MM-DD/cycle_id=.../` + update `manifests/active.json` (`ETag If-Match`).
     2. Dalam **satu transaksi PostgreSQL**: insert `ml_predictions`, `ml_xai_explanations` (`JSONB`), `ml_inflasi_signals`, `ml_ews_signals`, `ml_macro_indicators`, `region_clusters`, dan ubah status `ml_training_cycles` dari `BERJALAN` → `BERHASIL`/`SEBAGIAN`.
     3. Di **Redis**: naikkan `epoch`, perbarui snapshot cache `ml:latest:*`, dan publish event SSE ke channel `apiv2`.
   - **Hot window retention:** Job pemeliharaan worker mem-prune partisi PG > 90 hari; seluruh histori permanen tetap aman di S3 Parquet.
5. **Artifact & State Store (`artifact_store.rs`):**
   - Simpan/muat `state.safetensors`, `booster.txt`, `trained_ledger.parquet`, dan indeks `.usearch` via `object_store` (S3/MinIO + local NVMe cache `mmap`).
6. **Time Utils (`time_utils.rs`):**
   - Seluruh timestamp UTC; tanggal bisnis (`periode`, `last_available_date`) = tengah malam UTC dari tanggal kalender **WIB (`Asia/Jakarta`)**; `crawl_date`/`dt` = `YYYY-MM-DD` WIB.

---

## 4. Daftar Task

- [x] **23.1 — Kontrak Parquet Crawler & Tabel PG `crawl_runs` / `ml_worker_locks` / Serving**
  - [x] Migrasi SQL dibuat: `db/migrations/000135_mlv2_serving_and_locks.sql` (`crawl_runs`, `ml_worker_locks`, `ml_training_cycles`, `ml_xai_explanations`, `ml_inflasi_signals`, `ml_ews_signals`, `ml_macro_indicators` + grant `garda_aplikasi`, `Up`/`Down`).
  - [x] Writer `apps/crawler` Python `S3ParquetRawWriter` selesai (`apps/crawler/src/garda_crawler/storage/parquet_raw_writer.py`: Parquet zstd append-only ke `s3://data-raw/` + manifest SHA-256 + upsert PG `crawl_runs`, `pyarrow>=18,<21` ditambahkan, unit test `test_parquet_raw_writer.py` 2/2 lulus; cutover jadwal produksi live menyusul).
- [x] **23.2 — `time_utils.rs` & Validator Skema (`schemas.rs`)**
  - Helper WIB ↔ UTC identik Python + Arrow schemas & validator batch pengganti `pandera_schemas.py`.
- [x] **23.3 — `raw_reader.rs` (Parquet filter, watermark & anti-leakage)**
  - Implementasi filter `is_carried_forward`, `nilai`, `PRAKIRAAN`, `HRG-D*`, `DITOLAK`, vintage `crawled_at` terbaru, prioritas sumber `PIHPS→SP2KP→BAPANAS`, watermark, dan filter `crawl_runs` (`BACKFILL`/`DILEWATI:`).
- [x] **23.4 — `medallion.rs` (Hive paths + Parquet zstd encode/decode)**
  - Path builder 4 zona terpisah (`raw/`, `silver/`, `gold/delta/`, `gold/snapshots/`, `gold/serving/`, `models/`, `memory/`) + roundtrip Parquet zstd.
  - *(Transformasi bisnis fitur Bronze → Silver → Gold penuh diselesaikan di [24-mlv2-feature-engineering.md](24-mlv2-feature-engineering.md).)*
- [x] **23.5 — `lock_manager.rs` (PostgreSQL)**
  - `PostgresLockManager` (`ml_worker_locks` + monotonic fencing token + tombstone expiry on release) + `InMemoryLockManager`.
- [x] **23.6 — `serving_writer.rs` (S3 Arsip + PG Transaksi Atomik + Redis `epoch`/SSE)**
  - Urutan commit atomik 3 langkah (`archive_to_s3` CAS → `commit_to_postgres` 1 tx `BERJALAN`→`BERHASIL` → `notify_redis` `INCR ml:epoch` + cache + Pub/Sub SSE dengan graceful degradation) + `prune_hot_window`.
- [x] **23.7 — `artifact_store.rs` & `trained_ledger.parquet`**
  - `S3ObjectStore` (`object_store` AWS/R2/MinIO, SHA-256 verification, ETag CAS `put_manifest_cas`) + `InMemoryObjectStore` + `TrainedLedger` Parquet zstd roundtrip.
- [x] **23.8 — Test Unit & Live Cloudflare R2 + PG + Redis**
  - [x] 11 unit test `ml-data` + 1 live integration test `r2_roundtrip.rs` (Cloudflare R2 Parquet zstd + SHA-256 + ETag CAS create/conflict/update + cleanup).
  - [x] Uji integrasi live terhadap container `garda-postgres` & `garda-redis` lewat shadow run `mlv2 worker --once --seed-shadow --shadow-prefix _shadow/mlv2` (migrasi `000135`, `PostgresLockManager` monotonic fencing token `1 → 2`, rollback atomik bersih saat error `VARCHAR(64)`, `commit_to_postgres` 1 tx, `notify_redis` `ml:epoch = 1` + `ml:latest:cycle`).

---

## 5. Acceptance Criteria

- [x] Tidak ada driver/dependensi MongoDB di `ml-data` (`./scripts/check_ml_boundaries.sh` hijau).
- [x] Kontrak & encoder Parquet zstd 4 zona terisolasi siap pakai (terverifikasi live di Cloudflare R2).
- [x] Data mentah (`raw/`) terpisah total dari data delta (`gold/delta/`), state/memori terlatih (`models/`, `memory/`), dan hasil serving (`gold/serving/` + PG + Redis).
- [x] Promosi siklus baru memakai ETag CAS `active.json` + transaksi PG atomik (`BERJALAN` → `BERHASIL`) + Redis `epoch` (graceful degradation).

---

## 6. Progress Log (20 Des 2026)

- **Migrasi DB:** `db/migrations/000135_mlv2_serving_and_locks.sql` dibuat (7 tabel baru + indeks + grant `garda_aplikasi`, `Up`/`Down`).
- **Crate `crates/ml/ml-data`:**
  - `time_utils.rs`, `schemas.rs`, `raw_reader.rs`, `medallion.rs`, `ledger.rs`, `artifact_store.rs`, `lock_manager.rs`, `serving_writer.rs`.
  - Bug ditemukan & diperbaiki saat pengujian: `release()` pada `InMemoryLockManager` dan `PostgresLockManager` semula menghapus baris sehingga `fencing_token` bisa reset ke 1; kini memakai *expiry tombstone* agar `fencing_token` selalu strictly monotonic.
- **Verifikasi lulus:**
  - `cargo clippy --workspace --all-targets -- -D warnings` → **0 warning, 0 error**
  - `cargo test --workspace` (dengan `.env` R2 aktif) → **23/23 lulus**:
    - 11 unit `ml-data`
    - 1 live `r2_roundtrip.rs` (`cloudflare_r2_parquet_zstd_and_cas_roundtrip` — upload Parquet zstd, verifikasi SHA-256, ETag CAS conflict & update, cleanup) — **3.38s OK**
    - 6 unit `ml-domain`, 3 `ops_and_cli`, 2 `parity_harness`
  - `./scripts/check_ml_boundaries.sh` → **`mlv2 boundary checks: OK`**
- **Pembaruan 2026-12-21 (`apps/crawler` Parquet zstd + PG `crawl_runs`):**
  - Ditambahkan `apps/crawler/src/garda_crawler/storage/parquet_raw_writer.py` (`S3ParquetRawWriter`, `build_raw_parquet_key`, `build_manifest_key`, `record_crawl_run_pg` 17 kolom `crawl_runs` tanpa MongoDB) dan `pyarrow>=18,<21` di `apps/crawler/pyproject.toml`.
  - Unit test `apps/crawler/tests/unit/test_parquet_raw_writer.py`: **2/2 passed**.
- **Langkah berikutnya (M2):** [24-mlv2-feature-engineering.md](24-mlv2-feature-engineering.md).

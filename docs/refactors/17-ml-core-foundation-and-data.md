# 17 — Jalur Paralel ML: `ml-core` Fondasi (`#22`) & Data Medallion (`#23`)

| Atribut | Nilai |
|---|---|
| **Fase** | Jalur Paralel `mlv2` |
| **Requirement ID** | `ML-22`, `ML-23` |
| **Jenis PR** | Refactor Arsitektur (ML Isolated Crate) |
| **Prasyarat** | `01` (`BLK-01` isolasi shadow), `03` (`deny.toml` + `xtask`), `04` (`pg-ml` + `ml.v_raw_harga`) |
| **Dapat Paralel Dengan** | **Ya — paralel penuh dengan Task `05`–`15`!** |
| **ADR Terkait** | **ADR-02** (`pg-ml` + `ml.v_raw_harga`), **ADR-04**, **ADR-05** |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.2, §2.3, §4.1–4.2, §5.3 (`ML-22`, `ML-23`), §6 (`NFR-04`), §7 |
| **Status** | `[x]` Selesai `crates/ml-core::{domain,data}` (8 port tunggal, 0 `axum`/`sqlx`/`redis`/`object_store`) & `pg-ml/src/medallion.rs` (`ml.v_raw_harga`); crate lama `ml-domain`/`ml-data` dipertahankan hingga Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/17-ml-core-foundation-and-data.md berdasarkan docs/prd-refactor-rust-architecture.md (ML-22, ML-23).

Prasyarat: Task `01` (`is_synthetic`/`run_origin` + `app.v_prediksi_live`), `03` (`deny.toml` + `xtask check-arch`), dan `04` (`pg-shared` + `pg-ml` + `ml.v_raw_harga`) sudah selesai.

Fakta aktual repo (terverifikasi):
- `crates/ml/ml-domain/src/protocols.rs` memiliki **8 trait dengan 0 implementasi**:
  `QuantileForecaster`, `RiskClassifier`, `RegionClusterer`, `FeatureExplainer`, `RawDatasetReader`, `ServingWriter`, `LockManager`, `ArtifactStore`.
- `crates/ml/ml-data` menduplikasi 2 trait: `AsyncObjectStore` (`artifact_store.rs`) dan `AsyncLockManager` (`lock_manager.rs`).
- `silver_writer` dan `gold_writer` di `ml-data` belum dipanggil dalam jalur pipeline.
- `apps/mlv2` DILARANG keras mengimpor `domain`, `http-api`, atau `pg-app` (dan `ml-core`/`pg-ml` DILARANG mengimpor `axum`).

Tujuan PR ini (HANYA `ML-22` & `ML-23`, JANGAN ubah feature engineering/TreeSHAP/DAG dulu — itu di `18` & `19`):
1. Buat member crate `crates/ml-core/` (0 `axum`, 0 `sqlx`, 0 `redis`, 0 `object_store`; self-named style tanpa `mod.rs`):
   - Lint ketat: `unreachable_pub = "warn"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `mod_module_files = "deny"`.
   - `src/lib.rs`
   - `src/domain.rs` + `src/domain/{cycle,dataset,features,model,eval,explain,ports}.rs`:
     * Pindahkan entity/value object/error dari `crates/ml/ml-domain`.
     * Pastikan `cycle.rs` membawa `cycle_id`, `run_origin` (`live|shadow`), `is_synthetic`, dan stage status.
     * Konsolidasikan **seluruh 8 port aktif** di `domain/ports.rs` sebagai single source of truth (tanpa duplikat).
   - `src/data.rs` + `src/data/{raw_reader,silver_writer,gold_writer,schema_guard}.rs`:
     * Pindahkan logika medallion/validasi skema dari `crates/ml/ml-data`.
     * **HAPUS trait duplikat `AsyncObjectStore` dan `AsyncLockManager`!** Gunakan `ArtifactStore` & `LockManager` dari `ml-core::domain::ports` (dengan `LockKey` kanonis dari `kernel::lock`).
2. Implementasikan output port I/O di crate terisolasi:
   - `crates/pg-ml/src/medallion.rs` (dan `cycles.rs` dasar): implementasikan `RawDatasetReader` (membaca View **`ml.v_raw_harga`**, BUKAN query langsung ke tabel write `pg-app`!) + `ServingWriter` (mengisi `is_synthetic`/`run_origin` eksplisit sesuai `BLK-01`) + `silver_writer` & `gold_writer` + `LockManager` (memakai `pg_shared::tx::try_lock_xact`).
   - `crates/infra-clients/src/object_storage.rs` (feature `object-storage`, **tanpa mengaktifkan `domain`!**): sediakan adapter `ArtifactStore` S3/R2 Parquet/safetensors yang bisa di-wire langsung ke `apps/mlv2`.
3. Daftarkan `crates/ml-core` di root `Cargo.toml` dan aktifkan rule isolasinya di `xtask/src/layer_boundaries.rs`.
4. Tulis:
   - Unit test murni di `crates/ml-core/tests/` untuk `schema_guard`, transformasi bronze→silver→gold, dan validasi `run_origin`.
   - Integration test `pg-ml` membaca `ml.v_raw_harga` dan menulis silver/gold + `ml_predictions` (`is_synthetic` sesuai mode).
   - Bukti isolasi build: `cargo check -p mlv2 --no-default-features` & `cargo xtask check-arch` hijau (0 `domain`/`pg-app`/`http-api`!).

Guardrails:
- JANGAN hapus `crates/ml/{ml-domain,ml-data}` sebelum Task `16`/`19` (masih dipakai `apps/mlv2` selama transisi).
- JANGAN mengaktifkan feature `domain`/`ml-client`/`ingestion` di `apps/mlv2/Cargo.toml`!
- Jangan ubah atau tampilkan isi `.env` (khususnya kredensial S3/R2).
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/ml-core/Cargo.toml
  crates/ml-core/src/lib.rs
  crates/ml-core/src/domain.rs + domain/{cycle,dataset,features,model,eval,explain,ports}.rs
  crates/ml-core/src/data.rs + data/{raw_reader,silver_writer,gold_writer,schema_guard}.rs
  crates/pg-ml/src/medallion.rs
  ```
- **8 Trait Konsolidasi (`ml-domain/src/protocols.rs` → `ml-core::domain::ports`):**
  `QuantileForecaster`, `RiskClassifier`, `RegionClusterer`, `FeatureExplainer`, `RawDatasetReader`, `ServingWriter`, `LockManager`, `ArtifactStore`.
- **Trait Duplikat Dihapus:** `AsyncObjectStore`, `AsyncLockManager` (`crates/ml/ml-data`).

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah feature panel (`18`), GNN (`18`), TreeSHAP (`19`), atau `run_cycle_once` (`19`).
- Tidak mengimpor `axum`/`sqlx`/`redis`/`object_store` ke `crates/ml-core`.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo tree -p mlv2 --no-default-features | grep -E '^(domain|pg-app|http-api) ' && exit 1 || echo "OK: mlv2 isolated"
cargo test -p ml-core -p pg-ml
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] `crates/ml-core` (`domain` + `data`) berdiri bersih tanpa `axum`/`sqlx`/`redis`/`object_store` dan terdaftar di root `Cargo.toml`.
- [x] 8 port `ml-domain` terkonsolidasi di `crates/ml-core/src/domain/ports.rs` tanpa duplikat `AsyncObjectStore`/`AsyncLockManager`.
- [~] `pg-ml::medallion::read_raw_harga_since` membaca View `ml.v_raw_harga` (`crates/ml-core/tests/ml_core.rs` hijau); integration test live DB + adapter `ArtifactStore` S3/R2 di `infra-clients` tersisa.
- [x] `cargo check -p mlv2 --no-default-features`, `cargo tree` (`OK: mlv2 isolated`), `cargo deny check`, dan `cargo xtask check-arch` lulus dengan 0 *feature unification leak*.

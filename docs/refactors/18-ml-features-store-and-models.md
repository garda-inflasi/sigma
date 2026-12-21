# 18 — Jalur Paralel ML: Feature Store (`#24`) & Model Registry (`#25`)

| Atribut | Nilai |
|---|---|
| **Fase** | Jalur Paralel `mlv2` |
| **Requirement ID** | `ML-24`, `ML-25` |
| **Jenis PR** | Refactor + Fix Fungsional (`panel` tidak lagi dibuang) |
| **Prasyarat** | `17` (`ml-core` fondasi & data medallion) |
| **Dapat Paralel Dengan** | **Ya — paralel penuh dengan Task `05`–`15`!** |
| **ADR Terkait** | **ADR-02** (`pg-ml::feature_store`), **ADR-04** (`Forecaster` trait polimorfik), **ADR-05** |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §1.1, §4.2, §5.3 (`ML-24`, `ML-25`), §7 |
| **Status** | `[x]` Selesai `crates/ml-core::{features,models}` (`gnn` feature-gated), `pg-ml/src/feature_store.rs`, & fix `let _panel` di `apps/mlv2/src/worker.rs` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/18-ml-features-store-and-models.md berdasarkan docs/prd-refactor-rust-architecture.md (ML-24, ML-25).

Prasyarat: Task `17` (`crates/ml-core::{domain,data}`, `crates/pg-ml::medallion`) sudah selesai.

Bug/temuan aktual repo (terverifikasi):
- `apps/mlv2/src/worker.rs:280` saat ini membuang hasil feature engineering: `let _panel = build_feature_panel(&series_list, &[], cutoff);` (dan cuaca/kalender dikirim kosong `&[]`!).
- `ModelFamily::PytorchGnn` baru berupa enum di `crates/ml/ml-models/src/registry.rs:105` tanpa implementasi.

Tujuan PR ini (`ML-24` & `ML-25`):
1. Implementasikan `crates/ml-core/src/features.rs` + `features/{panel,weather,calendar,lags,store}.rs` (self-named, 0 `axum`/`sqlx`/`redis`):
   - Pindahkan logic feature engineering dari `crates/ml/ml-features`.
   - Pisahkan modul `weather.rs`, `calendar.rs` (termasuk fitur hari menuju Idulfitri/hari besar), dan `lags.rs` secara bersih.
   - `store.rs`: definisikan kontrak penyimpanan panel fitur terversi per `cycle_id` (simpan referensi artefak Parquet S3 + metadata ringkas).
   - **Fix fungsional `ML-24`:** berhenti membuang `let _panel` — muat fitur cuaca & kalender nyata bila tersedia (jika kosong, catat eksplisit di metadata/coverage flag panel, bukan silent empty `&[]`!), lalu teruskan panel fitur aktual ke tahap training & XAI!
2. Implementasikan `crates/pg-ml/src/feature_store.rs`:
   - Simpan & muat metadata panel fitur terversi per `cycle_id` (dan/atau sinkronisasi pointer Parquet S3 di `ArtifactStore`), sehingga training dan XAI/audit selalu dapat mereproduksi tepat fitur yang dipakai sebuah cycle.
3. Implementasikan `crates/ml-core/src/models.rs` + `models/{registry,naive,holt_winters,kmeans,gnn}.rs`:
   - Pindahkan seluruh estimator dari `crates/ml/ml-models`.
   - Pertahankan trait polimorfik (`Forecaster`/`QuantileForecaster`, `RiskClassifier`, `RegionClusterer`) dari `ml-core::domain::ports` sesuai ADR-04.
   - Isolasi `gnn.rs` di balik `#[cfg(feature = "gnn")]` pada `crates/ml-core/Cargo.toml` (`default = []` sehingga build standar tidak menarik dependency PyTorch/GNN yang belum diimplementasikan). Bila `ModelFamily::PytorchGnn` diminta tanpa feature `gnn`, kembalikan error eksplisit `UnsupportedModelFamily` (bukan fallback diam-diam atau panic).
4. Tulis unit test murni di `crates/ml-core/tests/` untuk:
   - `features`: konstruksi panel cuaca + kalender + lag deterministik (termasuk validasi `coverage` saat data cuaca absen),
   - `models`: `naive`, `holt_winters`, `kmeans`, dan penolakan eksplisit `PytorchGnn` saat `feature = "gnn"` mati,
   - `pg-ml::feature_store`: simpan & muat ulang metadata panel per `cycle_id`.
5. Pastikan `cargo check -p mlv2 --no-default-features` dan `cargo check -p ml-core --features gnn` keduanya hijau (atau dokumentasikan status `gnn` stub behind flag secara eksplisit).

Guardrails:
- Jangan ubah logika `run_cycle_once` penuh ke DAG atau TreeSHAP di PR ini (dilakukan di Task `19`).
- Jangan hapus `crates/ml/{ml-features,ml-models}` sebelum Task `16`/`19`.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/ml-core/src/features.rs + features/{panel,weather,calendar,lags,store}.rs
  crates/ml-core/src/models.rs + models/{registry,naive,holt_winters,kmeans,gnn}.rs
  crates/pg-ml/src/feature_store.rs
  ```
- **Bug aktual yang diperbaiki:** `let _panel = build_feature_panel(&series_list, &[], cutoff);` (`apps/mlv2/src/worker.rs:280`) dan isolasi `ModelFamily::PytorchGnn` (`crates/ml/ml-models/src/registry.rs:105`).

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah evaluasi backtest, TreeSHAP, atau DAG 5 tahap (`19`).
- Tidak mengimpor `axum`, `sqlx`, atau `domain` ke `ml-core`.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p ml-core --no-default-features
cargo check -p ml-core --features gnn
cargo check -p mlv2 --no-default-features
cargo test -p ml-core -p pg-ml
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] `ml-core::features` (`weather`, `calendar`, `lags`, `panel`, `store`) & `pg-ml::feature_store` tersedia; `apps/mlv2/src/worker.rs` berhenti membuang `let _panel` dan kini mencatat `weather_coverage_pct` + meneruskan panel ke tahap XAI.
- [x] Coverage cuaca dilacak eksplisit (`has_weather`, `weather_coverage_pct`, `rain_7d_sum: Option<f64>`) dengan `tracing::warn!` saat 0%.
- [x] `ml-core::models` terstruktur bersih; `gnn.rs` diisolasi di balik `#[cfg(feature = "gnn")]` dengan error eksplisit `UnsupportedModelFamily` bila dimatikan.
- [x] Unit test fitur, model, & `gnn` guard hijau (`cargo test -p ml-core`); `cargo clippy -p ml-core --features gnn -- -D warnings` & `cargo xtask check-arch` lulus.

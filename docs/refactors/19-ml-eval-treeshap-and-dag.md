# 19 — Jalur Paralel ML: Evaluasi, TreeSHAP (`#26`), DAG 5 Tahap (`#27`) & Optional (`#28`)

| Atribut | Nilai |
|---|---|
| **Fase** | Jalur Paralel `mlv2` |
| **Requirement ID** | `ML-26`, `ML-27`, `ML-28` |
| **Jenis PR** | Refactor + Fix Fungsional (TreeSHAP & DAG Checkpoint) |
| **Prasyarat** | `18` (`ml-core::{features,models}`, `pg-ml::feature_store`) |
| **Dapat Paralel Dengan** | **Ya — paralel penuh dengan Task `05`–`15`!** *(dibutuhkan sebelum hapus `crates/ml/*` di `16`)* |
| **ADR Terkait** | **ADR-01** (`ml-http` → `apps/mlv2/src/http/`), **ADR-02** (`pg-ml::cycles`), **ADR-04**, **ADR-05** |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §1.1, §4.1–4.2, §5.3 (`ML-26`–`ML-28`), §6 (`NFR-04`, `NFR-06`), §7 |
| **Status** | `[~]` Selesai `crates/ml-core::{eval,post,pipeline,optional}` (TreeSHAP, non-silent attribution, DAG 5 tahap, `incremental`/`rag`/`tsfm`), `pg-ml/src/cycles.rs`, & fix hardcode `0.0` di `apps/mlv2/src/worker.rs`; pemindahan `ml-http` crate lama menunggu Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/19-ml-eval-treeshap-and-dag.md berdasarkan docs/prd-refactor-rust-architecture.md (ML-26, ML-27, ML-28).

Prasyarat: Task `18` (`ml-core::{features,models}`, `pg-ml::feature_store`) sudah selesai.

Bug & monolith aktual repo (terverifikasi):
- `apps/mlv2/src/worker.rs:452-454` meng-hardcode atribusi cuaca/kalender `0.0` (`cuaca_hujan_7`/`kal_hari_ke_idulfitri`) dan tidak memanggil `crates/ml/ml-post/src/tree_shap.rs` yang sudah ada.
- `apps/mlv2/src/worker.rs:171` (`run_cycle_once`) adalah monolith besar tanpa checkpoint per tahap DAG.
- `crates/ml/ml-http` saat ini berupa crate terpisah — harus pindah ke `apps/mlv2/src/http/` agar `ml-core` tetap 0 `axum`.
- `ml-incremental`, `ml-memory` (`usearch` + `search_with_prefilter`), dan `ml-tsfm` harus diisolasi via Cargo feature flags.

Tujuan PR ini:
1. `crates/ml-core/src/eval.rs` + `eval/{backtest,metrics,promotion_gate}.rs`:
   - Pindahkan logika backtesting, metrik, dan promotion gate dari `crates/ml/ml-eval`.
2. `crates/ml-core/src/post.rs` + `post/{treeshap,attribution,ews_signals}.rs`:
   - Pindahkan `tree_shap.rs` dari `crates/ml/ml-post` dan **AKTIFKAN dalam jalur pipeline nyata!**
   - **Fix fungsional `ML-26`:** hapus hardcode `0.0` pada `cuaca_hujan_7` & `kal_hari_ke_idulfitri` (`worker.rs:452-454`). Gunakan atribusi TreeSHAP nyata dari panel fitur `ML-24`; bila fitur tertentu tidak tersedia di panel, kembalikan `Option::None` atau `Result::Err` eksplisit + structured `tracing::warn!` (TIDAK BOLEH silent `0.0`!).
3. `crates/ml-core/src/pipeline.rs` + `pipeline/{orchestrator,checkpoint,artifacts,stages}.rs` + `stages/{ingest,features,train,eval,post}.rs`:
   - Pecah monolith `run_cycle_once` (`apps/mlv2/src/worker.rs:171`) menjadi **DAG 5 tahap**: `ingest → features → train → eval → post`.
   - Setiap tahap wajib mencatat `checkpoint` (`status`, `duration_ms`, `row_count`, `artifact_ref`) per `cycle_id` (`NFR-06`) lewat port ke `crates/pg-ml/src/cycles.rs` — sehingga pipeline mendukung audit performa, resume/observability, dan isolasi error per tahap!
4. `crates/ml-core/src/optional.rs` + `optional/{incremental,memory,tsfm}.rs`:
   - Pindahkan `ml-incremental`, `ml-memory` (termasuk `USearchIndex::search_with_prefilter` yang sudah lulus uji!), dan `ml-tsfm` ke balik Cargo feature flags eksplisit (`incremental`, `rag`, `tsfm`) di `crates/ml-core/Cargo.toml` (`default = []`).
5. Pindahkan `crates/ml/ml-http` ke dalam `apps/mlv2/src/http.rs` + `http/{routes,dto,handlers,error}.rs` (self-named, tanpa `mod.rs`):
   - Pastikan `apps/mlv2/src/{lib,main,config,state,runner,http}.rs` merakit `MlState` (DAG stages + HTTP serving state + `ArtifactStore` S3/R2 + `pg-ml`).
   - Pertahankan flag `--mode=live|shadow` (`BLK-01`), endpoint serving & control plane (`:8000`/`:8092`), serta **0 dependency ke `domain`, `pg-app`, atau `http-api`!**
6. Tulis unit & integration test:
   - Unit test efisiensi axiom TreeSHAP + bukti atribusi cuaca/kalender bukan silent `0.0` (menguji kasus fitur ada & kasus fitur absen),
   - Unit test DAG 5 tahap (`ingest → features → train → eval → post`) dengan in-memory stub + verifikasi checkpoint direkam untuk setiap tahap dan error tahap `train` tidak menimpa status `post`,
   - Wiring test `MlState` di `apps/mlv2/tests/`,
   - Uji build isolasi fitur: `default`, `--features incremental`, `--features rag`, `--features tsfm`, dan `--no-default-features`.

Guardrails:
- JANGAN aktifkan `incremental`, `rag`, `tsfm`, atau `gnn` pada `default` features `ml-core`.
- JANGAN hapus `crates/ml/*` lama sebelum Task `16` (kecuali diputuskan satu PR finalisasi terkoordinasi).
- Pastikan `ml-core` tetap 0 `axum`, 0 `sqlx`, 0 `redis`, 0 `object_store`.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/ml-core/src/eval.rs + eval/{backtest,metrics,promotion_gate}.rs
  crates/ml-core/src/post.rs + post/{treeshap,attribution,ews_signals}.rs
  crates/ml-core/src/pipeline.rs + pipeline/{orchestrator,checkpoint,artifacts,stages}.rs
    + pipeline/stages/{ingest,features,train,eval,post}.rs
  crates/ml-core/src/optional.rs + optional/{incremental,memory,tsfm}.rs
  crates/pg-ml/src/cycles.rs
  apps/mlv2/src/{lib,main,config,state,runner,http}.rs + http/{routes,dto,handlers,error}.rs
  ```
- **Bug aktual yang diperbaiki:** hardcode `0.0` `cuaca_hujan_7`/`kal_hari_ke_idulfitri` (`apps/mlv2/src/worker.rs:452-454`), TreeSHAP tak terpakai, monolith `run_cycle_once` (`apps/mlv2/src/worker.rs:171`).

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah `apps/apiv2` atau `apps/worker` (integrasi HTTP `apiv2 → mlv2` sudah dikerjakan di `07`/`08`/`13`).
- Tidak mengimpor `domain`/`pg-app`/`http-api` ke `apps/mlv2`.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p ml-core --no-default-features
cargo check -p ml-core --features incremental
cargo check -p ml-core --features rag
cargo check -p ml-core --features tsfm
cargo check -p mlv2 --no-default-features
cargo tree -p mlv2 --no-default-features | grep -E '^(domain|pg-app|http-api) ' && exit 1 || echo "OK: mlv2 isolated"
cargo test -p ml-core -p pg-ml -p mlv2
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] Hardcode silent `0.0` untuk `cuaca_hujan_7` & `kal_hari_ke_idulfitri` di `apps/mlv2/src/worker.rs` dihapus (diambil dari `panel`, `cuaca_hujan_7` hanya ditambahkan bila observasi tersedia); `ml-core::post::{treeshap,attribution}` menolak silent `0.0` via `missing_features` + `tracing::warn!`.
- [x] DAG 5 tahap (`ingest → features → train → eval → post`) + `StageCheckpoint` (`status`, `duration_ms`, `row_count`, `artifact_ref`) + isolasi error `train` → `eval`/`post` `Skipped` tersedia di `crates/ml-core/src/pipeline/` & `crates/pg-ml/src/cycles.rs`.
- [~] `crates/ml-core` 0 `axum`/`sqlx`/`redis`; pemindahan crate `crates/ml/ml-http` ke `apps/mlv2/src/http/` ditahan sampai finalisasi Task `16` agar binary `mlv2` eksisting tetap kompatibel.
- [x] `incremental`, `rag`, dan `tsfm` terisolasi bersih di balik Cargo feature flags (`default = []`).
- [x] Seluruh build matrix feature flags (`default`, `gnn`, `incremental`, `rag`, `tsfm`) & `cargo xtask check-arch` lulus.

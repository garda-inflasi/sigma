# Prompt Tasks Refactoring Rust Platform (`docs/refactors/`)

Kumpulan prompt task siap eksekusi yang diturunkan langsung dari [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) untuk merefactor **`apps/apiv2` + `apps/worker` + `apps/mlv2`** dari `46` member crate unik (`53` baris di `Cargo.toml` karena 7 duplikasi) menuju **Modular Monolith 12 Member Crate (Bounded Contexts + CQRS-lite + Staged ML Pipeline + Isolated `pg-app`/`pg-ml`)**.

> **Prinsip utama:** Setiap file adalah **satu prompt PR terfokus** yang memisahkan **PR refactor struktur/crate** dari **PR perubahan logika/fitur baru** (contoh: `07` vs `08`, `12` vs `13`) agar diff kecil, review mudah, dan rollback aman.

---

## Cara Menggunakan

1. Pastikan keputusan pada **4 Open ADR** di [PRD Bagian 3](../prd-refactor-rust-architecture.md#3-architecture-decisions-adr) sudah dikonfirmasi sebelum menjalankan task terkait:
   - **ADR-01** *(sebelum `04`/`05`)*: 12 crate default (`http-core` di `http-api/src/core/`, `http-admin` di balik `feature = "admin"`, `security`+`sso-oidc`+`routing-valhalla`+`llm-claude`+`webpush` di `infra-clients`) vs crate ke-13 `http-core` bila `apps/admin` dipisah atau `mlv2` butuh berbagi `ProblemCode`/`ApiOk<T>`.
   - **ADR-06** *(sebelum `02`/`04`)*: `LockKey { namespace: i32, id: i32 }` kanonis Go↔Rust + apakah produksi memakai PgBouncer (*transaction pooling* melarang session lock di `migrate`).
   - **ADR-07** *(sebelum `01`)*: Isolasi `--seed-shadow` memakai **Opsi A** (`is_synthetic` + `run_origin` + View `app.v_prediksi_live`) vs **Opsi B** (skema terpisah `ml_shadow`).
   - **ADR-08** *(sebelum `05`)*: `apps/worker` tetap binary/container standalone + pemecahan `ml_enrich.rs` ke `http-api/core/response.rs`, `domain::read_models::prediksi`, dan `infra-clients::ml_client`.
2. Buka satu file task, salin blok **"Prompt Eksekusi (Siap Salin)"**, lalu jalankan satu task per PR/branch.
3. Jangan lanjut ke task yang prasyaratnya belum selesai dan hijau seluruh **Verification Gates**.
4. Jangan ubah atau cetak isi `.env` pada task mana pun.

---

## Peta Ketergantungan Antar Fase

```mermaid
flowchart LR
    T01["01 BLK-01<br/>Seed-Shadow"] --> T17["17 ML-22/23<br/>ml-core Data"]
    T02["02 BLK-02<br/>LockKey/Pool"] --> T04["04 FND-01/02<br/>kernel & pg-*"]
    T03["03 BLK-03<br/>deny & xtask"] --> T04
    T03 --> T17

    T04 --> T05["05 FND-03..05<br/>infra-clients & AppState"]
    T04 --> T17
    T05 --> T06["06 CTX-06/07<br/>Golden Slice Harga"]
    T04 --> T12["12 RM-01..05<br/>Read Models CQRS"]
    T05 --> T12

    T06 --> T07["07 CTX-17/18<br/>Refactor Siklus"]
    T07 --> T08["08 CTX-17/18<br/>Fix State Machine"]
    T06 --> T09["09 CTX-10/21<br/>Refactor EWS"]
    T06 --> T10["10 CTX-14/15<br/>Intervensi & Brief"]
    T06 --> T11["11 CTX-05<br/>Wire Ingestion"]
    T12 --> T13["13 RM-03<br/>Fix Prediksi Latih"]
    T06 --> T14["14 CTX-04/13<br/>Master & Cold Storage"]
    T06 --> T15["15 CTX-01..03,19,20<br/>IAM, RBAC & Audit"]

    T08 --> T16["16 Decommission<br/>Legacy Files & Crates"]
    T09 --> T16
    T10 --> T16
    T11 --> T16
    T13 --> T16
    T14 --> T16
    T15 --> T16

    T17 --> T18["18 ML-24/25<br/>Features & Models"]
    T18 --> T19["19 ML-26..28<br/>TreeSHAP & DAG"]
```

---

## Indeks Lengkap 19 Task

| # | Berkas Prompt | Fase | Req ID | Jenis PR | Prasyarat | Paralel? | Fokus Utama |
|---|---|---|---|---|---|---|---|
| 01 | [01-blocker-seed-shadow-isolation.md](01-blocker-seed-shadow-isolation.md) | 0 | `BLK-01` | Blocker / Fix | — | Ya | Flag `--mode=live|shadow`, isolasi sintetis (`is_synthetic`/`ml_shadow`), `app.v_prediksi_live`, `cleanup-synthetic --dry-run` |
| 02 | [02-blocker-lockkey-owner-pool.md](02-blocker-lockkey-owner-pool.md) | 0 | `BLK-02` | Blocker / Fix | — | Ya | `LockKey` kanonis Go↔Rust, `pg_try_advisory_xact_lock`, `JOB_*_OWNER`, budget `max_connections ≤ 80%` |
| 03 | [03-blocker-deny-and-xtask.md](03-blocker-deny-and-xtask.md) | 0 | `BLK-03` | Blocker / Infra | — | Ya | Hapus 7 duplikat `Cargo.toml`, `rust-toolchain.toml`, `deny.toml`, `xtask check-arch` (`cargo metadata`), `mod_module_files = "deny"` |
| 04 | [04-fnd-kernel-and-pg-split.md](04-fnd-kernel-and-pg-split.md) | 1 | `FND-01`, `FND-02` | Refactor | `02`, `03` | Tidak | Rampingkan `crates/kernel`, pecah `postgres-primary` → `pg-shared` + `pg-app` + `pg-ml`, single migrations & DB Views |
| 05 | [05-fnd-infra-clients-and-appstate.md](05-fnd-infra-clients-and-appstate.md) | 1 | `FND-03`, `FND-04`, `FND-05` | Refactor | `04` | Tidak | `infra-clients` feature-gated (`default = []`), `http-api/src/core/`, pecah `ml_enrich.rs`, `AppState`/`WorkerState` `FromRef`, `#[deprecated]` `G1LiveDeps` |
| 06 | [06-golden-slice-harga-lapangan.md](06-golden-slice-harga-lapangan.md) | 1 | `CTX-06`, `CTX-07` | Refactor (Golden Slice) | `05` | Tidak | `domain::harga` (SoD 3 peran + `DITOLAK`), batch `ANY($1)`, hapus enum duplikat `PhotoStorage`, `#![deny(deprecated)]` |
| 07 | [07-refactor-siklus-ml-integrasi.md](07-refactor-siklus-ml-integrasi.md) | 2 | `CTX-17`, `CTX-18` | Refactor | `06` | Ya | Pindah `siklus` & `ml_api` write-side ke `domain::siklus` + `pg-app/repos/siklus.rs` + `MlTriggerPort` (tanpa ubah perilaku) |
| 08 | [08-fix-siklus-single-statemachine.md](08-fix-siklus-single-statemachine.md) | 2 | `CTX-17`, `CTX-18` | **Fix Fungsional** | `07` | Tidak | Satukan 3 aturan siklus divergen menjadi 1 state machine (`aturan_siklus` + `INFLASI_MTM`), job `ml_sync`/`prediksi` nyata |
| 09 | [09-refactor-ews-and-evaluator.md](09-refactor-ews-and-evaluator.md) | 2 | `CTX-10`, `CTX-21` | Refactor + Catatan Fix | `06` | Ya | `domain::ews`, `pg-app/repos/ews.rs`, `worker/jobs/ews.rs`, evaluator pindah dari `worker_ops` (catatan PR terpisah aturan baru) |
| 10 | [10-refactor-intervensi-policy-brief.md](10-refactor-intervensi-policy-brief.md) | 2 | `CTX-14`, `CTX-15` | Refactor | `06` | Ya | `domain::intervensi`, SoD + `BriefGenerator` via `infra-clients[claude]` di luar transaksi DB, `intervensi.spec.ts` |
| 11 | [11-wire-ingestion-connectors.md](11-wire-ingestion-connectors.md) | 2 | `CTX-05` | Refactor + Wire Fungsional | `06` | Ya | Hapus trait duplikat `Fetcher` & stub `"menunggu konektor"`, wire `infra-clients[ingestion]` ke `apps/worker` & `apps/apiv2` |
| 12 | [12-read-models-cqrs-lite.md](12-read-models-cqrs-lite.md) | 3 | `RM-01`..`RM-05` | Refactor | `04`, `05` | Ya | `domain::read_models` + `pg-app/queries/{dashboard,eksekutif,prediksi,spasial,kpi}.rs`, baca `app.v_prediksi_live` |
| 13 | [13-fix-prediksi-latih-registry.md](13-fix-prediksi-latih-registry.md) | 3 | `RM-03` | **Fix Fungsional** | `12` | Tidak | `POST /v1/prediksi/latih` persist baris `KANDIDAT` `model_registry`, hijaukan `prediksi-kpi.spec.ts` |
| 14 | [14-refactor-master-and-cold-storage.md](14-refactor-master-and-cold-storage.md) | 3 | `CTX-04`, `CTX-13` | Refactor | `06` | Ya | Pisah `master` dari IAM, hapus fallback `secondary: None` & `if let Ok`, parity `master` & `cold-storage` |
| 15 | [15-refactor-iam-auth-rbac-audit.md](15-refactor-iam-auth-rbac-audit.md) | 3 | `CTX-01`..`CTX-03`, `CTX-19`, `CTX-20` | Refactor + Fix UI RBAC | `06` | Tidak | `domain::iam` (migrasi terakhir), atomic dual-actor `audit_tx`, `CakupanPeran` fail-closed, `rbac.spec.ts` #8–#10 |
| 16 | [16-decommission-legacy-files-crates.md](16-decommission-legacy-files-crates.md) | 4 | Semua | Decommission | `08`..`15` | Tidak | Hapus `G1LiveDeps`, `ops_*.rs`, `g1.rs`, `scripts/check_*.sh`, crate lama, verifikasi 2× Playwright E2E + `SQLX_OFFLINE` |
| 17 | [17-ml-core-foundation-and-data.md](17-ml-core-foundation-and-data.md) | ML | `ML-22`, `ML-23` | Refactor | `01`, `03`, `04` | **Paralel** | `crates/ml-core::{domain,data}` + `crates/pg-ml::medallion`, hapus trait duplikat `ml-data`, sambung `ml.v_raw_harga` |
| 18 | [18-ml-features-store-and-models.md](18-ml-features-store-and-models.md) | ML | `ML-24`, `ML-25` | Refactor + Fix Fungsional | `17` | **Paralel** | Persist panel fitur (`ml-core::features` + `pg-ml::feature_store`), berhenti buang `let _panel`, `gnn` feature-gated |
| 19 | [19-ml-eval-treeshap-and-dag.md](19-ml-eval-treeshap-and-dag.md) | ML | `ML-26`..`ML-28` | Refactor + Fix Fungsional | `18` | **Paralel** | Aktifkan `tree_shap` (tanpa hardcode `0.0`), DAG 5 tahap + checkpoint `pg-ml/cycles.rs`, `ml-http` → `apps/mlv2/src/http/`, isolasi `incremental`/`rag`/`tsfm` |

---

## Ringkasan Aturan Arsitektur Wajib

### Matriks Isolasi Dependency (Dicek `cargo xtask check-arch`)

| Crate / Binary | Boleh Mengimpor | Dilarang |
|---|---|---|
| `kernel` | — | `axum`, `sqlx`, `redis`, `object_store`, `mongodb`, `pgvector` |
| `domain`, `ml-core` | `kernel` | `axum`, `sqlx`, `redis`, `object_store`, `mongodb`, `pgvector` |
| `http-api` | `kernel`, `domain` | `sqlx`, `redis`, `pg-app`, `pg-ml` |
| `pg-app` | `kernel`, `domain`, `pg-shared` | `axum`, `ml-core`, `pg-ml` |
| `pg-ml` | `kernel`, `ml-core`, `pg-shared` | `axum`, `domain`, `pg-app` |
| `apps/mlv2` | `kernel`, `ml-core`, `pg-shared`, `pg-ml`, `infra-clients[object-storage]` | `domain`, `http-api`, `pg-app` |
| `apps/worker` | `kernel`, `domain`, `pg-shared`, `pg-app`, `infra-clients[valkey,ml-client,ingestion,object-storage]` | `http-api`, `ml-core`, `pg-ml` |
| `apps/apiv2` | `kernel`, `domain`, `http-api`, `pg-shared`, `pg-app`, `infra-clients[...]` | `ml-core`, `pg-ml` |

### Konvensi Kode Wajib
- **Self-named module style (tanpa `mod.rs`):** pakai `foo.rs` + `foo/bar.rs`; `mod_module_files = "deny"`.
- **Feature gating `crates/infra-clients`:** `default = []`; `domain` bertipe `optional = true`, hanya aktif lewat `ml-client` & `ingestion`.
- **No `unwrap`/`expect` di kode produksi** pada crate baru (`unwrap_used = "deny"`, `expect_used = "deny"`, `unsafe_code = "forbid"`).
- **DI compile-time:** route termigrasi wajib memakai `State<S>` + `FromRef` dan `#![deny(deprecated)]` (nol `Extension<G1LiveDeps>`).
- **Zero legacy storage:** tidak ada `mongodb`, `pgvector`, atau `lance` di graf dependensi.

### Perintah Verification Gates Standar
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo check -p mlv2 --no-default-features    # Wajib: 0 feature unification leak ke domain/pg-app
cargo test --workspace
cargo deny check
cargo xtask check-arch                       # Validasi Matriks Isolasi via JSON cargo metadata
cargo sqlx prepare --workspace --check       # Wajib setelah .sqlx / SQLX_OFFLINE aktif
```

### Definition of Done (5 Poin Standar per Modul)
1. Seluruh output port aktif modul terimplementasi & ter-wire di `AppState` / `WorkerState` / `MlState`.
2. Tidak ada lagi `G1LiveDeps` / `AdminLiveDeps` di route modul & `#![deny(deprecated)]` aktif.
3. Unit test domain modul hijau tanpa DB/Redis/Axum.
4. Parity test Go ↔ Rust lulus untuk route modul yang aktif di Caddy.
5. Kode SQL batch lama milik modul sudah dihapus & `cargo xtask check-arch` lulus.

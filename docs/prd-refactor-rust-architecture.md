# PRD Arsitektur & Refactoring: Garda Inflasi Rust Platform (`apiv2` + `mlv2`)

| Atribut | Nilai |
|---|---|
| **Judul** | Refactoring `apps/apiv2` + `apps/worker` + `apps/mlv2` menuju Modular Monolith **12 Member Crate** |
| **Status** | Ready for Task Breakdown (`docs/tasks/XX-*.md`) — **Perlu Konfirmasi 4 Open ADR** |
| **Tanggal** | 2026-12-21 |
| **Baseline** | `46` member crate unik (`53` baris di root `Cargo.toml` akibat 7 duplikasi), `rustc 1.100.1`, `edition = "2024"`, `rust-version = "1.90"`, `cargo-deny 0.22.3` |
| **Stack Runtime Akhir** | PostgreSQL + Redis/Valkey + S3/R2 Parquet *(0 MongoDB, 0 `pgvector`, 0 Lance)* |
| **Lokasi Dokumen** | `docs/prd-refactor-rust-architecture.md` *(mengikuti konvensi `docs/arch`, `docs/tasks-rust`, `docs/tasksml-rust`)* |

---

## 1. Ringkasan Eksekutif & Non-Goals

### 1.1 Masalah Utama Hari Ini (Terverifikasi dari Repo)
1. **Fragmentasi crate berlebihan & duplikasi workspace:** Root `Cargo.toml` memiliki **46 member crate unik** (bahkan 7 crate ditulis ganda), menciptakan *boilerplate* manifest dan compile graph berat tanpa batas enkapsulasi aktual.
2. **Port hexagonal mati (*trait ceremony*):** Dari **32 trait** di `crates/contexts/*`, **31 trait memiliki 0 implementasi di luar `contexts/*`**. Dua struct/enum konkret (`PhotoStorage` di `http-api/src/lapangan.rs` dan `MlServiceClient` di `http-api/src/ml_client.rs`) hanya kebetulan bernama sama dengan trait-nya. Di `mlv2`, **8/8 trait** di `crates/ml/ml-domain/src/protocols.rs` memiliki **0 implementasi**.
3. **Bypass DI lewat `G1LiveDeps` / `AdminLiveDeps`:** Route `http-api` menyuntik `Extension<G1LiveDeps>` berisi 23 field `Option<Arc<...>>` (`crates/adapters/http-api/src/live.rs`), sehingga dependency wajib tidak terverifikasi saat kompilasi dan mengembalikan `503` saat lupa di-wire.
4. **Monolith SQL `postgres-primary` (11.336 baris) & risiko god-adapter:** Seluruh query web, worker, auth, IAM, dan medallion berada di 12 file batch (`g1.rs`, `ops_05_10.rs`, `ops_11_16.rs`, `ops_17_21.rs`, `ops_secondary.rs`, `ops_ingestion_medallion.rs`, `auth_ops.rs`, `iam_master_ops.rs`, `worker_ops.rs`, `audit_tx.rs`, `domain.rs`, `lib.rs`).
5. **Divergensi aturan bisnis & job *stub*:**
   - **Siklus (#17)** memiliki 3 implementasi aturan berbeda (`contexts/siklus`, `worker_ops.rs`, `ops_17_21.rs`).
   - **Ingestion (#05):** `crates/adapters/ingestion-connectors` hanya ada di `[dev-dependencies]` `apps/apiv2/Cargo.toml` (tidak di-wire ke binary mana pun); `ops_05_10.rs:295` menulis catatan `"menunggu konektor ingestion-connectors"`.
   - **Job `ml` & `prediksi`:** hanya membaca jumlah baris/timestamp terbaru tanpa eksekusi pipeline/freshness gate nyata.
6. **Blocker produksi aktif:**
   - `docker/compose.yaml:326` menjalankan `ml-worker` dengan `--seed-shadow --shadow-prefix _shadow/mlv2`, menulis langsung ke `ml_training_cycles` & `ml_predictions` tanpa penanda `is_synthetic`/`run_origin`.
   - Advisory lock Go (`hashtextextended("garda.job." + name, 0)`) **tidak sama** dengan Rust (`SHA-256("garda-worker-lock-v1:" + name)`), sehingga Go worker & Rust worker bisa *double-run*. Selain itu `migrate` & `dashboard_refresh` memakai session lock (`pg_try_advisory_lock`).
   - Potensi total `max_connections` koeksistensi **224 > 100** (`SHOW max_connections;` = `100`, Go `api` `100`, Go `worker` `100`, Rust `apiv2` `10`, `worker-rs` `10`, `mlv2` `4`, tanpa PgBouncer).
   - Pipeline `apps/mlv2/src/worker.rs` membuang panel fitur (`let _panel = ...`), meng-hardcode nilai cuaca/kalender `0.0` pada XAI, dan tidak memanggil `ml-post/src/tree_shap.rs`.

### 1.2 Non-Goals (Di Luar Lingkup Refactor Ini)
- Mengubah kontrak API publik (`/v1/*`, `/api/v1/*`, shape JSON, status code, RBAC permission, `PERMISSIONS_CHANGED`) selama masa transisi.
- Menghapus aplikasi Go (`apps/api`), Python (`apps/crawler`, `apps/ml`), atau Next.js (`apps/web`) sebelum parity & cutover tuntas.
- Mengganti PostgreSQL/Redis/S3 dengan engine baru atau menambahkan kembali MongoDB/`pgvector`/Lance.
- Menulis file task `docs/tasks/*.md` pada tahap ini (hanya merancang matriksnya di Bagian 7).

---

## 2. Temuan Baseline Repo (Hasil Tahap 0)

### 2.1 Toolchain, Workspace & Governance
- **Compiler aktif:** `rustc 1.100.1` / `cargo 1.100.1` (`Cargo.toml` menetapkan `edition = "2024"`, `rust-version = "1.90"`).
- **File belum ada:** `rust-toolchain.toml`, `deny.toml`, folder `.sqlx/` (`SQLX_OFFLINE` belum aktif).
- **Tool terinstal:** `cargo-deny 0.22.3` tersedia di lokal.
- **Lints workspace saat ini:** `unsafe_code = "forbid"`, `missing_debug_implementations = "warn"`, `clippy::all = "warn"` *(belum ada `mod_module_files = "deny"`, `unwrap_used`, `expect_used`, `unreachable_pub`, `pedantic`)*.
- **Bug manifest nyata:** Root `Cargo.toml` baris 17–30 menduplikasi 7 member (`spasial`, `cold-storage`, `intervensi`, `policy-brief`, `kpi`, `siklus`, `ml-api`). Jumlah baris tertulis = `53`, unik = **`46`**.
- **Boundary scripts existing:**
  - `scripts/check_apiv2_boundaries.sh`: memakai `cargo tree -e normal --prefix none | grep` untuk cek `kernel`/`contexts/*`/`runtime`, `http-api ↔ http-admin`, dan larangan `mongodb`/`pgvector`. **Celah:** tidak mengecek isolasi `mlv2 → domain/pg-app/http-api`, `pg-app ↔ pg-ml`, atau `worker → http-api`, serta berbasis *string grep* (rentan false negative bila format berubah).
  - `scripts/check_ml_boundaries.sh`: cek `ml-domain` dan `Cargo.lock` terhadap `mongodb`/`pgvector`. **Celah:** tidak memverifikasi graf transitif `apps/mlv2` terhadap `domain`/`pg-app`/`http-api`.
- **Migrasi SQL:** terpusat di `db/migrations/` (goose), dijalankan init container `garda-migrate` (`./migrate up` di `docker/compose.yaml:63-66`). Tabel serving ML terbaru ada di `db/migrations/000135_mlv2_serving_and_locks.sql` (belum ada kolom `is_synthetic`/`run_origin`).
- **Baseline Caddy (`docker/Caddyfile`):**
  - `/healthz` → `api:8080` (Go)
  - `/swagger/*` → `api:8080` (Go)
  - `/api/v2/healthz` → `apiv2:9090` (rewrite ke `/healthz`)
  - `/api/v1/*` → **`apiv2:8080`** (`uri strip_prefix /api`, `flush_interval -1` untuk SSE) — **100% route `/api/v1/*` aktif**
  - `/api/*` & `/` → `web:3000` (Next.js BFF dengan `GO_API_BASE_URL=http://apiv2:8080/v1`)

### 2.2 Delta Pemetaan Crate Existing (`46`) → Target (`12`)

| Target Member Crate | Asal Existing (`46` crate unik) | Catatan |
|---|---|---|
| `xtask` `[1]` | *(baru)* mengganti `scripts/check_*.sh` | CLI CI via `cargo metadata --format-version 1` |
| `apps/apiv2` `[2]` | `apps/apiv2` | Merge `runtime` (`config`, `ops`, `telemetry`) |
| `apps/worker` `[3]` | `apps/worker` | Merge job runner & CLI (`migrate`/`seed`/`gardactl`) |
| `apps/mlv2` `[4]` | `apps/mlv2` + `crates/ml/ml-http` | `http/` pindah ke `apps/mlv2` agar `ml-core` 0 `axum` |
| `crates/kernel` `[5]` | `crates/kernel` | Tambah `lock.rs` kanonis, `cache.rs`, `audit.rs` |
| `crates/domain` `[6]` | 16 `crates/contexts/*` (`identity`, `backoffice`, `master`, `ingestion`, `harga`, `lapangan`, `dashboard`, `ews`, `prediksi`, `spasial`, `cold-storage`, `intervensi`, `policy-brief`, `kpi`, `siklus`, `ml-api`) | 8 bounded context + `read_models/` CQRS-lite |
| `crates/ml-core` `[7]` | 9 `crates/ml/*` (`ml-domain`, `ml-data`, `ml-features`, `ml-models`, `ml-eval`, `ml-post`, `ml-incremental`, `ml-memory`, `ml-tsfm`) | Feature flags `gnn`, `incremental`, `rag`, `tsfm` |
| `crates/pg-shared` `[8]` | `postgres-primary/{lib.rs, audit_tx.rs}` + `db/migrations/` | Pool, tx, `audit_tx`, `try_lock_xact(LockKey)`, single migrations |
| `crates/pg-app` `[9]` | `postgres-primary/{g1, domain, auth_ops, iam_master_ops, ops_05_10, ops_11_16, ops_17_21, ops_secondary, worker_ops}.rs` | `repos/` (write) + `queries/` (read) |
| `crates/pg-ml` `[10]` | `postgres-primary/ops_ingestion_medallion.rs` + SQL di `ml-data/serving_writer.rs` & `ledger.rs` | `medallion.rs`, `feature_store.rs`, `cycles.rs` |
| `crates/http-api` `[11]` | `crates/adapters/http-core` + `crates/adapters/http-api` + `crates/adapters/http-admin` *(opsional `feature = "admin"`)* | Lihat ADR-01 terkait opsi crate ke-13 `http-core` |
| `crates/infra-clients` `[12]` | `redis`, `object-store`, `email`, `geoip`, `ingestion-connectors`, `routing-valhalla`, `llm-claude`, `webpush`, `sso-oidc`, `security` *(perlu dicek di ADR-01/08)*, `http-api/ml_client.rs` | Feature-gated (`default = []`), `domain` opsional |
| *Dihapus / Dev-only* | `crates/testkit` *(evaluasi: pindahkan ke `dev-dependencies` / feature test atau pertahankan sebagai crate ke-13/14 jika tetap dipakai lintas binary)* | `[UNVERIFIED — perlu cek di task FND-01 apakah testkit diintegrasikan ke kernel/workspace test helpers]` |

*(Catatan faktual: `crates/adapters/security`, `sso-oidc`, `routing-valhalla`, `llm-claude`, `webpush`, dan `crates/runtime` belum tercantum eksplisit pada daftar 12 crate default — wajib difinalisasi dalam ADR-01 sebagai submodule `infra-clients` ber-feature flag atau submodule `apps/apiv2`.)*

### 2.3 Inventaris & Klasifikasi 32 Trait Port `crates/contexts/*` (+ 12 Trait `crates/ml/*`)

**`crates/contexts/*` (32 trait — 31 tanpa impl eksternal):**

| Crate | Trait | Klasifikasi | Rencana Target |
|---|---|---|---|
| `identity` | `AuthRepo`, `SessionRepo`, `RevocationStore`, `PasswordHasher`, `TokenIssuer`, `SecretCipher`, `TotpVerifier`, `EmailSender`, `OidcClient`, `GeoIpLookup` | Output port aktif (0 impl eksternal saat ini) | `domain::iam::ports` → impl di `pg-app/repos/iam.rs` & `infra-clients` |
| `identity` | `ImpersonationGuard` | Aktif (`DenyImpersonationGuard` di file yang sama) | `domain::iam::domain::impersonation` |
| `master` | `MasterRepo` | Output port aktif (0 impl) | `domain::master::ports` → `pg-app/repos/master.rs` |
| `ingestion` | `SumberDataRepo`, `Connector`, `Fetcher` | `SumberDataRepo` + `Connector` aktif; `Fetcher` **duplikat/spekulatif** (0 impl) | `domain::ingestion::ports` (hapus `Fetcher`, satukan ke `ConnectorPort`) |
| `harga` | `HargaRepo`, `DashboardRefreshTrigger` | Output port aktif (0 impl) | `domain::harga::ports` + `kernel::cache::CacheEpochPort` (hapus duplikat `DashboardRefreshTrigger`) |
| `lapangan` | `LapanganRepo`, `PhotoStorage` | Output port aktif (0 impl; enum konkret di `http-api/lapangan.rs`) | `domain::harga::ports` + `domain::cold_storage::ports::ObjectStorePort` |
| `dashboard` | `EksekutifRepo`, `DashboardReadRepo`, `DashboardCache`, `RefresherPort` | Read repo aktif; `DashboardCache` duplikat `CacheEpochPort`; `RefresherPort` **mati/duplikat** | `domain::read_models::{eksekutif, dashboard}` (hapus `DashboardCache` & `RefresherPort`) |
| `ews` | `AlertStreamBus`, `WebPushSender` | Output port aktif (0 impl) | `domain::ews::ports` → `infra-clients` |
| `prediksi` | `MlServiceClient` | Output port aktif (0 impl; struct konkret di `http-api/ml_client.rs`) | Gabung ke `domain::siklus::ports::MlTriggerPort` |
| `spasial` | `RoutingClient`, `RouteCache` | Output port aktif (0 impl); `RouteCache` dapat memakai `CachePort`/`infra-clients[valkey]` | `domain::read_models::spasial` / `infra-clients` |
| `kpi` | `KpiRepo` | Read port aktif (0 impl) | `domain::read_models::kpi` |
| `policy-brief` | `BriefGenerator` | Output port aktif (0 impl) | `domain::intervensi::ports` → `infra-clients[llm]` |
| `siklus` | `SiklusRepo` | Output port aktif (0 impl) | `domain::siklus::ports` → `pg-app/repos/siklus.rs` |
| `ml-api` | `MlServingRepo` | Read port aktif (0 impl) | `domain::read_models::prediksi` → `pg-app/queries/prediksi.rs` |

*(Di `crates/kernel/src/clock.rs`, `Clock` dipertahankan sebagai port waktu untuk determinisme test.)*

**`crates/ml/*` (12 trait):**
- **8 trait di `ml-domain/src/protocols.rs` (0 impl):** `QuantileForecaster`, `RiskClassifier`, `RegionClusterer`, `FeatureExplainer`, `RawDatasetReader`, `ServingWriter`, `LockManager`, `ArtifactStore` → dikonsolidasikan ke `ml-core/src/domain/ports.rs` (dan `Forecaster` di `models/`).
- **2 trait duplikat di `ml-data`:** `AsyncObjectStore` (`artifact_store.rs`) dan `AsyncLockManager` (`lock_manager.rs`) — duplikat langsung `ArtifactStore` & `LockManager` di `ml-domain`! **Wajib dihapus/disatukan.**
- **2 trait opsional:** `ExperimentTracker` (`ml-eval/src/mlflow_tracker.rs`) dan `ZeroShotForecaster` (`ml-tsfm/src/lib.rs`, di balik `feature = "tsfm"`).

### 2.4 Inventaris File SQL Batch `postgres-primary` (11.336 Baris) → Pemecahan Target

| File Lama | Baris | Tujuan Target | Catatan Dekomposisi |
|---|---:|---|---|
| `lib.rs` | 114 | `pg-shared/src/pool.rs` & `tx.rs` | Pool builder, `try_advisory_xact_lock`, `begin_repeatable_read_ro` |
| `audit_tx.rs` | 168 | `pg-shared/src/tx.rs` + `pg-app/src/repos/audit.rs` | `record_audit_tx` (atomic) + `verify_audit_chain_live` |
| `auth_ops.rs` | 674 | `pg-app/src/repos/iam.rs` | Login, refresh rotation, lockout, MFA, SSO, reset token |
| `iam_master_ops.rs` | 1.470 | `pg-app/src/repos/iam.rs` + `repos/master.rs` | Pisah IAM (users/roles/perms) dari master (`delete_komoditas_safe`, `decide_perubahan_master_tx`) |
| `domain.rs` | 941 | `pg-app/src/repos/*` & `queries/*` | Pecah `effective_permissions` → `iam`, `list_cold_storage` → `cold_storage`, `list_intervensi` → `intervensi`, `ml_training_cycles` → `queries/prediksi` |
| `g1.rs` | 981 | `pg-app/src/queries/{eksekutif,kpi}.rs` + `repos/{master,siklus}.rs` | Hapus nama berbasis gelombang (`g1`) |
| `ops_05_10.rs` | 1.623 | `pg-app/src/repos/{ingestion,harga,ews}.rs` + `queries/dashboard.rs` | Satukan SoD harga & audit `DITOLAK` di `HargaService`, hapus catatan stub `ingestion-connectors` |
| `ops_11_16.rs` | 1.386 | `pg-app/src/queries/{prediksi,spasial}.rs` + `repos/{cold_storage,intervensi}.rs` | Perbaiki `spasial` query & pisah write/read |
| `ops_17_21.rs` | 768 | `pg-app/src/repos/{siklus,iam}.rs` + `queries/prediksi.rs` | Hapus hardcoded rule `evaluate_and_save_siklus_tx` |
| `ops_secondary.rs` | 1.625 | `pg-app/src/repos/{master,cold_storage,intervensi,harga}.rs` | Hapus ketergantungan fallback `Option<secondary>` |
| `ops_ingestion_medallion.rs` | 445 | `pg-ml/src/medallion.rs` + `pg-app/src/repos/ingestion.rs` | Pisahkan writer bronze/silver/gold ML dari `gangguan_jalan`/`optimasi_rute` (pindah ke `spasial`) |
| `worker_ops.rs` | 1.141 | `pg-shared/src/{migrate,tx}.rs` + `pg-app/src/repos/*` | Pindahkan logika bisnis `evaluate_siklus_tx` & `ews` ke `domain::*`, satukan `LockKey` |

### 2.5 Audit `http-api/src/`, Coupling & Celah Fungsional
- **Route file `http-api/src/` (26 file):** `auth.rs`, `brief_memory.rs`, `cold_storage.rs`, `dashboard.rs`, `eksekutif.rs`, `ews.rs`, `harga.rs`, `impersonation.rs`, `intervensi.rs`, `kpi.rs`, `lapangan.rs`, `lib.rs`, `live.rs`, `master.rs`, `ml.rs`, `ml_client.rs`, `ml_enrich.rs`, `openapi.rs`, `policy_brief.rs`, `prediksi.rs`, `profile.rs`, `siklus.rs`, `spasial.rs`, `sumber_data.rs`. *(Total route di `http-admin/src/`: `access.rs`, `audit.rs`, `iam.rs`, `impersonation.rs`, `lib.rs`, `live.rs`, `master.rs`, `openapi.rs`, `registry.rs`.)*
- **File `ml_enrich.rs`:** Selain menambahkan `ml` metadata & menyaring data demo (`X-Garda-Data-Env: prod`), saat ini juga menormalisasi `"code": "OK"|"CREATED"|"ACCEPTED"` → `"200"|"201"|"202"` untuk BFF Next.js (`apps/web/src/lib/bff/api-client.ts`). Normalisasi envelope ini **milik `http-api/src/core/response.rs`**, bukan `ml_client`!
- **Pola `if let Ok(...)` yang terdeteksi:** `auth.rs` (2), `cold_storage.rs` (1), `harga.rs` (2), `intervensi.rs` (1), `lapangan.rs` (1), `master.rs` (1), `profile.rs` (2), `ops_11_16.rs` (2).
- **Test integrasi eksisting yang memakai `G1LiveDeps::default()` / `secondary: None`:** `spasial_cs_intervensi_brief_kpi.rs`, `stack_and_security.rs`, `master_ingestion_harga_lapangan.rs`, `dashboard_ews_prediksi.rs`, `siklus_ml_profile_impersonation.rs` *(selain `parity_*.rs` live)*.

---

## 3. Architecture Decisions (ADR)

| ID | Keputusan | Pilihan | Status | Alasan / Catatan |
|---|---|---|---|---|
| **ADR-01** | **12 Member Crate vs Crate ke-13 (`http-core`) & nasib `security`/`runtime`/`testkit`** | Konsolidasi ke **12 crate** (default: `http-core` masuk `http-api/src/core/`, `http-admin` di balik `feature = "admin"`, `security`+`sso-oidc`+`routing-valhalla`+`llm-claude`+`webpush` masuk `infra-clients` ber-feature flag) **VS** tambah crate ke-13 `http-core` bila `apps/admin` dipisah atau `apps/mlv2` butuh berbagi `ProblemCode`/`ApiOk<T>`. | **Perlu Konfirmasi** | `apps/apiv2` saat ini me-mount `http-admin` (merged), sehingga 12 crate cukup; namun jika `apps/mlv2` perlu format RFC 9457 seragam dengan `apiv2`, pindahkan `ProblemCode` ke `kernel` atau jadikan `http-core` crate ke-13. |
| **ADR-02** | **Split PostgreSQL (`pg-shared` + `pg-app` + `pg-ml`) + DB View lintas skema** | Pisah menjadi 3 crate terpisah (bukan feature flags di 1 crate) + satu folder `crates/pg-shared/migrations/` + DB View `ml.v_raw_harga` & `app.v_prediksi_live`. | **Diputuskan** | Mencegah *Cargo feature unification* membocorkan query ML ke `apiv2` atau query app ke `mlv2`, serta menjaga 0 deps silang `pg-app ↔ pg-ml`. |
| **ADR-03** | **DI Compile-Time (`State<S>` + `FromRef`) & Decommission `G1LiveDeps`** | Hapus `Extension<G1LiveDeps>`; tandai `#[deprecated]`, aktifkan `#![deny(deprecated)]` pada tiap route termigrasi. | **Diputuskan** | Kesalahan lupa wiring berubah dari `503` runtime menjadi compile error. |
| **ADR-04** | **Bounded Contexts + CQRS-lite di `crates/domain` tanpa trait `*UseCase`** | 8 write context + `read_models/`; enkapsulasi `pub(crate)`/`pub(super)`; trait hanya untuk output ports & polymorphic `Forecaster`. | **Diputuskan** | Menghilangkan 31/32 trait ceremony; mempercepat unit test in-memory tanpa DB. |
| **ADR-05** | **Penegakan Arsitektur via `cargo-deny` + `xtask` (`cargo metadata`) + Wiring Tests** | `deny.toml` (global CVE/lisensi/banned crates) + `xtask/src/layer_boundaries.rs` (graf transitif JSON `cargo metadata`) + integration wiring test; tanpa parser AST/regex `orphan_ports.rs`. | **Diputuskan** | `cargo-deny 0.22.3` sudah terinstal di lokal; `cargo metadata` resmi & tahan perubahan format `cargo tree`. |
| **ADR-06** | **Atomic `audit_tx` + `LockKey` Kanonis Go↔Rust + Strategi PgBouncer** | `LockKey { namespace: i32, id: i32 }` tunggal + `pg_try_advisory_xact_lock` (ganti `pg_try_advisory_lock` di `dashboard_refresh`) + `JOB_*_OWNER=go|rust`; aggregate-scoped repo method dengan atomic `audit_tx`. | **Perlu Konfirmasi** | Perlu konfirmasi apakah produksi akan memakai PgBouncer (*transaction pooling* melarang session lock pada `migrate`, wajib direct connection khusus migrasi) dan kesepakatan formula `hashtextextended("garda.job." + name, 0)` vs `LockKey` 2×`i32` dengan Go. |
| **ADR-07** | **Isolasi Data Sintetis (`--seed-shadow`)** | **Opsi A:** kolom `is_synthetic BOOLEAN NOT NULL DEFAULT false` + `run_origin` (`'live'|'shadow'`) pada `ml_training_cycles`/`ml_predictions` + View `app.v_prediksi_live WHERE NOT is_synthetic` **VS Opsi B:** skema terpisah `ml_shadow`. | **Perlu Konfirmasi** | Opsi A lebih sederhana untuk query analitik perbandingan shadow vs live; Opsi B mengisolasi permission & retensi di level skema PG. |
| **ADR-08** | **`apps/worker` Standalone & Lokasi `ml_enrich.rs`** | `apps/worker` tetap binary/container standalone (`garda-worker-rs` sudah healthy 7.6 MiB). `ml_enrich.rs` dipecah: envelope `"200"|"201"|"202"` pindah ke `http-api/core/response.rs`; demo filter pindah ke `domain::read_models::prediksi`; outbound HTTP client pindah ke `infra-clients::ml_client`. | **Perlu Konfirmasi** | Pastikan apakah `apps/apiv2` & `apps/worker` tetap berbagi `garda-apiv2` Docker image (2 entrypoint) atau 2 Dockerfile terpisah. |

---

## 4. Target Architecture & Directory Tree Final

### 4.1 Arah Dependency Satu Arah & Matriks Isolasi

```text
apps/apiv2   ──► kernel, domain, http-api, pg-shared, pg-app, infra-clients[valkey,ml-client,email,geoip,sso,valhalla,claude,webpush,security]
apps/worker  ──► kernel, domain, pg-shared, pg-app, infra-clients[valkey,ml-client,ingestion,object-storage]
apps/mlv2    ──► kernel, ml-core, pg-shared, pg-ml, infra-clients[object-storage]   # 0 deps ke domain/pg-app/http-api!

crates/http-api       ──► kernel, domain
crates/pg-app         ──► kernel, domain, pg-shared
crates/pg-ml          ──► kernel, ml-core, pg-shared
crates/infra-clients  ──► kernel (+ optional dep:domain khusus feature ml-client & ingestion)
crates/domain         ──► kernel (murni: 0 axum, 0 sqlx, 0 redis)
crates/ml-core        ──► kernel (murni: 0 axum, 0 sqlx, 0 redis)
```

| Crate / Binary | Boleh Mengimpor | Dilarang (Wajib Dicek `xtask` via `cargo metadata`) |
|---|---|---|
| `kernel` | — | `axum`, `sqlx`, `redis`, `object_store`, `mongodb`, `pgvector` |
| `domain`, `ml-core` | `kernel` | `axum`, `sqlx`, `redis`, `object_store`, `mongodb`, `pgvector` |
| `http-api` | `kernel`, `domain` | `sqlx`, `redis`, `pg-app`, `pg-ml` |
| `pg-app` | `kernel`, `domain`, `pg-shared` | `axum`, `ml-core`, `pg-ml` |
| `pg-ml` | `kernel`, `ml-core`, `pg-shared` | `axum`, `domain`, `pg-app` |
| `apps/mlv2` | `kernel`, `ml-core`, `pg-shared`, `pg-ml`, `infra-clients[object-storage]` | `domain`, `http-api`, `pg-app` |
| `apps/worker` | `kernel`, `domain`, `pg-shared`, `pg-app`, `infra-clients[valkey,ml-client,ingestion,object-storage]` | `http-api`, `ml-core`, `pg-ml` |
| `apps/apiv2` | `kernel`, `domain`, `http-api`, `pg-shared`, `pg-app`, `infra-clients[...]` | `ml-core`, `pg-ml` |

**Aturan khusus `crates/infra-clients/Cargo.toml`:** `default = []`; `domain = { path = "../domain", optional = true }` hanya diaktifkan oleh `ml-client = ["dep:domain", ...]` dan `ingestion = ["dep:domain", ...]`. Wajib lulus `cargo check -p mlv2 --no-default-features` tanpa `domain` di graf transitif.

### 4.2 Target Struktur Direktori (12 Member Crate — Self-Named Style, Tanpa `mod.rs`)

```text
.
├── Cargo.toml                                # virtual workspace (edition 2024, tanpa duplikasi member)
├── Cargo.lock
├── deny.toml                                 # [BARU] CVE, lisensi, multiple-versions, banned global crates
├── rust-toolchain.toml                       # [BARU] pin patch version (mis. "1.90.0" atau "1.100.1")
├── docker/
│   └── compose.yaml                          # profil live vs shadow; JOB_*_OWNER; init container migrasi tunggal
├── xtask/                                    # [1] CLI CI (`check-arch`, `parity-check`)
│   └── src/{main,layer_boundaries,parity_check}.rs
├── apps/
│   ├── api/, crawler/, ml/, web/             # [TETAP] selama transisi
│   ├── apiv2/                                # [2] HTTP API server (AppState + FromRef, ops, tests)
│   │   └── src/{lib,main,config,state,ops}.rs
│   ├── worker/                               # [3] Background jobs & CLI (WorkerState, scheduler, jobs/*)
│   │   └── src/{lib,main,config,state,cli,scheduler,jobs}.rs + jobs/{siklus,ews,ingestion,cold_storage,ml_sync}.rs
│   └── mlv2/                                 # [4] ML Worker & Serving HTTP (terisolasi dari domain/pg-app)
│       └── src/{lib,main,config,state,runner,http}.rs + http/{routes,dto,handlers,error}.rs
└── crates/
    ├── kernel/                               # [5] Shared Kernel: {error,identity,pagination,audit,cache,lock,clock}.rs
    ├── domain/                               # [6] 8 BC + CQRS-lite read_models/ (0 axum/sqlx/redis)
    │   └── src/
    │       ├── iam.rs + iam/{domain,ports,service}.rs + sub-file {auth,rbac,audit,profile,impersonation}.rs
    │       ├── master.rs + master/{domain,ports,service}.rs
    │       ├── ingestion.rs + ingestion/{domain,ports,service}.rs
    │       ├── harga.rs + harga/{domain,ports,service}.rs          # Golden Slice (#06 + #07)
    │       ├── ews.rs + ews/{domain,ports,service}.rs
    │       ├── intervensi.rs + intervensi/{domain,ports,service}.rs
    │       ├── siklus.rs + siklus/{domain,ports,service}.rs        # SATU state machine (#17 + #18)
    │       ├── cold_storage.rs + cold_storage/{domain,ports,service}.rs
    │       └── read_models.rs + read_models/{dashboard,eksekutif,prediksi,spasial,kpi}.rs
    ├── ml-core/                              # [7] Pipeline ML bertahap (#22–#28, 0 axum/sqlx)
    │   └── src/
    │       ├── domain.rs + domain/{cycle,dataset,features,model,eval,explain,ports}.rs
    │       ├── data.rs + data/{raw_reader,silver_writer,gold_writer,schema_guard}.rs
    │       ├── features.rs + features/{panel,weather,calendar,lags,store}.rs
    │       ├── models.rs + models/{registry,naive,holt_winters,kmeans,gnn}.rs    # gnn: feature="gnn"
    │       ├── eval.rs + eval/{backtest,metrics,promotion_gate}.rs
    │       ├── post.rs + post/{treeshap,attribution,ews_signals}.rs
    │       ├── pipeline.rs + pipeline/{orchestrator,checkpoint,artifacts,stages}.rs + stages/{ingest,features,train,eval,post}.rs
    │       └── optional.rs + optional/{incremental,memory,tsfm}.rs               # feature flags
    ├── pg-shared/                            # [8] Pool, tx, atomic audit_tx, try_lock_xact(LockKey), single migrations/
    │   ├── migrations/                       # Transisi dari db/migrations (goose) -> single source of truth
    │   └── src/{lib,pool,tx,migrate}.rs
    ├── pg-app/                               # [9] Write repos/ & Read queries/ (0 axum/ml-core/pg-ml)
    │   └── src/{lib,repos,queries}.rs
    │       ├── repos/{iam,audit,master,ingestion,harga,ews,intervensi,siklus,cold_storage}.rs
    │       └── queries/{dashboard,eksekutif,prediksi,spasial,kpi}.rs
    ├── pg-ml/                                # [10] Adapter SQL khusus ML (0 axum/domain/pg-app)
    │   └── src/{lib,medallion,feature_store,cycles}.rs
    ├── http-api/                             # [11] Router<S> + FromRef (0 sqlx/redis/pg-app)
    │   └── src/{lib,core,error,extractors,openapi,live,admin,routes}.rs + core/{error,extractors,policy,response}.rs + routes/*
    └── infra-clients/                        # [12] Adaptor eksternal ber-feature flag (default = [])
        └── src/{lib,valkey,object_storage,email,geoip,ml_client,ingestion_connectors,valhalla,claude,webpush,sso,security}.rs
```

### 4.3 Rollout Lints Bertahap
1. **Fase 0:** tambah `mod_module_files = "deny"` dan bersihkan 7 member duplikat di root `Cargo.toml`; buat `rust-toolchain.toml` + `deny.toml`.
2. **Fase 1:** aktifkan `unreachable_pub = "warn"`, `unwrap_used = "deny"`, `expect_used = "deny"` pada crate baru (`xtask`, `pg-shared`, `pg-app`, `pg-ml`, `domain`, `ml-core`, `infra-clients`).
3. **Fase 2–4:** aktifkan `clippy::pedantic = "warn"` dan `#![deny(deprecated)]` pada setiap modul route yang selesai bermigrasi dari `G1LiveDeps`.

---

## 5. Functional & Remediation Requirements

### 5.1 Blocker Pra-Refactor (`BLK`)
- **`BLK-01` Isolasi Data Sintetis (`--seed-shadow`):** Ubah default `ml-worker` di `docker/compose.yaml` dan `apps/mlv2/src/main.rs` menjadi flag eksplisit `--mode=live|shadow` (bukan default shadow). Tambahkan kolom `is_synthetic` & `run_origin` (`'live'|'shadow'`) atau skema `ml_shadow` sesuai ADR-07, View default `app.v_prediksi_live WHERE NOT is_synthetic`, serta subcommand `cleanup-synthetic --dry-run`.
- **`BLK-02` LockKey Kanonis, `JOB_*_OWNER` & Budget `max_connections`:** Definisikan `LockKey { namespace: i32, id: i32 }` tunggal yang kompatibel lintas Go ↔ Rust (`pg_try_advisory_xact_lock`, mengganti session lock di `dashboard_refresh`). Tambahkan env `JOB_<NAMA>_OWNER=go|rust` di `docker/compose.yaml`. Tetapkan budget `max_connections` eksplisit sehingga total seluruh binary (`api` + `worker` Go + `apiv2` + `worker-rs` + `mlv2`) **≤ 80% dari PG `max_connections`** (mis. `apiv2=20`, `worker-rs=8`, `mlv2=4`, Go diturunkan ke `20`/`10` saat koeksistensi).
- **`BLK-03` Governance Otomatis (`deny.toml` + `xtask`):** Buat `deny.toml` untuk `cargo-deny 0.22.3` dan `xtask/src/layer_boundaries.rs` berbasis JSON `cargo metadata --format-version 1` yang menegakkan seluruh Matriks Isolasi Bagian 4.1 (menggantikan `scripts/check_*.sh`).

### 5.2 Fondasi Bersama (`FND`)
- **`FND-01` `crates/kernel` Ramping:** Konsolidasikan `KernelError`, `ActorContext`/`Principal`/`CakupanPeran` (fail-closed), `Pagination`/`Page<T>`, `AuditEvent`/`AuditAppender`, `CacheEpochPort`/`NoopCacheEpoch`, `LockKey`, dan `Clock`.
- **`FND-02` Split `pg-shared` / `pg-app` / `pg-ml`:** Pisahkan 12 file `postgres-primary` sesuai tabel 2.4; satu sumber migrasi di `crates/pg-shared/migrations/`; buat View `ml.v_raw_harga` (dibaca `pg-ml`) dan `app.v_prediksi_live` (dibaca `pg-app`).
- **`FND-03` `crates/infra-clients` Feature-Gated:** Satukan adapter eksternal dengan `default = []` dan `domain` opsional hanya pada `ml-client` & `ingestion`. Pisahkan normalisasi envelope `"200"|"201"|"202"` dari `ml_enrich.rs` ke `http-api/src/core/response.rs`.
- **`FND-04` `crates/http-api` `core/` + `AppError` + `AuthUser`:** Konsolidasikan `http-core` ke `http-api/src/core/` (kecuali ADR-01 memilih crate ke-13). Hilangkan `Extension<G1LiveDeps>` pada route baru.
- **`FND-05` `AppState` & `WorkerState` dengan `FromRef`:** Rakit seluruh output port di `apps/apiv2/src/state.rs` dan `apps/worker/src/state.rs`; buat integration wiring test untuk membuktikan tidak ada port wajib yang `None`.

### 5.3 Pemetaan Lengkap 28 Modul (`CTX`, `RM`, `ML`)

#### A. `apiv2` & `worker` (#01–#21)

| ID | Modul | Route Go | Sisi | Target Rust | SQL Lama → Baru | Refactor Pola vs Celah Fungsional |
|---|---|---|---|---|---|---|
| `CTX-01` | #01 Auth & SSO | 14+1 | Write | `domain::iam` / `http-api::routes::auth` | `auth_ops.rs` → `pg-app/repos/iam.rs` | **Refactor:** wire 10 output port `iam`; hilangkan `if let Ok` di `auth.rs`. **Fungsional:** verifikasi SMTP/SSO sandbox saat env aktif. |
| `CTX-02` | #02 Pengguna & RBAC | 22 | Write | `domain::iam` / `http-api::routes::users` | `iam_master_ops.rs` → `pg-app/repos/iam.rs` | **Refactor:** `CakupanPeran` non-optional fail-closed, satukan `effective_permissions`. **Fungsional:** selesaikan dialog UI `Izin langsung` (`rbac.spec.ts` #8–#10). |
| `CTX-03` | #03 Audit Trail | 4 | Write/Read | `domain::iam` / `http-api::routes::audit` | `audit_tx.rs` → `pg-shared/tx.rs` + `pg-app/repos/audit.rs` | **Refactor:** atomic `audit_tx` lintas seluruh mutasi termasuk `delete_komoditas_safe` & `decide_perubahan_master_tx`. |
| `CTX-04` | #04 Master Data | 24 | Write | `domain::master` / `http-api::routes::master` | `iam_master_ops.rs`, `g1.rs`, `ops_secondary.rs` → `pg-app/repos/master.rs` | **Refactor:** pisah dari IAM & hapus fallback `secondary: None`. |
| `CTX-05` | #05 Sumber Data & Ingestion | 7 | Write + Job | `domain::ingestion` / `worker::jobs::ingestion` | `ops_05_10.rs`, `worker_ops.rs` → `pg-app/repos/ingestion.rs` | **Refactor:** hapus trait duplikat `Fetcher`. **Fungsional:** wire `infra-clients[ingestion]` ke `apps/worker` & `apps/apiv2` (ganti stub JSON `"menunggu konektor"`). |
| `CTX-06` | #06 Harga & Validasi *(Golden Slice)* | 10 | Write | `domain::harga` / `http-api::routes::harga` | `ops_05_10.rs`, `ops_secondary.rs` → `pg-app/repos/harga.rs` | **Refactor:** satukan aturan 3-role SoD & audit `DITOLAK` di `HargaService`; query batch `ANY($1)` untuk `riwayat`/`versi`/`lineage`; hapus `let _ =` pada `incr_epoch`. |
| `CTX-07` | #07 Lapangan PWA | 10 | Write | `domain::harga` / `http-api::routes::lapangan` | `ops_05_10.rs` → `pg-app/repos/harga.rs` | **Refactor:** pakai ulang `HargaService` & `ObjectStorePort` (hapus enum duplikat `PhotoStorage`). |
| `RM-01` | #08 Dashboard Operasional | 9 | Read (CQRS) | `domain::read_models::dashboard` | `ops_05_10.rs` → `pg-app/queries/dashboard.rs` | **Refactor:** satukan `apiv2:dash:epoch` via `CacheEpochPort`; ganti session lock `dashboard_refresh` bila memungkinkan. |
| `RM-02` | #09 Dashboard Eksekutif | 1 | Read (CQRS) | `domain::read_models::eksekutif` | `g1.rs` → `pg-app/queries/eksekutif.rs` | **Refactor:** hapus referensi gelombang `g1`. |
| `CTX-10` | #10 EWS | 12 | Write + Job | `domain::ews` / `worker::jobs::ews` | `ops_05_10.rs`, `worker_ops.rs` → `pg-app/repos/ews.rs` | **Refactor:** pindahkan rule evaluator dari `worker_ops` ke `domain::ews::service`. **Fungsional:** pastikan evaluasi ambang `aturan_ews` aktual memicu alert baru, bukan hanya memindai alert yang sudah ada. |
| `RM-03` | #11 Prediksi & XAI | 11 | Read (CQRS) | `domain::read_models::prediksi` | `ops_11_16.rs`, `domain.rs` → `pg-app/queries/prediksi.rs` | **Refactor:** baca via `app.v_prediksi_live` (`NOT is_synthetic`). **Fungsional:** persist baris `KANDIDAT` `model_registry` saat `POST /v1/prediksi/latih` (`prediksi-kpi.spec.ts`). |
| `RM-04` | #12 Peta Spasial | 14 | Read (CQRS) | `domain::read_models::spasial` | `ops_11_16.rs`, `ops_ingestion_medallion.rs` → `pg-app/queries/spasial.rs` | **Refactor:** pindahkan `gangguan_jalan`/`optimasi_rute` keluar dari `ops_ingestion_medallion.rs`. |
| `CTX-13` | #13 Cold Storage | 7 | Write + Job | `domain::cold_storage` / `worker::jobs::cold_storage` | `ops_11_16.rs`, `ops_secondary.rs`, `domain.rs` → `pg-app/repos/cold_storage.rs` | **Refactor:** hapus `if let Ok` & satukan `ColdStorageService`. |
| `CTX-14` | #14 Intervensi | 7+ | Write | `domain::intervensi` / `http-api::routes::intervensi` | `ops_11_16.rs`, `ops_secondary.rs`, `domain.rs` → `pg-app/repos/intervensi.rs` | **Refactor:** satukan create/move/decide/SoD di `IntervensiService`. |
| `CTX-15` | #15 Policy Brief | 4 | Write | `domain::intervensi` / `http-api::routes::policy_brief` | `ops_11_16.rs` → `pg-app/repos/intervensi.rs` | **Refactor:** wire `BriefGenerator` via `infra-clients[claude]`, LLM call tetap di luar transaksi DB. |
| `RM-05` | #16 KPI | 3 | Read (CQRS) | `domain::read_models::kpi` | `g1.rs` → `pg-app/queries/kpi.rs` | **Refactor:** formatter CSV murni di `http-api/routes/kpi.rs`. |
| `CTX-17` | #17 Siklus | 3 | Write + Job | `domain::siklus` / `worker::jobs::siklus` | `g1.rs`, `ops_17_21.rs`, `worker_ops.rs` → `pg-app/repos/siklus.rs` | **Fungsional:** **satukan 3 aturan siklus divergen** menjadi satu state machine `domain::siklus::domain` yang membaca `aturan_siklus` (termasuk `INFLASI_MTM`/`ambang`). |
| `CTX-18` | #18 Integrasi ML | 8 | Write + Job | `domain::siklus` / `worker::jobs::ml_sync` | `ops_17_21.rs`, `worker_ops.rs` → `pg-app/repos/siklus.rs` | **Refactor:** `MlTriggerPort` di `infra-clients[ml-client]`. **Fungsional:** `ml_sync` & `prediksi` job melakukan sinkronisasi freshness/status & trigger nyata (bukan sekadar `COUNT(*)`). |
| `CTX-19` | #19 Profil | 9 | Write | `domain::iam` / `http-api::routes::profile` | `ops_17_21.rs` → `pg-app/repos/iam.rs` | **Refactor:** satukan ke `IamProfileService`, hapus `if let Ok` di `profile.rs`. |
| `CTX-20` | #20 Impersonasi | 7 | Write | `domain::iam` / `http-api::routes::impersonation` | `ops_17_21.rs` → `pg-app/repos/iam.rs` | **Refactor:** pertahankan dual-actor atomic `audit_tx` + fail-closed `DenyImpersonationGuard`. |
| `CTX-21` | #21 Worker & CLI | — | Job/CLI | `apps/worker` | `worker_ops.rs` → `pg-shared` + `apps/worker/jobs/*` | **Refactor:** gunakan `LockKey` kanonis tunggal & `JOB_*_OWNER=go|rust`; satukan `outbox_relay`. |

#### B. `mlv2` (#22–#28)

| ID | Modul | Target Rust | Refactor Pola vs Celah Fungsional |
|---|---|---|---|
| `ML-22` | #22 Fondasi & Ports | `ml-core::domain` | Konsolidasikan 8 port `ml-domain/src/protocols.rs` ke `ml-core/src/domain/ports.rs` dan implementasikan di `pg-ml` & `infra-clients[object-storage]`. |
| `ML-23` | #23 Data & Medallion | `ml-core::data` + `pg-ml::medallion` | Hapus trait duplikat `AsyncObjectStore`/`AsyncLockManager`; sambungkan `silver_writer` & `gold_writer` ke bacaan `ml.v_raw_harga`. |
| `ML-24` | #24 Feature Engineering | `ml-core::features` + `pg-ml::feature_store` | **Fungsional:** berhenti membuang `let _panel = build_feature_panel(...)` di `worker.rs:280`; muat fitur cuaca/kalender nyata & persist panel terversi per `cycle_id`. |
| `ML-25` | #25 Model & Training | `ml-core::models` | Pisahkan `gnn.rs` di balik `#[cfg(feature = "gnn")]` (saat ini baru enum `ModelFamily::PytorchGnn` di `registry.rs:105` tanpa impl). |
| `ML-26` | #26 Evaluasi, XAI & EWS | `ml-core::{eval, post}` | **Fungsional:** panggil `tree_shap.rs` yang sudah ada; ganti hardcode `0.0` pada `cuaca_hujan_7`/`kal_hari_ke_idulfitri` (`worker.rs:452-454`) dengan atribusi nyata atau `Option`/`Result` eksplisit (bukan silent `0`). |
| `ML-27` | #27 Serving, Control & DAG | `ml-core::pipeline` + `apps/mlv2::http` | Pecah monolith `run_cycle_once` (`apps/mlv2/src/worker.rs:171`) menjadi DAG 5 tahap (`ingest → features → train → eval → post`) dengan checkpoint per `cycle_id` di `pg-ml/src/cycles.rs`; pindahkan `ml-http` ke `apps/mlv2/src/http/`. |
| `ML-28` | #28 Incremental, RAG & TSFM | `ml-core::optional` | Isolasi `ml-incremental`, `ml-memory` (`usearch` + `search_with_prefilter`), dan `ml-tsfm` di balik Cargo feature flags (`incremental`, `rag`, `tsfm`). |

---

## 6. Non-Functional Requirements & Kontrak Paritas (`NFR`)

- **`NFR-01` Wire & HTTP Parity:** Path, HTTP method, status code (`200` replay, `201` created, `404` anti-enumerasi lintas cakupan), envelope `"200"|"201"|"202"`, RBAC permission, body limit (`64 KB`/`256 KB`/`1 MB`), dan timeout tetap identik dengan Go `apps/api`.
- **`NFR-02` Security Fail-Closed:** `CakupanPeran` wajib non-optional; 3-role SoD & audit `DITOLAK` tetap atomic; `unsafe_code = "forbid"`, larangan `unwrap`/`expect` di kode produksi; secret/token/OTP teredaksi di JSON log.
- **`NFR-03` Performa & Query Hygiene:** Zero N+1 pada endpoint daftar/detail (`WHERE id = ANY($1)`); total pool `max_connections` seluruh container ≤ 80% dari kapasitas PostgreSQL; invalidasi cache Redis memakai `CacheEpochPort` (tanpa menelan error).
- **`NFR-04` Build Isolation:** `cargo check -p mlv2 --no-default-features` tidak boleh menarik `domain`, `pg-app`, atau `http-api` (verifikasi *no feature unification leak*).
- **`NFR-05` `SQLX_OFFLINE` & CI Reproducibility:** Setelah split `pg-shared`/`pg-app`/`pg-ml`, `cargo sqlx prepare --workspace` menghasilkan `.sqlx/` sehingga CI dapat build tanpa DB live.
- **`NFR-06` Observability:** `#[tracing::instrument]` pada seluruh service method & job worker; `pg-ml/cycles.rs` merekam `status`, `duration_ms`, `row_count`, `artifact_ref` untuk setiap tahap DAG per `cycle_id`.
- **`NFR-07` Rollback Instan:** Caddy mempertahankan kemampuan rollback `apiv2:8080 → api:8080` dan `JOB_*_OWNER=rust → go` selama seluruh fase transisi.
- **`NFR-08` Zero Legacy Storage:** `cargo deny check` & `xtask check-arch` menjamin tidak ada `mongodb`, `pgvector`, atau `lance` di seluruh graf dependensi workspace.

---

## 7. Matriks Pemecahan Task (`docs/tasks/XX-*.md`) & Roadmap Fase

> Prinsip PR: **pisahkan PR refactor arsitektur/pemindahan crate dari PR perubahan logika/fitur baru** agar diff mudah ditinjau dan rollback aman.

| Calon File Task | Fase | Req ID | Prasyarat | Paralel? | Crate/File Utama | Kriteria Verifikasi Spesifik |
|---|---|---|---|---|---|---|
| `01-blocker-seed-shadow-isolation.md` | 0 | `BLK-01` | — | Ya | `docker/compose.yaml`, `apps/mlv2`, `db/migrations` | Default `ml-worker` bukan shadow; `app.v_prediksi_live` menyaring sintetis; `cleanup-synthetic --dry-run` lulus |
| `02-blocker-lockkey-owner-pool.md` | 0 | `BLK-02` | — | Ya | `kernel::lock`, `apps/worker`, `apps/api`, `docker/compose.yaml` | Uji lock Go↔Rust saling eksklusi; `max_connections` gabungan ≤ 80% |
| `03-blocker-deny-and-xtask.md` | 0 | `BLK-03` | — | Ya | `Cargo.toml` (hapus 7 duplikat), `rust-toolchain.toml`, `deny.toml`, `xtask/` | `cargo deny check` & `cargo xtask check-arch` hijau; gagal bila batas dilanggar |
| `04-fnd-kernel-and-pg-split.md` | 1 | `FND-01`, `FND-02` | `02`, `03` | Tidak | `crates/kernel`, `crates/pg-{shared,app,ml}` | Single migrations, View `ml.v_raw_harga` & `app.v_prediksi_live`, `pg-app ↔ pg-ml` 0 deps silang |
| `05-fnd-infra-clients-and-appstate.md` | 1 | `FND-03`, `FND-04`, `FND-05` | `04` | Tidak | `crates/infra-clients`, `crates/http-api/src/core`, `apps/apiv2/src/state.rs` | `cargo check -p mlv2 --no-default-features` bebas `domain`; `G1LiveDeps` diberi `#[deprecated]` |
| `06-golden-slice-harga-lapangan.md` | 1 | `CTX-06`, `CTX-07` | `05` | Tidak | `domain::harga`, `pg-app/repos/harga.rs`, `http-api/routes/{harga,lapangan}` | Unit test SoD in-memory, batch `ANY($1)`, `#![deny(deprecated)]`, parity Go↔Rust |
| `07-refactor-siklus-ml-integrasi.md` | 2 | `CTX-17` (refactor), `CTX-18` (refactor) | `06` | Ya | `domain::siklus`, `pg-app/repos/siklus.rs`, `http-api/routes/siklus` | 1 trait `SiklusRepo`, `#![deny(deprecated)]` |
| `08-fix-siklus-single-statemachine.md` | 2 | `CTX-17` (fungsi), `CTX-18` (fungsi) | `07` | Tidak | `domain::siklus::domain`, `worker/jobs/{siklus,ml_sync}` | 1 aturan siklus tunggal (manual = worker = context), uji `INFLASI_MTM` |
| `09-refactor-ews-and-evaluator.md` | 2 | `CTX-10`, `CTX-21` | `06` | Ya | `domain::ews`, `pg-app/repos/ews.rs`, `worker/jobs/ews.rs` | Evaluator pindah ke domain; PR terpisah untuk logika evaluasi `aturan_ews` baru |
| `10-refactor-intervensi-policy-brief.md` | 2 | `CTX-14`, `CTX-15` | `06` | Ya | `domain::intervensi`, `pg-app/repos/intervensi.rs`, `http-api/routes/{intervensi,policy_brief}` | Unit test SoD & LLM di luar tx; parity `intervensi.spec.ts` |
| `11-wire-ingestion-connectors.md` | 2 | `CTX-05` | `06` | Ya | `domain::ingestion`, `infra-clients[ingestion]`, `worker/jobs/ingestion.rs` | Hapus `Fetcher` & catatan stub; `ingestion-connectors` ter-wire di `worker` |
| `12-read-models-cqrs-lite.md` | 3 | `RM-01`..`RM-05` | `04`, `05` | Ya | `domain::read_models`, `pg-app/queries/*`, `http-api/routes/{dashboard,eksekutif,prediksi,spasial,kpi}` | Baca `app.v_prediksi_live`; zero N+1; parity 1:1 Go↔Rust |
| `13-fix-prediksi-latih-registry.md` | 3 | `RM-03` (fungsi) | `12` | Tidak | `http-api/routes/prediksi`, `pg-app/queries/prediksi.rs` | `POST /v1/prediksi/latih` persist `KANDIDAT` `model_registry`; `prediksi-kpi.spec.ts` hijau |
| `14-refactor-master-and-cold-storage.md` | 3 | `CTX-04`, `CTX-13` | `06` | Ya | `domain::{master,cold_storage}`, `pg-app/repos/{master,cold_storage}.rs` | Hapus `secondary: None` & `if let Ok`; parity `master` & `cold-storage` hijau |
| `15-refactor-iam-auth-rbac-audit.md` | 3 | `CTX-01`..`CTX-03`, `CTX-19`, `CTX-20` | `06` | Tidak | `domain::iam`, `pg-app/repos/{iam,audit}.rs`, `http-api/routes/{auth,users,audit,profile,impersonation}` | Dual-actor audit menyeluruh; selesaikan `rbac.spec.ts` #8–#10 |
| `16-decommission-legacy-files-crates.md` | 4 | Semua | `08`..`15` | Tidak | Hapus `G1LiveDeps`, `ops_*.rs`, `g1.rs`, crate lama | `cargo test --workspace`, `cargo xtask check-arch`, 2 putaran E2E hijau |
| `17-ml-core-foundation-and-data.md` | ML | `ML-22`, `ML-23` | `01`, `03`, `04` | **Paralel** | `crates/ml-core`, `crates/pg-ml` | Hapus trait duplikat `ml-data`; `silver`/`gold` writer baca `ml.v_raw_harga` |
| `18-ml-features-store-and-models.md` | ML | `ML-24`, `ML-25` | `17` | **Paralel** | `ml-core::{features,models}`, `pg-ml::feature_store` | Panel fitur dipersist per `cycle_id`; `gnn` di balik feature flag |
| `19-ml-eval-treeshap-and-dag.md` | ML | `ML-26`, `ML-27`, `ML-28` | `18` | **Paralel** | `ml-core::{eval,post,pipeline,optional}`, `apps/mlv2` | `tree_shap` aktif (tanpa hardcode `0.0`); DAG 5 tahap + checkpoint; `ml-core` 0 `axum` |

---

## 8. Legacy Decommission Checklist

| File / Crate Lama | Syarat Aman Dihapus |
|---|---|
| `scripts/check_apiv2_boundaries.sh`, `scripts/check_ml_boundaries.sh` | Setelah `03-blocker-deny-and-xtask.md` lulus di CI & lokal |
| `crates/adapters/http-api/src/live.rs` (`G1LiveDeps`) & `http-admin/src/live.rs` (`AdminLiveDeps`) | Setelah seluruh route `06`–`15` bermigrasi ke `AppState` + `#![deny(deprecated)]` |
| `crates/adapters/http-api/src/ml_client.rs`, `ml_enrich.rs` | Setelah dipindah ke `infra-clients::ml_client`, `http-api/core/response.rs`, & `domain::read_models` |
| `g1.rs`, `ops_05_10.rs`, `ops_11_16.rs`, `ops_17_21.rs`, `ops_secondary.rs`, `ops_ingestion_medallion.rs`, `auth_ops.rs`, `iam_master_ops.rs`, `worker_ops.rs`, `domain.rs` | Setelah masing-masing modul berpindah ke `pg-shared` / `pg-app` / `pg-ml` & parity lulus |
| 31 trait mati / duplikat (`Fetcher`, `DashboardCache`, `RefresherPort`, `AsyncObjectStore`, `AsyncLockManager`, dll.) | Setelah refactor domain terkait selesai (`06`–`17`) |
| 16 crate `crates/contexts/*`, 9 crate `crates/ml/*`, `ml-http`, `http-core`, `http-admin`, adapter terpecah lama, `postgres-primary` | Setelah `16-decommission-legacy-files-crates.md` & `19-ml-eval-treeshap-and-dag.md` lulus seluruh gate |
| Container `garda-api`, `garda-worker`, `garda-mongodb` & volume orphan | Setelah **2 putaran penuh Playwright E2E hijau** + rollback teruji |

---

## 9. Testing Matrix, Verification Gates & Definition of Done (DoD)

### 9.1 Perintah Verification Gates Standar
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo check -p mlv2 --no-default-features    # Pastikan 0 feature unification leak ke domain/pg-app
cargo test --workspace
cargo deny check
cargo xtask check-arch                       # Validasi Matriks Isolasi via JSON cargo metadata
cargo sqlx prepare --workspace --check       # Wajib bila .sqlx / SQLX_OFFLINE aktif
```

### 9.2 Matriks Test
- **Unit test murni (`domain` & `ml-core`):** in-memory stub tanpa DB/Redis/Axum (3-role SoD `harga`, state machine `siklus`, rule evaluator `ews`, TreeSHAP efisiensi axiom, prefilter `ml-memory`).
- **Integration wiring test (`apps/{apiv2,worker,mlv2}/tests/`):** buktikan `AppState`, `WorkerState`, dan `MlState` mem-wire seluruh output port produksi tanpa `None` / `503`.
- **Parity test Go ↔ Rust (`xtask parity-check` + Playwright E2E):** seluruh route `/api/v1/*` aktif di Caddy dan 2 putaran E2E penuh terhadap stack Rust.

### 9.3 Definition of Done (5 Poin per Modul)
1. Seluruh output port aktif modul tersebut terimplementasi dan ter-wire di `AppState` / `WorkerState` / `MlState`.
2. Tidak ada lagi `G1LiveDeps` / `AdminLiveDeps` di route modul tersebut dan `#![deny(deprecated)]` aktif.
3. Unit test domain modul hijau tanpa DB/Redis/Axum.
4. Parity test Go ↔ Rust lulus untuk route modul tersebut yang aktif di Caddy.
5. Kode SQL batch lama milik modul tersebut sudah dihapus dan `cargo xtask check-arch` lulus.

---

## 10. Risiko, Mitigasi & Rollback

| Risiko | Dampak | Mitigasi | Rollback |
|---|---|---|---|
| **Migrasi `iam` (middleware auth lintas route)** | Mematahkan autentikasi/RBAC semua endpoint | Migrasikan `iam` **terakhir** (Task `15`) setelah seluruh modul domain lain stabil | Switch upstream Caddy kembali ke `api:8080` |
| **Konsolidasi 46 → 12 crate memutus build** | Block PR tim berhari-hari | Lakukan bertahap per vertical slice; hapus crate lama baru di Task `16` | Revert PR tunggal per slice |
| **Cargo *feature unification* di `infra-clients`/`ml-core`** | `mlv2` diam-diam menarik `domain` atau `axum` | Pisah `pg-app`/`pg-ml`, `default = []`, wajib cek `cargo check -p mlv2 --no-default-features` & `xtask check-arch` | Fail di CI sebelum merge |
| **Race worker Go ↔ Rust saat cutover** | Double-execution job (duplikat alert/siklus) | Task `02`: `LockKey` kanonis tunggal + flag `JOB_*_OWNER=go|rust` | Set `JOB_<NAMA>_OWNER=go` tanpa deploy ulang |
| **Kebocoran data sintetis saat cleanup `--seed-shadow`** | Mengganggu data produksi atau mematahkan rantai `audit_log` | Wajib `cleanup-synthetic --dry-run` + View `app.v_prediksi_live` + jangan sentuh `audit_log` | Nonaktifkan `ml-worker` / restore snapshot PG |
| **Drift skema `ml-features` & DB View** | Pipeline `mlv2` gagal di tengah DAG | Checkpoint per tahap di `pg-ml/cycles.rs` + migrasi tunggal di `pg-shared/migrations/` + `SQLX_OFFLINE` | Revert migrasi berpasangan & deploy tag image sebelumnya |
| **Kelebihan `max_connections` PG (224 vs 100)** | `FATAL: sorry, too many clients already` saat koeksistensi | Turunkan pool Go/Rust agar total ≤ 80% PG `max_connections` (atau tambah PgBouncer *session mode* untuk migrasi) | Turunkan replika / matikan Go worker yang sudah diserahkan ke Rust |

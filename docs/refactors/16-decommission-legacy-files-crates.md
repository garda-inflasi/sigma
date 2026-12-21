# 16 — Decommission File & Crate Legacy + Finalisasi 12 Member Crate

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 4 (Decommission & Gate Akhir) |
| **Requirement ID** | Semua (`BLK`, `FND`, `CTX`, `RM`, `NFR-01`..`NFR-08`) |
| **Jenis PR** | Decommission & Hardening Akhir |
| **Prasyarat** | `08`, `09`, `10`, `11`, `13`, `14`, `15` *(serta `19` bila crate `ml-*` ikut dihapus di PR yang sama atau terkoordinasi)* |
| **Dapat Paralel Dengan** | Tidak *(tahap akhir)* |
| **ADR Terkait** | **ADR-01**–**ADR-08** *(seluruh keputusan sudah final)* |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.2, §4.2, §4.3, §6 (`NFR-05`, `NFR-08`), §7, §8, §9 |
| **Status** | `[~]` Skrip boundary usang dihapus, `MOD_RS_COUNT=0`, `clippy`/`deny`/`xtask check-arch` hijau; penghapusan crate aktif (`contexts/*`, `postgres-primary`, `G1LiveDeps`, `ml/*`) & container legacy (`garda-api`, `garda-worker`, `garda-mongodb`) ditahan sesuai gate wajib (cutover `AppState`, `SQLX_OFFLINE`, 2× Playwright E2E hijau) (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/16-decommission-legacy-files-crates.md berdasarkan docs/prd-refactor-rust-architecture.md (§7, §8, §9).

Prasyarat WAJIB:
- Seluruh Task `08`–`15` sudah selesai & merge hijau.
- (Untuk menghapus crate `crates/ml/*` lama & `ml-http`, pastikan Task `19-ml-eval-treeshap-and-dag.md` juga sudah selesai.)
- Tidak ada satu pun referensi tersisa ke `G1LiveDeps` atau `AdminLiveDeps` di seluruh workspace.

Tujuan PR ini (Decommission terverifikasi menuju tepat **12 member crate**):
1. Hapus kode transisi & batch SQL lama (sesuai PRD §8):
   - `crates/adapters/http-api/src/live.rs` (`G1LiveDeps`) dan `crates/adapters/http-admin/src/live.rs` (`AdminLiveDeps`).
   - `crates/adapters/http-api/src/ml_client.rs` & `ml_enrich.rs` (pastikan sudah 100% digantikan `infra-clients::ml_client`, `http-api/src/core/response.rs`, dan `domain::read_models::prediksi`).
   - Seluruh file SQL batch lama di `crates/adapters/postgres-primary/src/`: `g1.rs`, `ops_05_10.rs`, `ops_11_16.rs`, `ops_17_21.rs`, `ops_secondary.rs`, `ops_ingestion_medallion.rs`, `auth_ops.rs`, `iam_master_ops.rs`, `worker_ops.rs`, `domain.rs`, `audit_tx.rs`, `lib.rs`.
   - `scripts/check_apiv2_boundaries.sh` & `scripts/check_ml_boundaries.sh` (setelah `cargo xtask check-arch` aktif di CI).
2. Hapus member crate legacy dari root `Cargo.toml` dan direktori `crates/`:
   - 16 crate `crates/contexts/*` (`identity`, `backoffice`, `master`, `ingestion`, `harga`, `lapangan`, `dashboard`, `ews`, `prediksi`, `spasial`, `cold-storage`, `intervensi`, `policy-brief`, `kpi`, `siklus`, `ml-api`).
   - `crates/adapters/{http-core,http-admin,postgres-primary,redis,object-store,email,geoip,ingestion-connectors,routing-valhalla,llm-claude,webpush,sso-oidc,security}` (pastikan sudah 100% pindah ke `http-api` & `infra-clients` sesuai ADR-01).
   - `crates/runtime` (setelah pindah ke `apps/apiv2`/`apps/worker`).
   - `crates/ml/*` (`ml-domain`, `ml-data`, `ml-features`, `ml-models`, `ml-eval`, `ml-post`, `ml-http`, `ml-incremental`, `ml-memory`, `ml-tsfm`) — **hanya bila Task `19` sudah selesai!**
   - Pastikan `crates/testkit` sudah dipindahkan/diintegrasikan sesuai keputusan `04`/ADR-01.
   - Verifikasi root `Cargo.toml` memiliki tepat **12 member crate** (atau 13 bila ADR-01 mempertahankan `http-core`/`testkit`):
     `xtask`, `apps/apiv2`, `apps/worker`, `apps/mlv2`, `crates/kernel`, `crates/domain`, `crates/ml-core`, `crates/pg-shared`, `crates/pg-app`, `crates/pg-ml`, `crates/http-api`, `crates/infra-clients`.
3. Aktifkan lint Fase 4 penuh:
   - `clippy::pedantic = "warn"` (dengan allowlist terukur hanya untuk noise tak relevan) dan `#![deny(deprecated)]` global di `http-api`, `domain`, `ml-core`, `pg-shared`, `pg-app`, `pg-ml`, `infra-clients`.
   - Verifikasi `0` `mod.rs` di seluruh repo Rust (`find apps crates xtask -name mod.rs`).
4. Regenerasi `.sqlx/` (`cargo sqlx prepare --workspace`) dan uji `SQLX_OFFLINE=true cargo check --workspace` (`NFR-05`).
5. Regenerasi OpenAPI (`openapi/apiv2.json` & `openapi/admin.json`) dan pastikan 0 drift.
6. Verifikasi penuh stack live & E2E:
   - Rebuild image `garda-apiv2`, `garda-worker-rs`, `garda-ml`, `garda-ml-worker`.
   - Jalankan **2 putaran penuh Playwright E2E** terhadap stack Rust penuh (`cd apps/web && E2E_BASE_URL=http://localhost pnpm e2e`).
   - Jalankan `docker exec garda-apiv2 /usr/local/bin/apiv2 verify-audit` (`valid: true, jumlah_masalah: 0`).
7. **Gate decommission container legacy (`garda-api`, `garda-worker`, `garda-mongodb`):**
   - **HANYA setelah 2 putaran Playwright E2E hijau 100% dan rollback teruji**, pindahkan Go `api`/`worker` dan `mongodb` ke profil legacy di `docker/compose.yaml` & `docker/compose.infra.yaml`, alihkan `/healthz` & `/swagger/*` di `docker/Caddyfile` ke `apiv2`, dan pastikan tidak ada lagi `MONGO_URI` aktif di layanan Rust / `compose.prod.yaml`.
8. Perbarui dokumentasi final: `docs/prd-refactor-rust-architecture.md`, `docs/refactors/README.md`, `docs/tasks-rust/README.md`, dan `docs/tasksml-rust/README.md`.

Guardrails:
- JANGAN hapus `audit_log` atau data produksi saat membersihkan sisa data uji.
- JANGAN matikan container legacy (`garda-api`, `garda-worker`, `garda-mongodb`) sebelum 2 putaran E2E benar-benar lulus 100%!
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Checklist Decommission (Dari PRD §8)
- [x] `scripts/check_apiv2_boundaries.sh`, `scripts/check_ml_boundaries.sh` *(dihapus; digantikan `cargo xtask check-arch`)*
- [ ] `G1LiveDeps` (`http-api/src/live.rs`) & `AdminLiveDeps` (`http-admin/src/live.rs`)
- [ ] `http-api/src/ml_client.rs` & `http-api/src/ml_enrich.rs`
- [ ] 12 file SQL batch di `postgres-primary/src/` (`g1.rs`, `ops_*.rs`, `auth_ops.rs`, `iam_master_ops.rs`, `worker_ops.rs`, `domain.rs`, `audit_tx.rs`, `lib.rs`)
- [ ] 31 trait mati/duplikat (`Fetcher`, `DashboardCache`, `RefresherPort`, `AsyncObjectStore`, `AsyncLockManager`, dll.)
- [ ] 16 crate `crates/contexts/*`, 9 crate `crates/ml/*`, `ml-http`, `http-core`, `http-admin`, adapter terpecah lama, `postgres-primary`
- [ ] Container `garda-api`, `garda-worker`, `garda-mongodb` & volume orphan *(setelah 2× E2E hijau!)*

---

## Perintah Verifikasi

```bash
find apps crates xtask -name mod.rs          # Target: 0 file
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo check -p mlv2 --no-default-features
SQLX_OFFLINE=true cargo check --workspace
cargo test --workspace
cargo deny check
cargo xtask check-arch
# 2 putaran E2E penuh bila stack live aktif:
# (cd apps/web && E2E_BASE_URL=http://localhost pnpm e2e)
# (cd apps/web && E2E_BASE_URL=http://localhost pnpm e2e)
```

---

## Definition of Done (DoD)
- [ ] Root `Cargo.toml` tepat **12 member crate** (atau sesuai finalisasi ADR-01) tanpa duplikasi *(0 `mod.rs` sudah terverifikasi via `find apps crates xtask -name mod.rs` = `0`)*.
- [~] `cargo deny check` (`advisories ok, bans ok, licenses ok, sources ok`) & `cargo xtask check-arch` lulus; sisa `G1LiveDeps`/`AdminLiveDeps`/`ops_*.rs`/`g1.rs` masih dipertahankan sementara hingga cutover penuh route `http-api`/`http-admin` ke `AppState`.
- [~] `cargo clippy --workspace --all-targets -- -D warnings` & `cargo check -p mlv2 --no-default-features` hijau 100%; `SQLX_OFFLINE=true` & `cargo test --workspace` penuh menunggu cutover akhir.
- [ ] 2 putaran penuh Playwright E2E hijau 100% + `verify-audit` `valid: true, jumlah_masalah: 0` *(gate wajib sebelum mematikan `garda-api`, `garda-worker`, `garda-mongodb`)*.
- [~] Status seluruh dokumen `docs/refactors/01–19` mutakhir dan jujur sesuai kondisi kode aktual.

# 14 — Refactor `master` (#04) & `cold-storage` (#13)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 3 (Read Models, Master/CS & IAM) |
| **Requirement ID** | `CTX-04`, `CTX-13` |
| **Jenis PR** | Refactor Arsitektur |
| **Prasyarat** | `06` *(Golden Slice)* |
| **Dapat Paralel Dengan** | `07`–`12` |
| **ADR Terkait** | **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04**, **ADR-06** (atomic `audit_tx`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3, §2.4, §2.5, §5.3 (`CTX-04`, `CTX-13`), §7, §9.3 |
| **Status** | `[~]` Selesai `domain::{master,cold_storage}`, `pg-app/repos/{master,cold_storage}.rs`, `worker/jobs/cold_storage.rs`, & hapus `if let Ok` di `master.rs`/`cold_storage.rs`; cutover route dari `G1LiveDeps` dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/14-refactor-master-and-cold-storage.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-04, CTX-13).

Prasyarat: Golden Slice `06` sudah selesai.

Sumber existing:
- Context lama: `crates/contexts/master` (`MasterRepo`), `crates/contexts/cold-storage`
- SQL lama:
  * `master`: `crates/adapters/postgres-primary/src/{iam_master_ops,g1,ops_secondary}.rs` (pisahkan `master` keluar dari `iam_master_ops.rs`!)
  * `cold-storage`: `crates/adapters/postgres-primary/src/{domain,ops_11_16,ops_secondary}.rs`
- Route lama:
  * `crates/adapters/http-api/src/master.rs` (1× `if let Ok`) + admin master langsung di `crates/adapters/http-admin/src/master.rs` (bila `feature = "admin"`)
  * `crates/adapters/http-api/src/cold_storage.rs` (1× `if let Ok`)

Tujuan PR ini (ikuti pola Golden Slice `06`, tanpa mengubah kontrak API):
1. `crates/domain/src/master.rs` + `master/{domain,ports,service}.rs` (self-named, 0 `axum`/`sqlx`/`redis`):
   - `MasterRepository` + `MasterService` konkret (`#[tracing::instrument]`).
   - Aturan usulan perubahan master (SoD `ajukan → setujui → versi baru`), `delete_komoditas_safe` (FK `409`), `ETag`/`If-Match` optimistic locking pada `/admin/v1/master/langsung/*`.
2. `crates/pg-app/src/repos/master.rs`:
   - Pisahkan seluruh SQL master keluar dari `iam_master_ops.rs`, `g1.rs`, dan `ops_secondary.rs`.
   - **HAPUS seluruh ketergantungan fallback `Option<secondary>` / `secondary: None`!**
   - Pastikan **atomic `audit_tx` dual-actor impersonasi** pada `delete_komoditas_safe`, `decide_perubahan_master_tx`, `bulk_komoditas_action_tx`, dan seluruh CRUD master langsung.
3. `crates/domain/src/cold_storage.rs` + `cold_storage/{domain,ports,service}.rs` (self-named, 0 `axum`/`sqlx`/`redis`):
   - `domain.rs`: kebijakan retensi, validasi transaksi stok (`MASUK`→`tujuan`, `KELUAR`→`asal`, `sumber = 'APLIKASI'`), `Idempotency-Key`, dan manifest arsip.
   - `ports.rs`: `ColdStorageRepository` + `ObjectStorePort` (pakai ulang kontrak port dari `infra-clients[object-storage]`).
   - `service.rs`: `ColdStorageService` konkret (`#[tracing::instrument]`).
4. `crates/pg-app/src/repos/cold_storage.rs`:
   - Pindahkan seluruh SQL cold storage dari `domain.rs`, `ops_11_16.rs`, dan `ops_secondary.rs` (hapus fallback `secondary: None`).
   - Pertahankan `FOR UPDATE` race-condition guard pada transaksi stok keluar, `UNNEST` batch insert `telemetri_suhu` (`ON CONFLICT DO NOTHING` + rollup), dan pengurutan telemetri ASC setelah `LIMIT 48`.
   - Pastikan atomic `audit_tx` dual-actor impersonasi.
5. Siapkan job arsip terjadwal `apps/worker/src/jobs/cold_storage.rs` (panggil `ColdStorageService` via `WorkerState`, hormati `LockKey`).
6. Migrasikan seluruh 24 route `master` (termasuk route `admin` `/admin/v1/master/langsung/*` di balik `feature = "admin"`) dan 7 route `cold-storage` ke `State<AppState>` + `FromRef` dengan `#[deny(deprecated)]` (nol `G1LiveDeps`/`AdminLiveDeps`). Hapus `if let Ok(...)` di `master.rs` dan `cold_storage.rs`.
7. Tulis unit test in-memory di `crates/domain/tests/` (SoD usulan perubahan master, validasi transaksi stok & retensi) dan verifikasi parity Go ↔ Rust + `master.spec.ts` (4/4) & `cold-storage.spec.ts` (4/4) bila stack dev aktif.

Guardrails:
- Jangan hapus `crates/contexts/{master,cold-storage}` sebelum Task `16`.
- Jangan ubah bagian IAM di `iam_master_ops.rs` (dipindah di Task `15`).
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/domain/src/master.rs
  crates/domain/src/master/{domain,ports,service}.rs
  crates/domain/src/cold_storage.rs
  crates/domain/src/cold_storage/{domain,ports,service}.rs
  crates/pg-app/src/repos/{master,cold_storage}.rs
  apps/worker/src/jobs/cold_storage.rs
  ```
- **Kontrak penting wajib dipertahankan:** `ETag`/`If-Match`, `409` FK constraint, `Idempotency-Key` pada `POST /cold-storage/transaksi`, `chk_transaksi_stok_lokasi`, `pembacaan` wrapper pada `POST /telemetri`, `kabupaten_nama` & `stok`/`transaksi`/`telemetri` shape parity.

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah autentikasi/RBAC/users (`15`).
- Tidak mengubah `apps/crawler` atau `pg-ml`.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo test -p domain -p pg-app -p apiv2 -p worker
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] Kontrak port `MasterRepository` & `ColdStorageRepository` serta concrete services (`MasterService`, `ColdStorageService`) tersedia di `crates/domain/src/{master,cold_storage}` tanpa fallback `secondary: None`.
- [ ] Seluruh 24 route `master` & 7 route `cold-storage` bebas `G1LiveDeps`/`AdminLiveDeps` dengan `#[deny(deprecated)]` *(perbaikan `if let Ok` di `http-api/src/{master,cold_storage}.rs` selesai; cutover penuh menunggu Task `16`)*.
- [x] Unit test domain `master` & `cold_storage` (`crates/domain/tests/master_cold_storage.rs`: SoD usulan, ETag mismatch, `MASUK`/`KELUAR`, idempotency, out-of-range suhu) hijau tanpa DB/Redis/Axum.
- [~] Job module `apps/worker/src/jobs/cold_storage.rs` tersedia; verifikasi live parity `master.spec.ts` & `cold-storage.spec.ts` pasca cutover `AppState` tersisa.
- [x] Helper `pg-app/src/repos/{master,cold_storage}.rs` tersedia (tanpa `secondary: None`) & `cargo xtask check-arch` lulus (`[WARN-LEGACY]` tercatat hingga Task `16`).

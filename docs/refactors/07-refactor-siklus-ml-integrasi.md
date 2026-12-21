# 07 — Refactor `siklus` (#17) & Integrasi ML (`#18`) — *Struktur Saja*

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 2 (Core Domain & Jobs) |
| **Requirement ID** | `CTX-17` *(refactor)*, `CTX-18` *(refactor)* |
| **Jenis PR** | **Refactor Murni** *(TANPA mengubah perilaku aturan siklus — fix aturan ada di Task `08`)* |
| **Prasyarat** | `06` *(Golden Slice)* |
| **Dapat Paralel Dengan** | `09`, `10`, `11` |
| **ADR Terkait** | **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04** (concrete service) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3, §2.4, §5.3 (`CTX-17`, `CTX-18`), §7, §9.3 |
| **Status** | `[~]` Selesai fondasi `domain::siklus`, `pg-app/repos/siklus.rs`, & `worker/jobs/{siklus,ml_sync}.rs`; cutover route dari `G1LiveDeps` dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/07-refactor-siklus-ml-integrasi.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-17 refactor, CTX-18 refactor).

PENTING: PR ini adalah **REFACTOR STRUKTUR MURNI**. JANGAN mengubah/menyatukan logika evaluasi aturan siklus maupun perilaku job `ml`/`prediksi` di PR ini — perubahan logika bisnis dilakukan terpisah di Task `08-fix-siklus-single-statemachine.md` agar diff review & rollback bersih!

Prasyarat: Golden Slice `06` (`domain::harga`, `pg-app/repos/harga.rs`, `AppState`) sudah selesai.

Sumber existing:
- Context lama: `crates/contexts/siklus`, `crates/contexts/prediksi` (`MlServiceClient`), `crates/contexts/ml-api`
- SQL lama: `crates/adapters/postgres-primary/src/{g1,ops_17_21,worker_ops}.rs`
- Route lama: `crates/adapters/http-api/src/siklus.rs`, `crates/adapters/http-api/src/ml.rs`
- Worker job lama: `apps/worker/src/lib.rs` (`siklus_evaluasi`, `ml`, `prediksi`)

Tujuan PR ini (ikuti pola Golden Slice `06`):
1. Buat `crates/domain/src/siklus.rs` + `siklus/{domain,ports,service}.rs` (self-named, 0 `axum`/`sqlx`/`redis`):
   - `domain.rs`: tipe entity siklus & status integrasi ML (pindahkan struktur data eksisting tanpa mengubah aturan kalkulasi).
   - `ports.rs`: 1 trait `SiklusRepository` (termasuk optimistic status guard) + 1 trait `MlTriggerPort` (menggabungkan port trigger dari `prediksi::MlServiceClient`).
   - `service.rs`: `SiklusService` konkret dengan `#[tracing::instrument]`.
2. Buat `crates/pg-app/src/repos/siklus.rs`:
   - Pindahkan seluruh query tulis siklus & metadata integrasi ML dari `g1.rs`, `ops_17_21.rs`, dan bagian terkait `worker_ops.rs`.
   - Pastikan query baca `ml_training_cycles` / `ml_predictions` tetap menyaring baris sintetis (selaras Task `01`).
3. Implementasikan adapter `MlTriggerPort` di `crates/infra-clients` (feature `ml-client`, deadline propagation + circuit breaker `503` terisolasi bila `mlv2` down).
4. Migrasikan route `siklus.rs` (3 route) dan route write/trigger `ml.rs` (8 route — pisahkan proyeksi baca murni ke `12` bila terkait `prediksi`/XAI) ke `State<AppState>` + `FromRef` dengan `#[deny(deprecated)]` (nol `G1LiveDeps`).
5. Hubungkan `apps/worker/src/jobs/siklus.rs` dan `apps/worker/src/jobs/ml_sync.rs` ke `WorkerState` memakai `SiklusService` dan `LockKey` kanonis dari Task `02` (perilaku masih sama seperti sebelum PR).
6. Tulis unit test in-memory dasar di `crates/domain/tests/` + wiring test di `apps/apiv2/tests/` & `apps/worker/tests/`, lalu verifikasi parity endpoint `/v1/siklus/*` & `/v1/ml/*` dengan Go `garda-api`.

Guardrails:
- JANGAN satukan 3 aturan siklus divergen di PR ini (tunggu Task `08`).
- JANGAN ubah body/response JSON atau status code endpoint `/v1/siklus/*` dan `/v1/ml/*`.
- JANGAN hapus `crates/contexts/{siklus,ml-api,prediksi}` sebelum Task `16`.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual
- **Route `siklus` (3 route Go):** `GET /v1/siklus/aktif`, `GET /v1/siklus/aturan`, `POST /v1/siklus/evaluasi` (pertahankan parity dengan Go).
- **Route `ml` (8 route Go):** endpoint siklus/freshness/status/trigger/SSE job ML (`/v1/ml/jobs/stream` pertahankan Pub/Sub Redis + fallback heartbeat!).
- **Target File Baru:**
  ```text
  crates/domain/src/siklus.rs
  crates/domain/src/siklus/{domain,ports,service}.rs
  crates/pg-app/src/repos/siklus.rs
  crates/infra-clients/src/ml_client.rs        # impl MlTriggerPort (feature = "ml-client")
  apps/worker/src/jobs/{siklus,ml_sync}.rs
  ```

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah logika evaluasi aturan siklus (`aturan_siklus` / `INFLASI_MTM` — dikerjakan di `08`).
- Tidak mengubah `apps/mlv2` (`17`–`19`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo test -p domain -p pg-app -p infra-clients -p apiv2 -p worker
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] `SiklusRepository` & `MlTriggerPort` didefinisikan di `crates/domain/src/siklus/ports.rs` dan repo filter live (`WHERE NOT is_synthetic`) tersedia di `crates/pg-app/src/repos/siklus.rs`; worker job scaffold tersedia di `apps/worker/src/jobs/{siklus,ml_sync}.rs`.
- [ ] Route `siklus` & `ml` bebas `G1LiveDeps` dengan `#[deny(deprecated)]` *(menunggu cutover penuh `AppState` & Task `16`)*.
- [x] Unit test domain `siklus` (`crates/domain/tests/siklus_statemachine.rs`) hijau tanpa DB/Redis/Axum.
- [ ] Parity Go ↔ Rust `/v1/siklus/*` & `/v1/ml/*` live pasca cutover `AppState` *(kontrak HTTP existing tidak diubah)*.
- [x] Query `latest_live_ml_cycle` (`WHERE NOT is_synthetic`) tersedia di `pg-app/repos/siklus.rs` & `cargo xtask check-arch` lulus (`[WARN-LEGACY]` tercatat hingga Task `16`).

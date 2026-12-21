# 09 — Refactor `ews` (#10) & Evaluator Worker (`#21`)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 2 (Core Domain & Jobs) |
| **Requirement ID** | `CTX-10`, `CTX-21` |
| **Jenis PR** | Refactor + Persiapan Fix Evaluator EWS |
| **Prasyarat** | `06` *(Golden Slice)* |
| **Dapat Paralel Dengan** | `07`, `10`, `11` |
| **ADR Terkait** | **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04**, **ADR-06** (`LockKey` & `JOB_*_OWNER`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3, §2.4, §5.3 (`CTX-10`, `CTX-21`), §7, §9.3 |
| **Status** | `[~]` Selesai `domain::ews`, `pg-app/repos/ews.rs`, & `worker/jobs/ews.rs`; cutover route dari `G1LiveDeps` & integration test SSE dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/09-refactor-ews-and-evaluator.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-10, CTX-21).

Prasyarat: Golden Slice `06` sudah selesai.

Konteks aktual repo:
- Context lama: `crates/contexts/ews` (`AlertStreamBus`, `WebPushSender`)
- SQL lama: `crates/adapters/postgres-primary/src/ops_05_10.rs`, `worker_ops.rs`
- Route lama: `crates/adapters/http-api/src/ews.rs` (12 route, SSE `/v1/ews/stream` lewat Redis Pub/Sub `apiv2:ews:events` + fallback heartbeat)
- Worker job lama: `apps/worker/src/lib.rs` (`ews`, `outbox_relay`)
- Catatan fungsional penting (PRD §5.3 `CTX-10`): pastikan evaluator ambang `aturan_ews` aktual benar-benar bisa diekstrak ke `domain::ews::service`. Jika ditemukan evaluator lama hanya memindai alert yang sudah ada (belum mengevaluasi ambang baru), **jangan campur perubahan perilaku besar di PR refactor ini** — pisahkan menjadi commit/PR lanjutan `09b` atau catat temuan eksplisit dengan unit test!

Tujuan PR ini:
1. Buat `crates/domain/src/ews.rs` + `ews/{domain,ports,service}.rs` (self-named, 0 `axum`/`sqlx`/`redis`):
   - `domain.rs`: rule evaluator engine murni + lifecycle status alert (`BARU`, `DITINDAKLANJUTI`, `DITUTUP`, dll. sesuai skema DB).
   - `ports.rs`: `EwsRepository`, `AlertStreamBus`, `WebPushSender` (output ports aktif saja).
   - `service.rs`: `EwsService` konkret (dipakai bersama oleh HTTP handler `/v1/ews/*` dan worker job `ews`), dengan `#[tracing::instrument]`.
2. Buat `crates/pg-app/src/repos/ews.rs`:
   - Pindahkan seluruh query baca/tulis EWS & outbox `EwsAlertTriggered` dari `ops_05_10.rs` dan `worker_ops.rs`.
   - Pastikan default limit `GET /v1/ews` tetap paritas dengan Go `garda-api` (`132` alert pada `limit=200` / dataset parity — cek angka eksisting di handler).
   - Pastikan `atomic audit_tx` tercatat pada setiap mutasi EWS (termasuk metadata dual-actor impersonasi bila ada `Principal`).
3. Wire `AlertStreamBus` (Redis Pub/Sub `apiv2:ews:events` + fallback heartbeat) dan `WebPushSender` (VAPID, auto-hapus subscription `404`/`410 Gone`) via `crates/infra-clients` (feature `valkey` & `webpush`).
4. Migrasikan seluruh 12 route `/v1/ews*` di `http-api` ke `State<AppState>` + `FromRef` dengan `#[deny(deprecated)]` (nol `G1LiveDeps`). Pertahankan `flush_interval -1` compatibility pada SSE stream & cleanup task saat klien disconnect.
5. Pindahkan loop job EWS & `outbox_relay` terkait ke `apps/worker/src/jobs/ews.rs` menggunakan `WorkerState` + `LockKey` kanonis dari Task `02` + `JOB_EWS_OWNER`.
6. Tulis unit test evaluator & lifecycle alert di `crates/domain/tests/` (tanpa DB/Redis/Axum) dan integration test SSE Pub/Sub + disconnect safety + idempotent consumer `EwsAlertTriggered` (`intervensi`/`siklus`).

Guardrails:
- Jangan ubah kontrak event `EwsAlertTriggered` atau nama channel Redis `apiv2:ews:events`.
- Jangan hapus `crates/contexts/ews` sebelum Task `16`.
- Jangan ubah atau tampilkan isi `.env` (khususnya `VAPID_*`).
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/domain/src/ews.rs
  crates/domain/src/ews/{domain,ports,service}.rs
  crates/pg-app/src/repos/ews.rs
  crates/infra-clients/src/webpush.rs          # feature = "webpush"
  apps/worker/src/jobs/ews.rs
  ```
- **Catatan PR Terpisah (Bila Evaluator Belum Mengevaluasi Ambang Baru):** Verifikasi apakah `worker_ops.rs` hanya membaca alert lama atau sudah mengevaluasi `aturan_ews`. Jika hanya memindai alert lama, catat jelas di deskripsi PR & buat PR follow-up terpisah khusus perbaikan aturan `aturan_ews` (agar tidak melanggar prinsip pemisahan PR refactor vs fix fungsional).

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah aturan bisnis `intervensi` (`10`) atau `siklus` (`08`).
- Tidak menguji pengiriman WebPush ke provider eksternal nyata bila `VAPID_*` kosong (pakai mock server).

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
- [x] Kontrak port `EwsRepository`, `AlertStreamBus`, dan `WebPushSender` selesai di `crates/domain/src/ews/ports.rs`; helper repo tersedia di `crates/pg-app/src/repos/ews.rs` & job module di `apps/worker/src/jobs/ews.rs`.
- [ ] Seluruh 12 route `/v1/ews*` bebas `G1LiveDeps` dengan `#[deny(deprecated)]` *(menunggu cutover penuh `AppState` & Task `16`)*.
- [x] Unit test domain `ews` (`crates/domain/tests/ews_service.rs`: rule evaluator + event emission + scope filter) hijau tanpa DB/Redis/Axum.
- [ ] Parity Go ↔ Rust `/v1/ews*` + test SSE Pub/Sub reconnect & disconnect safety pasca cutover `AppState`.
- [~] Fondasi `pg-app/repos/ews.rs` selesai dan `cargo xtask check-arch` lulus (`[WARN-LEGACY]` tercatat hingga Task `16`); pemindahan penuh SQL `ops_05_10.rs`/`worker_ops.rs` menunggu cutover route.

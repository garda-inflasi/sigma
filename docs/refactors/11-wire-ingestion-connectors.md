# 11 — Wire `ingestion-connectors` & Refactor `ingestion` (#05)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 2 (Core Domain & Jobs) |
| **Requirement ID** | `CTX-05` |
| **Jenis PR** | Refactor + Wire Fungsional Konektor Nyata |
| **Prasyarat** | `06` *(Golden Slice)* |
| **Dapat Paralel Dengan** | `07`, `09`, `10` |
| **ADR Terkait** | **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04**, **ADR-06** (`LockKey` & `JOB_INGESTION_OWNER`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §1.1, §2.3, §2.4, §5.3 (`CTX-05`), §7, §9.3 |
| **Status** | `[~]` Selesai `domain::ingestion`, `infra-clients[ingestion]`, `pg-app/repos/ingestion.rs`, wiring `apps/worker`, & hapus stub `ops_05_10.rs`; cutover route dari `G1LiveDeps` dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/11-wire-ingestion-connectors.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-05).

Prasyarat: Golden Slice `06` dan `infra-clients` (`05`) sudah selesai.

Temuan aktual repo (terverifikasi):
- `crates/adapters/ingestion-connectors` saat ini **hanya ada di `[dev-dependencies]` `apps/apiv2/Cargo.toml`** — tidak di-wire ke binary produksi mana pun!
- `crates/adapters/postgres-primary/src/ops_05_10.rs:295` memiliki catatan stub `"menunggu konektor ingestion-connectors"`.
- `crates/contexts/ingestion` memiliki trait duplikat/spekulatif `Fetcher` (0 impl) di samping `SumberDataRepo` dan `Connector`.

Tujuan PR ini:
1. Buat `crates/domain/src/ingestion.rs` + `ingestion/{domain,ports,service}.rs` (self-named, tanpa `mod.rs`, 0 `axum`/`sqlx`/`redis`):
   - `domain.rs`: validasi payload eksternal, deduplikasi, idempotency key, aturan status run ingestion.
   - `ports.rs`: `IngestionRepository` + `ConnectorPort` (**HAPUS trait duplikat `Fetcher`** — satukan seluruh perilaku fetch ke `ConnectorPort`!).
   - `service.rs`: `IngestionService` konkret (orkestrasi tarik data, retry/backoff policy, pencatatan bronze→silver, `CancellationToken` awareness, `#[tracing::instrument]`).
2. Buat `crates/pg-app/src/repos/ingestion.rs`:
   - Pindahkan seluruh query `sumber_data`, `data_mentah`, `pemetaan_sumber`, `harga_eksternal`, `cuaca_harian`, `inflasi_bulanan`, dan status run ingestion dari `ops_05_10.rs`, `ops_ingestion_medallion.rs` *(khusus bagian non-ML `sumber_data`/operasional; writer medallion ML murni tetap di `pg-ml/src/medallion.rs`!)*, dan `worker_ops.rs`.
   - Pastikan **atomic `audit_tx` dual-actor impersonasi** pada mutasi sumber data & trigger manual.
   - Hapus catatan stub `"menunggu konektor ingestion-connectors"`.
3. Wire `crates/adapters/ingestion-connectors` ke `crates/infra-clients/src/ingestion_connectors.rs` (di balik feature `ingestion = ["dep:domain", ...]`) untuk konektor `pihps`, `bmkg`, `bps` (`BPS_API_KEY` env-only `SecretString`), `bapanas`, dan `openweather` — pertahankan rate limit per host, `robots.txt`, retry exponential backoff, circuit breaker, dan SSRF guard.
4. Hubungkan `infra-clients[ingestion]` ke:
   - `apps/worker/src/jobs/ingestion.rs` (`WorkerState`, hormati `LockKey` kanonis, `JOB_INGESTION_OWNER`, dan `INGEST_SCHEDULER=on|off`),
   - `apps/apiv2` (`AppState` untuk trigger manual `/v1/sumber-data*` & **7 route** `/v1/sumber-data` bebas `G1LiveDeps` dengan `#[deny(deprecated)]`).
   *(Pastikan `apps/mlv2` TIDAK mengaktifkan feature `ingestion` sehingga tetap steril dari `domain`!)*
5. Tulis unit test & integration test:
   - Unit test `domain::ingestion` (deduplikasi, idempotency, anti-double-run) tanpa DB/HTTP.
   - Integration test dengan mock HTTP server untuk minimal 1–2 konektor (`pihps`/`bps`) + bukti redaksi `BPS_API_KEY` di JSON log + SSRF guard menolak IP privat/loopback bila aktif.
   - Verifikasi Playwright `sumber-data.spec.ts` (5/5 hijau) bila stack dev aktif.

Guardrails:
- JANGAN aktifkan `ingestion` di `default` features `crates/infra-clients`.
- JANGAN hapus `crates/contexts/ingestion` atau `crates/adapters/ingestion-connectors` sebelum Task `16`.
- Jangan ubah atau tampilkan isi `.env` (khususnya `BPS_API_KEY`).
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/domain/src/ingestion.rs
  crates/domain/src/ingestion/{domain,ports,service}.rs
  crates/pg-app/src/repos/ingestion.rs
  crates/infra-clients/src/ingestion_connectors.rs   # feature = "ingestion"
  apps/worker/src/jobs/ingestion.rs
  ```
- **Trait dihapus dari jalur baru:** `Fetcher` (disatukan ke `ConnectorPort`).
- **Stub dihapus:** catatan `"menunggu konektor ingestion-connectors"` di `ops_05_10.rs:295`.

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah writer Parquet S3 `apps/crawler` Python.
- Tidak mengubah `pg-ml/src/medallion.rs` (`17`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features    # Pastikan mlv2 TIDAK menarik domain via feature ingestion
cargo test -p domain -p pg-app -p infra-clients -p apiv2 -p worker
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] `IngestionRepository` & `ConnectorPort` terdefinisi di `crates/domain/src/ingestion/ports.rs`, adapter `HttpIngestionConnector` ter-wire di `crates/infra-clients/src/ingestion_connectors.rs` (`feature = "ingestion"`, `default = []`), dan dipakai `apps/worker/src/jobs/ingestion.rs`; trait duplikat `Fetcher` tidak ada di jalur baru.
- [ ] Seluruh 7 route `/v1/sumber-data*` bebas `G1LiveDeps` dengan `#[deny(deprecated)]` *(menunggu cutover penuh `AppState` & Task `16`)*.
- [x] Unit test domain `ingestion` (`crates/domain/tests/ingestion_service.rs`: dedup, idempotency, anti-double-run) hijau tanpa DB/Redis/Axum.
- [~] Guard redaksi `BPS_API_KEY` (`SecretString`) & SSRF guard tersedia di `ingestion-connectors`; integration test mock HTTP + `sumber-data.spec.ts` menunggu cutover route.
- [x] Stub `"menunggu konektor ingestion-connectors"` di `ops_05_10.rs` dihapus & `cargo xtask check-arch` + `cargo check -p mlv2 --no-default-features` lulus.

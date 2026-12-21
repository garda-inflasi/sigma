# 05 — Sumber Data & Engine Ingestion (Medallion + Konektor)

**Gelombang:** G3 (integrasi eksternal)
**Sumber Go:** `apps/api/internal/sumber-data/*`, `apps/api/internal/ingestion/{domain,engine,connector,repository}`
**PRD / TODO Existing:** [05-sumber-data.md](../todos/05-sumber-data.md), [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md), [apps/api/README.md §7](../../apps/api/README.md)
**Bounded Context & Adapter Rust:** `crates/contexts/ingestion`, `crates/adapters/http-api/src/sumber_data/`, `crates/adapters/ingestion-connectors`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/sumber-data`:

| Method | Path | Izin | Batas / Timeout | Catatan |
| ------ | ---- | ---- | --------------- | ------- |
| `GET` | `/sumber-data` | `sumber.lihat` | `64 KB / 10s` | Daftar katalog sumber data + timestamp sukses terakhir |
| `GET` | `/sumber-data/pipeline` | `sumber.lihat` | `64 KB / 10s` | Status medallion pipeline (bronze/silver/gold) |
| `GET` | `/sumber-data/:id` | `sumber.lihat` | `64 KB / 10s` | Detail konfigurasi sumber (tanpa secret API key!) |
| `GET` | `/sumber-data/:id/eksekusi` | `sumber.lihat` | `64 KB / 10s` | Riwayat eksekusi sumber |
| `GET` | `/sumber-data/:id/sampel` | `sumber.lihat` | `64 KB / 10s` | Sampel data mentah (bronze `data_mentah`) |
| `POST` | `/sumber-data/bulk` | `sumber.kelola` | `256 KB / 15s` | Aksi massal (aktif/nonaktif dll.) |
| `POST` | `/sumber-data/:id/jalankan` | `sumber.kelola` | `64 KB / 15s` | Picu run ingestion asinkron (`202 Accepted` bila background) |

---

## 2. Konektor & Engine Ingestion

Konektor yang tersedia di repo Go (`apps/api/internal/ingestion/connector/`):
- `pihps` (`SRC-BI`) — harga pangan harian
- `bmkg` (`SRC-BMKG`) — prakiraan cuaca adm4
- `bps` (`SRC-BPS`) — inflasi bulanan & andil inflasi (wajib `BPS_API_KEY` dari env, tidak boleh disimpan di DB)
- `bapanas` — stub/konektor tambahan bila diaktifkan
- `openweather` — stub/konektor tambahan bila diaktifkan

Prinsip `Fetcher` & engine:
- Pembatasan laju per host, cek `robots.txt`, retry dengan exponential backoff, dan circuit breaker.
- Simpan payload mentah ke **bronze** (`data_mentah`), normalisasi via `pemetaan_sumber` ke **silver** (`harga_eksternal`, `cuaca_harian`, `inflasi_bulanan`, `andil_inflasi`).
- **Gold** adalah materialized view `gold_harga_harian` (di-refresh oleh worker/refresher).
- Baris tak terpetakan dicatat di `eksekusi_sumber.ringkasan`.
- **Anti run ganda:** Pertahankan indeks unik satu run `BERJALAN` per sumber; saat graceful shutdown, batalkan run aktif lalu catat statusnya.
- **Anti-SSRF:** Validasi URL sumber eksternal & tolak IP private/loopback/metadata cloud di `Fetcher`.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **05.1 — Domain & Use Case (`crates/contexts/ingestion`)** *(SSRF guard, anti-double-run, parser `pihps`/`bmkg`/`bps` lulus fixture Go asli)*
  - Trait `Connector` (merancang request + parse respons defensif), `Fetcher`, `IngestionRepo`, `SumberDataRepo`, `AuditWriter`.
  - Entity: `SumberData`, `EksekusiSumber`, `DataMentah`, `PemetaanSumber`, `PipelineStatus`.
  - Use case list/get/pipeline/eksekusi/sampel/bulk/jalankan + engine orkestrasi bronze → silver.
  - Unit test engine dengan fake `Fetcher` (tidak ada panggilan internet).
- [x] **05.2 — Adapter Data & Konektor** *(PG bronze→silver `PgMedallionOps` & crate `ingestion-connectors` selesai: rate limit/host, `robots.txt`, backoff retry, CB 3-state, SSRF guard, `CancellationToken`, `pihps`/`bmkg`/`bps`/`bapanas`/`openweather` env-only `SecretString`)*
  - `crates/adapters/ingestion-connectors`: `Fetcher` (`reqwest` + rate limit per host + `robots.txt` + retry backoff + circuit breaker + SSRF guard).
  - Port konektor `pihps`, `bmkg`, `bps` (serta kerangka `bapanas`, `openweather`) dikunci dengan fixture `testdata` yang sama dari Go.
  - `postgres-primary`: repository katalog, bronze, silver, `pemetaan_sumber`, dan cek indeks unik run `BERJALAN`.
- [x] **05.3 — DTO & Error Mapping (`http-api/src/sumber_data/`)** *(GET katalog live siap)*
  - DTO katalog, pipeline, eksekusi, sampel mentah, bulk, response `202 Accepted` jalankan.
  - Error mapping: run sudah berjalan (`409`), konektor tidak tersedia (`400`/`501`), upstream gagal.
- [x] **05.4 — Route & Handler** *(seluruh 7 route `/v1/sumber-data*` **LIVE** terhadap PostgreSQL; `jalankan` mengembalikan `202 Accepted` / `409 Conflict` anti-double-run)*
  - Registrasi 7 endpoint `/sumber-data*` di `RoutePolicy` dengan guard `sumber.lihat` / `sumber.kelola`.
  - Propagasi `CancellationToken` untuk graceful shutdown run yang dipicu API.
- [x] **05.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **05.6 — Test & Parity Verification** *(parser fixture Go `pihps`/`bmkg`/`bps` + `sumber_data_anti_double_run_and_bps_key_redaction_pg` **lulus live** (`uq_eksekusi_sumber_berjalan` 2 trigger konkuren → tepat 1 sukses, `BPS_API_KEY` teredaksi di `Debug`); Playwright `sumber-data.spec.ts` belum)*
  - Test seluruh parser konektor menggunakan fixture existing tanpa akses internet.
  - Integration test anti run ganda (dua pemicu paralel → hanya satu `BERJALAN`).
  - Test redaksi log agar `BPS_API_KEY` tidak pernah muncul di log/respons.
  - E2E Playwright: `sumber-data.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 7 endpoint `/sumber-data` paritas dengan Go `apps/api`. *(7/7 route PG live + `ingestion-connectors` SSRF/robots/CB + worker `ingestion` WIB + `gardactl ingest`; uji crawl portal eksternal riil & Playwright `sumber-data.spec.ts` belum)*
- [x] Parser `pihps`, `bmkg`, `bps` lulus 100% atas fixture Go existing (`grid_kota.json`, `prakiraan_banda_aceh.json`, `inflasi_mtm_2025.json`).
- [x] Penjadwal cron per sumber (`INGEST_SCHEDULER=on`) tetap berada di worker ([21-worker-cli-migrasi.md](21-worker-cli-migrasi.md)), tidak di `apiv2` HTTP loop. *(job `ingestion` WIB aktif di `garda-worker-rs`, default `scheduler_enabled: false` bila `INGEST_SCHEDULER` belum `on`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/ingestion` (domain murni bebas I/O): entity medallion (`SumberData`, `EksekusiSumber`, `DataMentah`, `PipelineStatus`), `ensure_no_active_run`, `ssrf::validate_external_url` (tolak loopback, privat, link-local, metadata cloud, `file://`), dan parser defensif `parse_pihps_grid`, `parse_bmkg_forecast`, `parse_bps_datacontent`.
  - Integration test `ingestion_parsers_match_existing_go_testdata_fixtures` lulus langsung membaca **fixture Go asli** di `apps/api/internal/ingestion/connector/{pihps,bmkg,bps}/testdata/*.json` (termasuk skip sel rusak `"-"`, `null`, `"abc"`, `"999.999.999"` pada PIHPS).
  - `crates/adapters/http-api/src/sumber_data.rs`: seluruh 7 route `/v1/sumber-data*` (`bulk` = `256 KB / 15s`, `jalankan` = `64 KB / 15s`) + OpenAPI.
- **Pembaruan 2026-12-20 (batch live 05–10):**
  - `crates/adapters/postgres-primary/src/ops_05_10.rs` (`PgOps0510`) + `redact_config_json` (menyamarkan key `secret`/`api_key`/`token`/`password`/`credential` pada konfigurasi sumber).
  - Live verified (`200`): `GET /v1/sumber-data`, `/pipeline`, `/{id}`, `/{id}/eksekusi`, `/{id}/sampel`.
  - `POST /v1/sumber-data/bulk` (enum `SEHAT`/`TERTUNDA`/`GAGAL`/`DIJEDA`/`BELUM_AKTIF` + `record_audit_tx`) & `POST /v1/sumber-data/{id}/jalankan` (`202 Accepted`, anti run ganda `uq_eksekusi_sumber_berjalan` → `409 Conflict`) live.
- **Pembaruan 2026-12-21 (adapter eksternal & medallion):**
  - Crate baru `crates/adapters/ingestion-connectors`: `ConnectorKind::{Pihps, Bmkg, Bps, Bapanas, OpenWeather}`, `ConnectorConfig` (`BPS_API_KEY`/`OPENWEATHER_API_KEY` env-only `SecretString`, redacted `Debug`), `validate_outbound_url` (SSRF guard, `redirect::Policy::none()`), `RobotsRules`, rate limit per host, exponential backoff retry + `CancellationToken`, dan 3-state `CircuitState`. Unit test SSRF, robots, redaksi secret, dan CB lulus.
  - `crates/adapters/postgres-primary/src/ops_ingestion_medallion.rs` (`PgMedallionOps`): writer bronze→silver (`write_bronze_raw`, `lookup_pemetaan_sumber`, `upsert_harga_eksternal`, `upsert_cuaca_harian`, `upsert_inflasi_bulanan`).
- **Pembaruan 2026-12-21 (worker `ingestion` WIB & CLI `gardactl`):**
  - Job `ingestion` ber-advisory lock (zona waktu WIB `UTC+7`, gated oleh `INGEST_SCHEDULER=on`) aktif & live `status=ok` (`8` sumber) di `garda-worker-rs`.
  - `apiv2 gardactl ingest {daftar|pemetaan|konfigurasi}` live terverifikasi.
- **Belum selesai / menyusul:**
  - Uji crawl portal eksternal riil (`INGEST_SCHEDULER=on`), test redaksi `BPS_API_KEY` end-to-end dengan upstream, & E2E Playwright `sumber-data.spec.ts`.

# 18 — Integrasi ML (PostgreSQL Hot Serving, Redis, S3 Parquet, Pengaya `ml` & `X-Garda-Data-Env`)

**Gelombang:** G3 (tanpa MongoDB — stack seragam **PostgreSQL + Redis/Valkey + S3/MinIO**)
**Sumber Go:** `apps/api/internal/ml/{domain,usecase,repository,delivery,dto,routes}`, `apps/api/pkg/middleware/dataenv.go`, `apps/api/pkg/response/response.go`
**PRD / TODO Existing:** [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md), [05-sumber-data.md](../todos/05-sumber-data.md), [11-prediksi-xai.md](../todos/11-prediksi-xai.md), [23-mlv2-data-dan-medallion.md](../tasksml-rust/23-mlv2-data-dan-medallion.md)
**Bounded Context & Adapter Rust:** `crates/contexts/ml`, `crates/adapters/{postgres-primary,redis,object-store}`, `crates/adapters/http-api/src/ml/`, `crates/adapters/http-core` (hook `DataEnv` & pengaya)

> **Keputusan Arsitektur:** `apps/apiv2` **tidak menggunakan MongoDB**. Seluruh pembacaan siklus ML, freshness crawler, prediksi, XAI, dan sinyal EWS diambil dari **Redis (`epoch` cache & Pub/Sub SSE) → PostgreSQL hot serving (window 30–90 hari, `JSONB`, partisi bulanan)**, sedangkan histori arsip jangka panjang dibaca dari **S3/MinIO (Parquet zstd)** bila diminta.

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/ml`:

| Method | Path | Izin | Sumber Data | Catatan |
| ------ | ---- | ---- | ----------- | ------- |
| `GET` | `/ml/cycles` | `prediksi.lihat` | Redis → PG `ml_training_cycles` | Daftar siklus pipeline ML (+ arsip S3 Parquet bila di luar hot window) |
| `GET` | `/ml/cycles/:cycle_id` | `prediksi.lihat` | Redis → PG `ml_training_cycles` | Detail siklus pipeline ML |
| `GET` | `/ml/freshness` | `sumber.lihat` | Redis → PG `crawl_runs` | Kesegaran sumber data crawler & pipeline |
| `GET` | `/ml/jobs` | `sumber.lihat` | PG + kontrol `:8092` | Daftar job crawler/pipeline |
| `GET` | `/ml/jobs/stream` | `sumber.lihat` | Redis Pub/Sub / control `:8092` | **SSE stream** progres job (tanpa timeout pendek L3) |
| `GET` | `/ml/jobs/:id` | `sumber.lihat` | PG + kontrol `:8092` | Detail status job |
| `POST` | `/ml/crawler/run` | `sumber.kelola` atau `model.kelola` | HTTP trigger crawler | Trigger crawler eksternal (`202 Accepted`) |
| `POST` | `/ml/pipeline/run` | `model.kelola` atau `sumber.kelola` | HTTP trigger `mlv2:8092/run` | Trigger pipeline ML (`202 Accepted`) |

---

## 2. Komponen Lintas-Modul yang Wajib Diperhatikan

1. **Hot / Warm / Cold Serving (Tanpa MongoDB):**
   - **Redis (`ml:latest:*`, `ml:freshness`, `ml:forecast:{kom}:{kab}`):** cache snapshot siklus terbaru yang diinvalidasi memakai **`epoch`** saat `mlv2` mempromosikan siklus baru + **Pub/Sub** event SSE.
   - **PostgreSQL (`primary_db`):** window aktif **30–90 hari** (tabel berpartisi bulanan + kolom `JSONB` untuk `faktor[]` XAI dan `kurva[]` P10/P50/P90). JOIN langsung dengan `kabupaten`, `komoditas`, `CakupanPeran`, dan `ews_alert`.
   - **S3/MinIO (`Parquet` zstd):** arsip permanen `dt=YYYY-MM-DD/cycle_id=.../*.parquet` & `manifests/active.json` (baca historis > 90 hari lewat `crates/adapters/object-store`).
   - **Graceful degradation:** Jika Redis mati, fallback langsung ke PostgreSQL. Jika layanan `mlv2` kontrol (`:8092`) atau S3 arsip sedang down, endpoint baca dari PostgreSQL tetap `200 OK`, dan hanya endpoint trigger/arsip yang mengembalikan `503`.

2. **Middleware Pengaya `ml` & Filter `X-Garda-Data-Env`:**
   - Di Go (`registry.go`), `mlRoutes.Register` dipasang **paling awal** agar middleware `Pengaya` berlaku untuk seluruh route berikutnya.
   - Membaca header `X-Garda-Data-Env` atau query `data_env` (`staging`/`demo` vs `prod`/`real`/`production`) dan memantulkannya di header respons `X-Garda-Data-Env` + field JSON `data_env`.
   - Saat mode `prod` aktif, jalankan penyaring `SaringDemoData` (aman-panic: bila gagal menyaring, jangan jatuhkan respons).
   - Saat endpoint sukses (`200 OK`) dan terdaftar di daftar pengaya, tambahkan field `ml` berdampingan dengan `data` **tanpa mengubah isi `data`**, dan gagal/timeout bacaan ML tidak pernah menggagalkan respons utama.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **18.1 — Domain & Use Case (`crates/contexts/ml-api`)** *(`saring_demo_data`, `attach_ml_enrichment`, tanpa MongoDB)*
  - Entity: `MlCycle`, `Freshness`, `MlJob`, `DataEnvMode` (`Staging` | `Prod`).
  - Logika murni `saring_demo_data` dan penyusun blok lampiran `ml` per route.
  - Port outbound: `MlServingRepo`, `MlCache`, `MlArchiveReader`, `MlRunnerClient`, `AuditWriter`.
- [x] **18.2 — Adapter Data (`postgres-primary`, `redis`, `object-store`)** *(PG live, `object-store-adapter` R2 + `read_parquet_archive_summary`, `MlServiceClient` control plane `mlv2:8092/run`, Redis Pub/Sub subscriber reconnect-safe `apiv2:ml:jobs`, 0 MongoDB; uji query arsip Parquet R2 >90 hari live opsional)*
  - `postgres-primary`: query SQLx `ml_training_cycles`, `ml_predictions`, `ml_xai_explanations`, `ml_inflasi_signals`, `ml_ews_signals`, `crawl_runs`, `region_clusters` (tanpa driver MongoDB).
  - `redis`: cache snapshot berbasis `epoch` + subscriber Pub/Sub untuk `/ml/jobs/stream`.
  - `object-store`: pembaca opsional `manifests/active.json` & arsip Parquet S3 untuk histori di luar hot window.
  - HTTP client trigger crawler & pipeline (`mlv2:8092/run`) dengan deadline propagation & SSRF-safe base URL dari env.
- [x] **18.3 — DTO & Error Mapping (`http-api/src/ml/`)**
  - DTO untuk seluruh 8 endpoint + format event SSE `/jobs/stream` (tetap kompatibel dengan kontrak JSON Go/UI).
- [x] **18.4 — Route, Handler & Middleware Pengaya** *(8/8 route live wired; `POST /crawler/run` & `/pipeline/run` → `MlServiceClient` control plane (`202` / isolated `503`); `ml_enrich_middleware` aktif lintas route di `http-api`)*
  - Registrasi 8 endpoint di `RoutePolicy` (khusus `/ml/jobs/stream`: mode SSE tanpa timeout 10s).
  - Pasang layer `DataEnv` + `PengayaML` secara eksplisit di `http-core` / `http-api` (tidak bergantung pada urutan `Register` implisit).
- [x] **18.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **18.6 — Test & Parity Verification** *(paritas 1:1 `cycles`/`freshness` Go↔Rust, `ml_enrich_middleware` `prod`/`staging`, Redis Pub/Sub `apiv2:ml:jobs` → SSE `/v1/ml/jobs/stream`, disconnect cleanup, Redis-down fallback, warm cache `< 1ms`, & 0 MongoDB lulus; uji R2 Parquet >90d & Playwright belum)*
  - Integration test dengan Postgres + Redis + MinIO (`testkit`): verifikasi `cycles`, `freshness`, `jobs`, cache `epoch`, dan pengaya lampiran `ml`.
  - Test `X-Garda-Data-Env: prod` membuang baris bertanda DEMO dari `data`.
  - Test Redis down & `mlv2:8092` down: endpoint baca utama (`/v1/harga`, `/v1/dashboard/eksekutif`, `/v1/ml/cycles`) tetap `200 OK`.

---

## 4. Acceptance Criteria

- [x] Seluruh 8 endpoint `/v1/ml` paritas kontrak JSON dengan Go `apps/api` tanpa satu pun crate MongoDB di `Cargo.lock`. *(8/8 route live, `cycles` & `freshness` diselaraskan ke object shape Go 1:1, SSE `/jobs/stream` & `POST /pipeline/run` → `mlv2:8092` live, dan zero MongoDB diverifikasi `check_apiv2_boundaries.sh`)*
- [x] Cache Redis berbasis `epoch` menyajikan lampiran `ml` < 1–5 ms setelah siklus baru dipromosikan `mlv2`. *(diverifikasi live: warm Redis cache `GET /v1/dashboard/eksekutif` = `0.72ms`, `GET /v1/dashboard/operasional/kpi` = `0.84ms`, dengan `ml_enrich_middleware` aktif lintas route)*
- [x] Gangguan pada Redis, S3 arsip, atau `mlv2:8092` tidak pernah menjatuhkan respons endpoint utama PostgreSQL. *(terverifikasi live: `POST /v1/ml/pipeline/run` → `503`, `GET /v1/kpi` & `/v1/master/komoditas` tetap `200`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/ml-api` (domain murni bebas I/O, tanpa MongoDB): `DataEnvMode`, `MlCycleSummary`, `saring_demo_data` (hapus baris `is_demo`/`demo`/`staging` saat mode `prod`), dan `attach_ml_enrichment` (tambah `ml` tanpa mengubah `data`).
  - `crates/adapters/http-api/src/ml.rs`: 8 endpoint `/v1/ml/*` (`GET /v1/ml/jobs/stream` dengan `is_streaming: true`, `text/event-stream`, `x-accel-buffering: no`, `x-streaming: true` di OpenAPI).
  - Integration test SSE `/v1/ml/jobs/stream` lulus.
- **Pembaruan 2026-12-20 (batch live 17–21):**
  - **6/6 GET/SSE live verified (`200`)** tanpa MongoDB: `/v1/ml/cycles`, `/cycles/{cycle_id}` (`C20261220T15Z-SHADOW`), `/freshness`, `/jobs`, `/jobs/{id}` (`SHADOW-20261220T154129Z`), dan `/jobs/stream` (SSE `text/event-stream`).
- **Pembaruan 2026-12-21 (control plane ML, S3 Parquet reader, & middleware pengaya):**
  - `crates/adapters/http-api/src/ml_enrich.rs` (`ml_enrich_middleware`): dipasang di `build_api_router()`, menjalankan `saring_demo_data` saat `X-Garda-Data-Env: prod`, dan menambahkan `"ml": { "engine": "mlv2-rust", "filtered_demo": bool }` + `"data_env"` tanpa mengubah isi `"data"`.
  - `POST /v1/ml/{crawler,pipeline}/run` di-wire ke `MlServiceClient` control plane (`mlv2:8092/run`) dengan propagasi deadline + circuit breaker.
  - `crates/adapters/object-store`: ditambahkan `read_parquet_archive_summary(key, max_rows)` (`arrow-array` + `parquet`) untuk pembacaan arsip dingin S3 > 90 hari.
  - Verified di `external_adapters_and_ml_enrich.rs` & live smoke test (`prod` vs `staging` di `/v1/master/komoditas`, `POST /v1/ml/pipeline/run` → `503`, `GET /v1/kpi` tetap `200`).
- **Pembaruan 2026-12-21 (Redis Pub/Sub SSE progres job ML):**
  - `GET /v1/ml/jobs/stream` diupgrade menjadi SSE streaming nyata (`broadcast` + `mpsc` + `out_tx.closed()` leak-free + keep-alive heartbeat 15s fallback saat Redis down) yang disuplai oleh `spawn_pubsub_bridge` pada channel `apiv2:ml:jobs` (terikat `CancellationToken` di `apps/apiv2/src/main.rs`).
  - `trigger_control` (`POST /v1/ml/{crawler,pipeline}/run`) turut menerbitkan event `QUEUED` ke `apiv2:ml:jobs` saat menerima `202`.
  - Live E2E `garda-apiv2`: `PUBLISH apiv2:ml:jobs '{"job_id":"LIVE_ML_JOB_E2E","status":"RUNNING"}'` diterima langsung sebagai `event: ml_job` di `/v1/ml/jobs/stream`.
- **Pembaruan 2026-12-21 (paritas shape `cycles`/`freshness` 1:1 Go ↔ Rust):**
  - `GET /v1/ml/cycles` diselaraskan ke `{items, limit: 50, page: 1, tersedia, total}` dan `GET /v1/ml/freshness` diselaraskan ke `{cycle_id, cycle_timestamp, dihitung_pada, ringkasan, siklus, sinyal_sumber, sumber: "postgres_redis_s3", sumber_data, tersedia}`; keduanya lulus parity test 1:1 Go `garda-api` ↔ Rust `garda-apiv2`.
- **Belum selesai / menyusul:**
  - Uji end-to-end query arsip Parquet R2 > 90 hari & E2E Playwright.

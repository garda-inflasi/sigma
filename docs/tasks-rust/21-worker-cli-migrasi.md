# 21 — Worker, CLI (`gardactl`), Migrasi/Seeder, Strangler Fig & Cutover

**Gelombang:** G5 (tahap akhir setelah seluruh modul HTTP G1–G4 paritas penuh)
**Sumber Go:** `apps/api/cmd/{worker,gardactl,migrate,seed}`, `apps/api/pkg/{worker,gardactl,seedkit}`, `docker/Caddyfile`, `docker/compose.yaml`
**Referensi:** [apps/api/README.md §1 & §6](../../apps/api/README.md), [DEPLOYMENT.md](../DEPLOYMENT.md)
**Binary Rust:** `apps/worker` (job scheduler + outbox relay), subcommand CLI di `apps/apiv2` (`migrate`, `seed`, `openapi`, `healthcheck`), opsional `apps/gardactl`

---

## 1. Transactional Outbox & Background Jobs (`apps/worker`)

Semua job dibungkus **PostgreSQL advisory lock** (`pg_try_advisory_xact_lock` per nama job) sehingga aman dijalankan multi-instance atau berdampingan sementara dengan worker Go. Interval diatur lewat env (`JOB_<NAMA>_INTERVAL`; `off` mematikan).

Daftar job existing (`apps/api/pkg/worker/register_*.go`) + job baru blueprint:

| Nama Job | Interval Bawaan | Tanggung Jawab |
| -------- | --------------- | -------------- |
| `outbox_relay` *(baru v2)* | `5s` (atau LISTEN/NOTIFY) | Kirim event outbox (`EwsAlertTriggered` → `intervensi`/`siklus`, dsb.) secara at-least-once + consumer idempoten |
| `dashboard_refresh` | `5m` | `REFRESH MATERIALIZED VIEW CONCURRENTLY` (`agregat_harga_harian`, `mv_heatmap_harga`, `mv_kpi_operasional`, `gold_harga_harian`) + naikkan `epoch` cache Redis |
| `kpi_hitung` | `1h` | Hitung ulang KPI (`JOB_KPI_HITUNG_BULAN=2`) |
| `siklus_evaluasi` | `5m` | Evaluasi aturan siklus ekonomi otomatis (`aturan_siklus`) |
| `auth_pembersihan` | `1h` | Bersihkan log login (`90d`), token reset (`7d`), sesi lama (batch `1000`) |
| `audit_partisi` | `24h` | Buat `AUDIT_PARTISI_KE_DEPAN=3` partisi bulanan ke depan + jalankan retensi arsip bila `AUDIT_RETENSI_BULAN` & `AUDIT_ARSIP_DIR` diisi |
| `audit_verifikasi` | `24h` | Verifikasi ulang rantai hash SHA-256 `audit_log` (berbagi kunci pemeliharaan dengan `audit_partisi`) |
| `ews` | sesuai env | Rule engine berkala EWS & pengiriman notifikasi |
| `ingestion` | cron WIB (`INGEST_SCHEDULER=on`) | Daemon penjadwal per sumber (`sumber_data.jadwal_cron`) |
| `ml` / `prediksi` | sesuai env | Sinkronisasi status job ML / refresh prediksi |

CLI & Ops `apps/worker`:
- `worker` (jalankan scheduler + ops server `:9092` dengan `/healthz`, `/readyz`, `/metrics`)
- `worker list` (cetak daftar job & interval efektif)
- `worker run <job>` (jalankan satu putaran berlock)
- `worker verifikasi-arsip <manifest.json>` (verifikasi arsip audit offline tanpa DB)

> **Satu pemilik:** Saat `apps/worker` aktif, pastikan `API_BACKGROUND_JOBS=false` disetel pada `apps/apiv2` agar tidak terjadi eksekusi ganda.

---

## 2. Migrasi, Seeder & Utilitas `gardactl`

- **Single migration runner:** Selama masa transisi Go v1 ↔ Rust v2, **`db/migrations` (goose)** tetap satu-satunya sumber migrasi. Subcommand `apiv2 migrate [--dry-run]` dan `apiv2 seed --profile {system|bootstrap|demo}` memakai advisory lock & menolak profil `demo` saat `APP_ENV=production`.
- **Port seeder (`apps/apiv2/src/seeds.rs`):** Hanya dipindahkan setelah `cmd/seed` Go tidak lagi dipakai. Wajib idempoten (upsert, dijalankan dua kali jumlah baris sama) dan deterministik.
- **Utilitas `gardactl` (`apps/apiv2` subcommand atau binary `apps/gardactl`):**
  - `ingest pemetaan` & `ingest konfigurasi`
  - `kpi` (kalkulasi KPI manual)
  - `master` (impor referensi BPS seperti 290 kecamatan)

---

## 3. Strategi Strangler Fig & Cutover di Caddy

Urutan pengalihan traffic di [Caddyfile](../../docker/Caddyfile) tanpa downtime:

1. **Tahap A — Shadow / Canary Internal:** `apiv2` jalan di Docker Compose (port internal `:8082`, ops `:9090`), `/api/v2/healthz` mengarah ke `apiv2`.
2. **Tahap B — Migrasi G1 (Read-Only):** Alihkan `/api/v1/dashboard/eksekutif`, `/api/v1/kpi*`, `/api/v1/siklus/aktif`, `/api/v1/master/*` (GET) ke `apiv2`. Pantau metrik RED (latency p95/p99, 5xx) di ops port `:9090`.
3. **Tahap C — Migrasi G2 & G3:** Alihkan `harga`, `lapangan`, `dashboard/operasional`, `prediksi`, `cold-storage`, `intervensi`, `ml`, `ews` (pastikan `flush_interval -1` aktif!), `spasial`, `policy-brief`, `sumber-data`.
4. **Tahap D — Migrasi G4 (Auth, RBAC, Audit, Profil, Impersonasi):** Alihkan seluruh `/api/v1/*` ke `apiv2`. Karena JWT, bcrypt, AES-GCM `v1:`, dan hash chain audit kompatibel dua arah, **rollback instan** cukup mengembalikan upstream Caddy ke `api:8080`.
5. **Tahap E — Migrasi G5 (Worker & Decommission):** Aktifkan `apps/worker` Rust (advisory lock mencegah overlap dengan worker Go), matikan worker Go, lalu arsipkan/hapus `apps/api` setelah masa observasi stabil.

---

## 4. Daftar Task

- [x] **21.1 — `apps/worker` Skeleton & Advisory Lock Runner** *(10 job registry, derived SHA-256 lock keys, ops `:9092`, CLI `list`/`run`/`verifikasi-arsip`)*
  - Composition root + ops server `:9092` + `worker list` / `worker run <job>` / `worker verifikasi-arsip`.
- [x] **21.2 — Outbox Relay Worker** *(migrasi `000136_outbox_relay.sql`, `outbox` + `outbox_consumer_dedup`, exponential backoff `5s*2^n` cap `300s`, `DEAD_LETTER`, & consumer idempoten `EwsAlertTriggered` → `intervensi`/`siklus` live verified)*
  - Poller/relay tabel `outbox` dengan retry backoff, dead-letter tracking, dan idempotent consumer handler (`EwsAlertTriggered` → `intervensi`/`siklus`).
- [x] **21.3 — Port Seluruh Job Berkala** *(seluruh 10 job SQL berkala + `outbox_relay` = 11/11 live `ok` di `/healthz`: `dashboard_refresh` MV CONCURRENTLY + bump Redis `epoch`, `kpi_hitung`, `siklus_evaluasi`, `auth_pembersihan`, `audit_partisi`, `audit_verifikasi`, `ews`, `ingestion` WIB, `ml`, `prediksi`)*
  - `dashboard_refresh`, `kpi_hitung`, `siklus_evaluasi`, `auth_pembersihan`, `audit_partisi`, `audit_verifikasi`, `ews`, `ingestion` (cron WIB), `ml`, `prediksi`.
- [x] **21.4 — Subcommand CLI (`migrate`, `seed`, `gardactl`)** *(`apiv2 migrate [--dry-run]`, `apiv2 seed --profile {system|bootstrap|demo}` dgn advisory lock & tolak `demo` di prod, `apiv2 gardactl {ingest,kpi,master}` live verified)*
  - Advisory lock migrasi, proteksi `demo` di `production`, port command `ingest`/`kpi`/`master`.
- [x] **21.5 — Docker, Compose & Caddy Cutover** *(`apiv2.Dockerfile`, `worker.Dockerfile`, `garda-apiv2` healthy + `garda-worker-rs` Up sebagai `uid=10001` dengan `DB_APP_USER=garda_app`, `docker/Caddyfile` **100% `/api/v1/*` → `apiv2:8080`** dengan `uri strip_prefix /api` & `flush_interval -1`, HTTPS/HTTP canary `/api/v2/healthz`, serta rollback instan ke `api:8080` terverifikasi live)*
  - Buat `docker/apiv2.Dockerfile` & `docker/worker.Dockerfile` (multi-stage build minimal, non-root user, `HEALTHCHECK` pakai subcommand `healthcheck`).
  - Update `docker/compose.yaml` & `docker/compose.prod.yaml` (ops port tidak dipublish ke publik).
  - Update `docker/Caddyfile` bertahap sesuai Tahap A → D (pertahankan `flush_interval -1` pada SSE!).
- [ ] **21.6 — Verifikasi Akhir & Persiapan Split Admin (Opsional Masa Depan)** *(BFF `garda-web` sudah beralih ke `http://apiv2:8080/v1`, `docker/compose.prod.yaml` & `garda-worker-rs` `HEALTHCHECK` selesai, `garda-crawler` `pyarrow 20.0.0` `ZSTD` terverifikasi, `audit_log` `7.181/7.181` valid, Playwright E2E **5/6 spec inti 100% hijau**: `cold-storage` 4/4, `intervensi` 8/8, `master` 4/4, `sumber-data` 5/5, `peta` 10/10, `rbac` 7/10; sisa: UI dialog `rbac` #8–#10, persist `model_registry` `prediksi-kpi`, serta spec opsional `mailpit`/`sso-mock`/`mfa@gardainflasi.id`)*
  - Jalankan full suite Playwright E2E (`make test/e2e`) 2 putaran berturut-turut terhadap stack Rust penuh.
  - Uji beban / benchmark latency & memori Go vs Rust.
  - Dokumentasikan cara memisahkan `http-admin` menjadi binary `apps/admin` terpisah (`:8081` / ops `:9091`) bila diperlukan di masa depan.

---

## 5. Acceptance Criteria

- [x] Seluruh job worker berjalan dengan advisory lock dan `/healthz` melaporkan status tiap job. *(11/11 job `status=ok`, `err=None` pada `http://127.0.0.1:9092/healthz` di `garda-worker-rs`)*
- [ ] 100% traffic `/api/v1/*` dilayani `apps/apiv2` dengan seluruh suite E2E Playwright hijau 2 putaran berturut-turut. *(100% `/api/v1/*` Caddy & `garda-web` BFF `GO_API_BASE_URL=http://apiv2:8080/v1` aktif; 5/6 spec inti hijau penuh [`cold-storage`, `intervensi`, `master`, `sumber-data`, `peta`] + `rbac` 7/10; full 14-spec 2 putaran belum)*
- [x] Rollback ke Go v1 via Caddy teruji selama masa transisi. *(rollback `apiv2:8080` → `api:8080` diuji live: `/api/v1/harga` langsung kembali ke Go `application/json; charset=utf-8` lalu dikembalikan ke Rust `application/problem+json`)*
- [x] `apps/apiv2` berjalan sebagai user non-root dengan koneksi DB `DB_APP_USER` (least-privilege). *(`garda-apiv2` & `garda-worker-rs` `uid=10001`, terhubung sebagai `garda_app` / `garda_aplikasi`, `audit_log` `UPDATE=f, DELETE=f, TRUNCATE=f, SELECT=t, INSERT=t`, startup log bebas warning)*

---

## 6. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (live Docker + `garda-postgres` v135 + `garda-redis`):**
  - `apps/worker` (`JOB_REGISTRY` 10 job, `advisory_lock_key` SHA-256 → `i64`, ops `:9092`, CLI `serve`/`list`/`run`/`verifikasi-arsip`).
  - `crates/adapters/postgres-primary`: `record_audit_tx`, `verify_audit_chain_live` (**6.332/6.332 baris `audit_log` live valid, 0 masalah**), `begin_repeatable_read_ro`, `try_advisory_xact_lock`, serta repo live G1/G2/G3/G4 (`PgG1Repo`, `PgDomainRepo`).
  - `crates/adapters/redis`: Lua rate limiter (`check_rate_limit`) + fallback in-memory, `publish_event` Pub/Sub, timeout koneksi `3s` (graceful degradation), revocation fallback ke PostgreSQL.
  - Adapter eksternal: `object-store-adapter` (S3/R2 reader), `routing-valhalla` (fallback Haversine), `llm-claude` (`SecretString` + template fallback).
  - Alias path admin `/v1/{users,roles,permissions,audit,audit/integritas,audit/{id}}` aktif berdampingan dengan `/admin/v1/*` (tetap fail-closed `RouteSpec` + L9 RBAC + `X-Client-Key`).
  - `docker/apiv2.Dockerfile` & `docker/worker.Dockerfile` (multi-stage non-root `uid=10001`, `read_only: true`, `cap_drop: [ALL]`), ditambah ke `docker/compose.yaml` (`apiv2`, `worker-rs`) & canary `/api/v2/healthz` di `docker/Caddyfile`.
  - **Container live berjalan:** `garda-apiv2` **`Up (healthy)`** (`pg_connected: true`, `redis_connected: true`, `~2.8 MiB / 256 MiB`), `garda-worker-rs` **`Up`** (`~2.3 MiB / 128 MiB`), `garda-ml` **`Up (healthy)`** (`~3.3 MiB / 256 MiB`).
  - **23/23 endpoint live G2–G4 + Admin aliases** lulus `HTTP 200` (`1.5–11.7 ms`) + **12/12 G1 endpoints** lulus `HTTP 200` (`1.85–15.2 ms`).
  - `cargo clippy --workspace --all-targets -- -D warnings` → **0 errors, 0 warnings**; `cargo test --workspace` → **103/103 passed**; boundary checks OK.
- **Pembaruan 2026-12-20 (semua modul 00–20 HTTP live!):**
  - Seluruh batch `00`–`20` (`PgOps0510`, `PgOps1116`, `PgOps1721`, `PgAuthOps`, `PgAdminMasterOps`, `crates/runtime`, L6 Redis rate limiter, L7 allowlist `wajib_ganti_password`/`wajib_setup_mfa` + `ImpersonationGuard` fail-closed, SSE EWS real-time, `openapi/{apiv2,admin}.json` drift test) sudah **terverifikasi live** di `garda-apiv2`.
- **Pembaruan 2026-12-21 (outbox relay, 10 job SQL berkala, `migrate`/`seed`/`gardactl`):**
  - Migrasi aditif goose-compatible [000136_outbox_relay.sql](../../db/migrations/000136_outbox_relay.sql) (`outbox` + `outbox_consumer_dedup`) diterapkan via `apiv2 migrate` (`already_applied: 78` → `applied_now: [136]` → re-check `pending: []`).
  - `crates/adapters/postgres-primary/src/worker_ops.rs` (`PgWorkerOps`): `run_outbox_relay_once` (retry backoff + `DEAD_LETTER` + consumer idempoten `EwsAlertTriggered` → `intervensi` & `siklus`), 10 job SQL berkala ber-advisory lock (`dashboard_refresh` session lock `REFRESH MV CONCURRENTLY` + bump `apiv2:dashboard:epoch`, `kpi_hitung`, `siklus_evaluasi`, `auth_pembersihan`, `audit_partisi` + `audit_verifikasi` berbagi `AUDIT_MAINTENANCE_LOCK_KEY`, `ews`, `ingestion` WIB, `ml`, `prediksi`), `run_goose_migrations`, `verify_seed_state_locked`, dan helper `gardactl`.
  - Bugfix kolom SQL ditemukan saat uji live & sudah diperbaiki: `entri_harga.dicatat_pada` (`kpi_hitung`) dan `ml_training_cycles.cycle_timestamp` (`ml`).
  - Verified live di `garda-worker-rs`: seluruh 11/11 job `worker run <job>` lulus & `/healthz` melaporkan 11/11 `status=ok`, `err=None`; uji retry→`DEAD_LETTER` `outbox_relay` lulus; `outbox_consumer_dedup` mencatat `intervensi` & `siklus` untuk `EwsAlertTriggered`.
  - Verified live CLI `garda-apiv2`: `migrate --dry-run`/`migrate`, `seed --profile system` (`roles_count: 14`), penolakan `demo` di `production`, `gardactl ingest daftar`, `gardactl master ringkasan` (`290` kecamatan, `47` pasar, `32` komoditas), dan `gardactl kpi --bulan 2` idempoten.
- **Pembaruan 2026-12-21 (cutover Caddy 100%, rollback, & hardening `DB_APP_USER`):**
  - Bugfix `scripts/provision_db_app_user.sh`: PostgreSQL 16 menyimpan `inherit_option` per edge keanggotaan — diganti `INHERIT` + `GRANT garda_aplikasi TO %I WITH INHERIT TRUE` serta assertion SQL `DO $$`. Terverifikasi: `audit_log` `UPDATE=f, DELETE=f, TRUNCATE=f, SELECT=t, INSERT=t`.
  - Bugfix `crates/adapters/postgres-primary/src/worker_ops.rs`: `run_dashboard_refresh` beralih ke `SELECT garda_segarkan_mv($1, true)` dan `run_audit_partisi` beralih ke `SELECT nama FROM audit_log_siapkan_partisi(NOW(), $1) AS nama` (`SECURITY DEFINER`), lulus live di `garda-worker-rs` sebagai `garda_app` (`status: "ok"`).
  - `docker/compose.yaml`: `apiv2` & `worker-rs` terhubung lewat `${DB_APP_USER}`/`${DB_APP_PASSWORD}` (non-root `uid=10001`, `read_only: true`, `cap_drop: [ALL]`). Startup log `garda-apiv2` bebas warning privilese `audit_log` (`schema_version: None` karena `goose_db_version` dicabut).
  - `docker/Caddyfile`: diperbaiki `handle_path /api/v1/*` → `handle /api/v1/* { uri strip_prefix /api; ... }` (mempertahankan `/v1/*`, `flush_interval -1` untuk SSE, `/swagger/*` tetap ada). Tahap B (canary HTTPS/HTTP `/api/v2/healthz` + 5 G1 + 2 SSE), Tahap C–D (`100% /api/v1/*` → `apiv2:8080`, 10 REST + 2 SSE `HTTP 200`), serta **rollback instan** `apiv2:8080` → `api:8080` → `apiv2:8080` seluruhnya lulus live.
- **Masih tersisa untuk penutupan akhir (`21.6`):**
  - Panduan split binary `apps/admin` selesai ditulis di [SPLIT-ADMIN-GUIDE.md](SPLIT-ADMIN-GUIDE.md).
  - **Benchmark Go vs Rust (2026-12-21, 30 req warm per endpoint di jaringan Docker internal):**
    | Layanan / Endpoint | Go (`garda-api` / `garda-worker`) | Rust (`garda-apiv2` / `garda-worker-rs` / `mlv2`) | Selisih |
    | --- | ---: | ---: | --- |
    | Memori API | `45.13 MiB` | **`5.14 MiB`** | **8.8× lebih hemat** |
    | Memori Worker | `41.34 MiB` | **`6.19 MiB`** | **6.7× lebih hemat** |
    | Memori ML Inference / Worker | *(Python)* | **`3.05 MiB` / `31.17 MiB`** | — |
    | `/v1/dashboard/eksekutif` | `p50=5.14ms` / `p95=13.02ms` | **`p50=0.66ms` / `p95=0.81ms`** | **7.8× / 16.1× lebih cepat** |
    | `/v1/dashboard/operasional/kpi` | `p50=0.78ms` / `p95=0.93ms` | **`p50=0.76ms` / `p95=0.92ms`** | Setara (`< 1 ms`) |
    | `/v1/kpi` | `p50=0.97ms` / `p95=1.10ms` | **`p50=0.74ms` / `p95=1.35ms`** | `p50` 1.3× lebih cepat |
    | `/v1/siklus/aktif` | `p50=0.61ms` / `p95=0.83ms` | **`p50=0.62ms` / `p95=1.00ms`** | Setara (`< 1 ms`) |
    | `/v1/master/komoditas` | `p50=0.55ms` / `p95=0.98ms` | **`p50=0.78ms` / `p95=1.11ms`** | Setara (`~1 ms`) |
    | `/v1/harga` (100 baris) | `p50=11.10ms` / `p95=11.87ms` | **`p50=4.69ms` / `p95=5.17ms`** | **2.4× lebih cepat** |
    | `/v1/ews` (132 alert) | `p50=1.77ms` / `p95=2.20ms` | **`p50=1.17ms` / `p95=1.54ms`** | **1.5× lebih cepat** |
  - **10 perbaikan paritas UI/BFF hasil Playwright E2E nyata** (semua lulus `clippy -D warnings` & ter-deploy di `garda-apiv2`): JWT `sub`+`nbf` (`security/src/jwt.rs`), L7 fallback cookie `garda_access` (`http-core/src/stack.rs`), alias `peran` di `POST /users`/`invite`/`roles` (`http-admin/src/iam.rs`), `tersedia` di `/prediksi/ml`, `langkah` di `/intervensi/alur`, `id`+`permissions`+`bawaan` di `/roles` & `/permissions`, kode alias `INT-301`/`CS-03` + string `id` + `404` UUID/non-desimal di `intervensi` & `cold-storage`, `bisa_dijalankan`/`baris_ditolak`/`sumber_id`/`ukuran`/`cuplikan` di `sumber-data`, serta `komoditas_nama`/`wilayah` + `?komoditas=` di `spasial/neraca`.
  - **Status Playwright E2E aktual (`apps/web`, Chromium terinstal):** `sumber-data.spec.ts` **5/5 lulus** (putaran 1), `API intervensi` **5/5 lulus**, `rbac.spec.ts` matriks 14 peran lulus. Masih tersisa sebelum 100% 14-spec 2 putaran hijau: aktifkan profil `mailpit`/`sso-mock` & akun seed `mfa@gardainflasi.id`, selaraskan parameter filter `peta.spec.ts` (`neraca`), kolom kanban `intervensi`, `master`, `cold-storage` `PATCH`, `rbac` `PERMISSIONS_CHANGED`, dan `POST /v1/prediksi/latih` (`mlv2:8000/train` `400`).

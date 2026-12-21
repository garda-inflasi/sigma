# Tasks Refactor `apps/apiv2` (Rust)

Daftar task refactor `apps/api` (Go) ke **`apps/apiv2` (Rust)** dengan paritas fitur penuh terhadap implementasi existing dan PRD yang sudah ada.

> **Referensi PRD & Dokumen Existing (tidak dibuat ulang):**
> - PRD Monorepo: [prd-monorepo.md](../prd-monorepo.md)
> - PRD Produk: [prd-prp.md](../prd-prp.md)
> - Skema Database: [SKEMA-DATABASE.md](../SKEMA-DATABASE.md)
> - Arsitektur Existing: [ARCHITECTURE.md](../ARCHITECTURE.md)
> - Pipeline Data & ML: [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md)
> - Impersonasi: [impersonasi.md](../impersonasi.md)
> - Kontrak OpenAPI Existing: [openapi.yaml](../../packages/contracts/openapi.yaml)
> - Kontrak RBAC Existing: [permissions.json](../../packages/contracts/permissions.json)
> - Daftar TODO Go Existing: [docs/todos/README.md](../todos/README.md)

---

## Keputusan Arsitektur: Merge `api` + `admin` ke `apps/apiv2`

Sesuai kesepakatan implementasi, task di folder ini mengikuti arsitektur **Hexagonal + Modular Monolith + Defense-in-Depth**, dengan satu penyesuaian deployment awal:

- **Fokus binary saat ini: `apps/apiv2` (merged).** Semua fitur dari `apps/api` (endpoint publik `/v1`, operasional/RBAC/backoffice, dan runner CLI) disatukan dalam satu binary deployable `apps/apiv2` agar transisi dari Go v1 ke Rust v2 tetap sederhana di Docker Compose & Caddy.
- **Batas crate tetap dipisah tegas** agar jika nanti ingin dipisah menjadi dua binary terpisah (`apps/api` `:8080` dan `apps/admin` `:8081`), cukup menambah composition root baru tanpa refactor domain:
  - `crates/contexts/*` — domain & use case murni (bebas `axum`, `sqlx`, `redis`, `object_store`).
  - `crates/adapters/http-api` — adapter `/v1/*` (serta slot `/s2s/v1/*`, `/v1/webhooks/*`, `/.well-known/jwks.json`).
  - `crates/adapters/http-admin` — adapter pola backoffice fail-closed (`RouteSpec`, `RequirePermission`, `X-Client-Key` opsional/siap aktif, `StaffContext`, audit log transaksional). **Di-mount di `apps/apiv2` saat mode merged**, atau dipisah ke binary `apps/admin` di masa depan.
  - `crates/adapters/http-api` **tidak boleh** mengimpor `crates/adapters/http-admin` (begitu pula sebaliknya).
- **Stack infrastruktur tunggal (`PostgreSQL + Redis/Valkey + S3/MinIO` — tanpa MongoDB):**
  - **MongoDB dipensiunkan** dari `apiv2`, `mlv2`, maupun `crawler`. Seluruh hasil crawl disimpan *append-only* sebagai **Parquet zstd** di `s3://data-raw/` + metadata run di PostgreSQL.
  - Batas isolasi data diterapkan pada **adapter S3/MinIO** (`crates/adapters/object-store`), **hot serving ML di PostgreSQL** (partisi bulanan + window 30–90 hari + `JSONB`), serta **hak minimum PostgreSQL (`DB_APP_USER`)** agar runtime tidak dapat mengubah/menghapus `audit_log`.
- **Satu runner migrasi & seeder:** Selama masa transisi Go v1 ↔ Rust v2, `db/migrations` (goose) dan `cmd/seed` tetap menjadi *single source of truth*. Subcommand `migrate`/`seed` di `apps/apiv2` disiapkan dengan advisory lock & penolakan profil `demo` di `production` (lihat [21-worker-cli-migrasi.md](21-worker-cli-migrasi.md)), tetapi tidak boleh membuat riwayat migrasi paralel.

---

## Ringkasan Indeks Dokumen

| # | Modul / Fitur | Sumber Go (`apps/api/internal/...`) | Bounded Context Rust | Crate Adapter HTTP | Gelombang | Berkas |
| - | ------------- | ----------------------------------- | -------------------- | ------------------ | :-------: | ------ |
| 00 | Arsitektur, Workspace, 9-Layer Stack, Compatibility & CI Guardrails | `cmd/api`, `pkg/*`, `internal/modules`, `internal/platform` | `kernel`, `runtime`, `testkit` | `http-core` | G0 *(runtime, testkit, RED metrics, L6/L7, OpenAPI drift & guard lulus)* | [00-arsitektur-dan-fondasi.md](00-arsitektur-dan-fondasi.md) |
| 01 | Autentikasi, Sesi, MFA, SSO Google, Undangan & Lockout | `internal/auth` (auth/session/mfa/sso) | `contexts/identity` | `http-api` | G4 *(14/14 route live: login/MFA challenge/email/SSO PKCE/GeoIP; E2E & kredensial riil menyusul)* | [01-auth.md](01-auth.md) |
| 02 | Pengguna, Peran, Matriks RBAC, SoD & CSV Impor/Ekspor | `internal/auth` (users/roles/permissions) | `contexts/backoffice` | `http-admin` | G4 *(22/22 live, last-holder guard, CSV 1 MB, Redis perm TTL ≤ 15s)* | [02-pengguna-rbac.md](02-pengguna-rbac.md) |
| 03 | Audit Trail, Rantai Hash SHA-256, Partisi & Retensi | `internal/audit` | `contexts/backoffice` | `http-admin` + `http-api` | G4 *(6.334 baris valid, parity `GET /v1/audit` 1:1, CSV, rollback, dual-actor & `DB_APP_USER` script)* | [03-audit.md](03-audit.md) |
| 04 | Master Data, Usulan Perubahan (SoD) & Kecamatan BPS | `internal/master` | `contexts/master` | `http-api` + `http-admin` | G1 *(24/24 live, parity `komoditas`/`wilayah`/`pasar` 1:1, `ETag`/`If-Match` & FK `409`)* | [04-master-data.md](04-master-data.md) |
| 05 | Sumber Data & Engine Ingestion (Medallion + Konektor) | `internal/sumber-data`, `internal/ingestion` | `contexts/ingestion` | `http-api` + `http-admin` | G3 *(7/7 PG live, `ingestion-connectors`, worker WIB & `gardactl ingest`)* | [05-sumber-data-ingestion.md](05-sumber-data-ingestion.md) |
| 06 | Harga & Validasi (Lineage, Versi, SoD 3 Peran) | `internal/harga` | `contexts/harga` | `http-api` | G2 *(10/10 PG live, parity `100` 1:1, SoD 3 peran, dual-actor audit & epoch `apiv2:dash:epoch` verified)* | [06-harga-validasi.md](06-harga-validasi.md) |
| 07 | Aplikasi Lapangan (PWA, Tugas, Upload Foto, Kode Etik) | `internal/lapangan` | `contexts/lapangan` | `http-api` | G2 *(10 route live + ownership `403` + magic-byte `415`)* | [07-lapangan-pwa.md](07-lapangan-pwa.md) |
| 08 | Dashboard Operasional (MV, Cakupan, Cache, `REPEATABLE READ`) | `internal/dashboard` | `contexts/dashboard` | `http-api` | G2 *(9/9 live, parity 1:1 `kpi`/`stok`/`logistik`, cache `0.84ms`, `REPEATABLE READ RO`)* | [08-dashboard-operasional.md](08-dashboard-operasional.md) |
| 09 | Dashboard Eksekutif | `internal/eksekutif` | `contexts/dashboard` | `http-api` | G1 *(parity 15/15 Go↔Rust `sid` 1:1, cache `0.72ms`, revokasi 2 arah, RED metrics `:9090`)* | [09-dashboard-eksekutif.md](09-dashboard-eksekutif.md) |
| 10 | Peringatan Dini (EWS, SSE Redis, WebPush, Observer) | `internal/ews` | `contexts/ews` | `http-api` | G3 *(12/12 live, parity `limit=200` `132` alert 1:1, outbox relay, SSE Pub/Sub & `webpush`)* | [10-ews.md](10-ews.md) |
| 11 | Prediksi, XAI, Registri Model & Simulasi | `internal/prediksi` | `contexts/prediksi` | `http-api` | G2 *(11/11 live wired, `MlServiceClient` deadline/CB & isolated `503`)* | [11-prediksi-xai.md](11-prediksi-xai.md) |
| 12 | Peta Spasial, Valhalla Routing, Gangguan Jalan & Optimasi | `internal/spasial` | `contexts/spasial` | `http-api` | G3 *(14/14 live, Valhalla `exclude_polygons` + Haversine fallback + solver rute)* | [12-peta-spasial.md](12-peta-spasial.md) |
| 13 | Cold Storage, Telemetri Partisi & Transaksi Stok | `internal/cold-storage` | `contexts/cold-storage` | `http-api` | G2 *(list/detail/`UNNEST` batch/`FOR UPDATE` live)* | [13-cold-storage.md](13-cold-storage.md) |
| 14 | Intervensi (Kanban, Persetujuan Berjenjang, Workflow EWS) | `internal/intervensi` | `contexts/intervensi` | `http-api` | G2 *(5 GET + `ETag`/optimistic lock + SoD live)* | [14-intervensi.md](14-intervensi.md) |
| 15 | Policy Brief (Generator Claude API + Fallback Template) | `internal/policy-brief` | `contexts/policy-brief` | `http-api` | G3 *(4/4 live, HTTP Claude + redaksi key + fallback template)* | [15-policy-brief.md](15-policy-brief.md) |
| 16 | Indikator Kinerja Utama (KPI) | `internal/kpi` | `contexts/kpi` | `http-api` | G1 *(3/3 live, parity `list(17)` 1:1 & CSV export lulus)* | [16-kpi.md](16-kpi.md) |
| 17 | Siklus Ekonomi Otomatis & Aturan | `internal/siklus` | `contexts/siklus` | `http-api` | G1 *(3/3 live, parity `aktif`/`aturan`/`evaluasi` Go↔Rust verified, worker `siklus_evaluasi` & outbox)* | [17-siklus.md](17-siklus.md) |
| 18 | Integrasi ML (PG Hot Serving, Redis `epoch`/SSE, S3 Parquet, Pengaya `ml`, `X-Garda-Data-Env`) | `internal/ml` | `contexts/ml-api` | `http-api` + `http-core` | G3 *(8/8 live, parity `cycles`/`freshness` 1:1, cache `< 1ms`, SSE Pub/Sub, 0 MongoDB)* | [18-ml-integrasi.md](18-ml-integrasi.md) |
| 19 | Profil Terpadu & Keamanan Akun (`/auth/me`) | `internal/auth` + `internal/audit` | `contexts/identity` | `http-api` | G4 *(9/9 live, E.164, keyring `v1:`, QR SVG, TOTP & GeoIP/UA)* | [19-profil.md](19-profil.md) |
| 20 | Impersonasi Peran & Akun (`imp` JWT Claim & Policy Admin) | `internal/auth` (impersonation) | `contexts/identity` + `contexts/backoffice` | `http-api` + `http-admin` | G4 *(7/7 live, Go `targets` `200`, `imp` parity, dual-actor audit seluruh modul non-auth verified)* | [20-impersonasi.md](20-impersonasi.md) |
| 21 | Worker, CLI (`gardactl`), Migrasi/Seeder, Strangler Fig & Cutover | `cmd/worker`, `cmd/gardactl`, `cmd/migrate`, `cmd/seed`, `docker/Caddyfile` | `apps/worker` | — | G5 *(BFF `garda-web` → `apiv2:8080`, `worker-rs` healthy, `compose.prod.yaml` Rust, `5/6` spec inti E2E hijau; full 14-spec 2× belum)* | [21-worker-cli-migrasi.md](21-worker-cli-migrasi.md) |

---

## `apps/mlv2` (Refactor Python `apps/ml` → Rust)

Daftar task refactor ML (`mlv2`) dipisah di folder tersendiri: **[docs/tasksml-rust/README.md](../tasksml-rust/README.md)**.

---

## Urutan Gelombang Eksekusi (`apps/apiv2`, G0–G5)

1. **G0 — Fondasi & Parity Harness ([00](00-arsitektur-dan-fondasi.md)):** Cargo workspace, `kernel`, `runtime`, `http-core` (9-layer middleware L1–L9 + `CatchPanic` + `LayerProbe`), dual-port ops (`:9090`), SQLx pool + Redis + security compat (JWT/bcrypt/AES-GCM), `apps/apiv2` skeleton, parity test & CI guardrails.
2. **G1 — Vertical Slice Rendah Risiko ([09](09-dashboard-eksekutif.md), [16](16-kpi.md), [17](17-siklus.md), [04](04-master-data.md)):** Validasi penuh alur 6 langkah (domain → adapter → DTO → route → OpenAPI → test) terhadap endpoint read-heavy & CRUD dengan dependensi eksternal minimal.
3. **G2 — Core Domain ([06](06-harga-validasi.md), [07](07-lapangan-pwa.md), [08](08-dashboard-operasional.md), [11](11-prediksi-xai.md), [13](13-cold-storage.md), [14](14-intervensi.md)):** Seluruh transaksi operasional harian, SoD, upload file, cache dashboard, dan `REPEATABLE READ`.
4. **G3 — Integrasi Eksternal & Real-Time ([18](18-ml-integrasi.md), [10](10-ews.md), [12](12-peta-spasial.md), [15](15-policy-brief.md), [05](05-sumber-data-ingestion.md)):** S3/MinIO Parquet & PG serving ML (tanpa MongoDB), SSE + Redis pub/sub, WebPush, Valhalla routing, Claude SDK, dan konektor ingestion.
5. **G4 — Modul Sensitif ([03](03-audit.md), [01](01-auth.md), [02](02-pengguna-rbac.md), [19](19-profil.md), [20](20-impersonasi.md)):** Rantai hash audit, autentikasi penuh (login/MFA/SSO/lockout/undangan), RBAC dinamis, profil, dan impersonasi.
6. **G5 — Worker, CLI & Cutover ([21](21-worker-cli-migrasi.md)):** Job berkala ber-advisory lock, outbox relay, `gardactl`, transisi traffic penuh di Caddy, decommission Go `apps/api`.

*(Gelombang `mlv2` M0–M5 ada di [docs/tasksml-rust/README.md](../tasksml-rust/README.md).)*

---

## Alur Standar 6 Langkah per Fitur

Setiap berkas fitur menggunakan urutan task yang sama agar review & PR konsisten:

1. **Domain & Use Case** (`crates/contexts/<ctx>/`) — entity, value object, invariant, port inbound/outbound, event outbox, unit test murni.
2. **Adapter Data** (`postgres-primary`, `redis`, `object-store` S3/MinIO, atau adapter eksternal) — implementasi port & query SQLx terverifikasi.
3. **DTO & Error Mapping** — tipe request/response, schema OpenAPI (`utoipa`), pemetaan error ke `ProblemCode` (RFC 9457) dan kompatibilitas mode v1.
4. **Route & Handler** — registrasi di `RoutePolicy` (`http-api`) atau `specs` + `AdminRoutes` (`http-admin`, fail-closed).
5. **OpenAPI & Wiring** — registrasi ke `openapi.rs` (termasuk `all_route_specs()` untuk route admin) dan wiring di `apps/apiv2/src/`.
6. **Test & Regenerate Spec** — unit + integration test, RBAC coverage, log redaction, parity test terhadap `apps/api` Go, regenerasi `openapi/*.json`.

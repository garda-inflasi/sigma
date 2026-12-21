# 09 — Dashboard Eksekutif

**Gelombang:** G1 (vertical slice pertama — paling kecil, 1 endpoint read-only)
**Sumber Go:** `apps/api/internal/eksekutif/{domain,usecase,repository,delivery,dto,routes}`
**PRD / TODO Existing:** [09-dashboard-eksekutif.md](../todos/09-dashboard-eksekutif.md)
**Bounded Context & Adapter Rust:** `crates/contexts/dashboard` (atau sub-modul `eksekutif`), `crates/adapters/http-api/src/eksekutif/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

| Method | Path | Izin | Batas / Timeout | Catatan |
| ------ | ---- | ---- | --------------- | ------- |
| `GET` | `/dashboard/eksekutif` | `dashboard.eksekutif` | `64 KB / 10s` | Ringkasan eksekutif (inflasi, indikator strategis, fiskal, neraca wilayah) |

---

## 2. Alasan Jadi Vertical Slice Pertama (G1)

Endpoint ini read-only, tidak punya dependensi eksternal (hanya PostgreSQL), dan hanya 1 route — ideal untuk membuktikan seluruh rantai G0 berfungsi end-to-end:
`TrustedProxy` → `RequestId` → `BodyLimit/Timeout` → `SecurityHeaders` → `CORS` → `RateLimiter` → `JWTAuth` (token Go!) → `RequirePermission("dashboard.eksekutif")` → `X-Garda-Data-Env` / pengaya `ml` slot → SQLx → JSON response → Prometheus metrics → Caddy routing.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **09.1 — Domain & Use Case (`crates/contexts/dashboard/src/eksekutif/`)**
  - Entity & agregator `RingkasanEksekutif`, filter periode/wilayah, port `EksekutifRepo`.
  - Unit test murni kalkulasi & kondisi data kosong.
- [x] **09.2 — Adapter Data (`postgres-primary`)** *(live `get_eksekutif_summary` + Redis cache TTL 20s)*
  - Port query SQLx dari `apps/api/internal/eksekutif/repository/postgres`.
- [x] **09.3 — DTO & Error Mapping (`http-api/src/eksekutif/`)**
  - DTO respons identik dengan schema OpenAPI existing + error mapping.
- [x] **09.4 — Route & Handler**
  - Registrasi `GET /v1/dashboard/eksekutif` di `RoutePolicy` dengan guard `dashboard.eksekutif`.
- [x] **09.5 — OpenAPI & Wiring** *(live di `garda-apiv2`; canary Caddy `/api/v1/dashboard/eksekutif` belum diaktifkan)*
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
  - Tambahkan rute canary uji di Caddy untuk mengarahkan `/api/v1/dashboard/eksekutif` ke `apiv2` (opsional, setelah parity hijau).
- [x] **09.6 — Test & Parity Verification** *(live Go `garda-api` ↔ Rust `garda-apiv2` dengan sesi `sid` aktif & 36 izin: **11/11 HTTP `200`**, G1 shape 1:1 identik, revokasi Redis dua arah `401`↔`401`, `verify-audit` `6334` baris `VALID`)*
  - Integration test dengan seed demo (bandingkan byte-level/semantic JSON dengan Go `apps/api`).
  - Test `401` tanpa token, `403` untuk role tanpa `dashboard.eksekutif` (mis. `OPS_MAHASISWA`).

---

## 4. Acceptance Criteria

- [x] Output JSON `GET /v1/dashboard/eksekutif` cocok 100% dengan Go `apps/api` pada data seed yang sama. *(paritas 1:1 Go `garda-api` ↔ Rust `garda-apiv2` terverifikasi live dengan sesi `sid` aktif & 36 permissions; warm Redis cache `min 0.72ms`)*
- [x] Request menggunakan JWT hasil login Go berhasil diverifikasi di `apps/apiv2` (diverifikasi di test vektor silang `rbac_and_audit.rs`).
- [x] Metrik Prometheus & structured JSON log tercatat di ops port `:9090`. *(`RedMetrics` per route template di L2 `http-core`: `http_requests_total`, `http_request_errors_total`, `http_request_duration_seconds_{bucket,sum,count}` terverifikasi live di `http://apiv2:9090/metrics`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (live terhadap `garda-postgres` v135 + `garda-redis`):**
  - `crates/adapters/postgres-primary/src/g1.rs`: query SQLx live `get_eksekutif_summary` (`inflasi_bulanan`, `target_inflasi`, `andil_inflasi`, `neraca_pangan`, `ruang_fiskal` terkontrol `fiskal.lihat`, `ews_alert`, `intervensi`, `siklus_ekonomi`) dengan key JSON identik Go `RingkasanResponse`.
  - `crates/adapters/redis`: cache TTL 20s (`apiv2:eksekutif:{wilayah}:f{0|1}`) + degradasi aman saat Redis down.
  - `crates/adapters/http-core`: **L7 `BearerAuthFn`** live (`JwtManager::verify` + cek revocation Redis); tanpa JWT → `401`, tanpa `dashboard.eksekutif` → `403`.
  - Live smoke test: `READYZ` `200 {"db":"ok","redis":"ok","schema_version":135,"status":"ok"}`, `GET /v1/dashboard/eksekutif` `HTTP 200 (2.1ms cold / 1.85ms Redis warm)` dengan key `['demo','ews','fiskal','inflasi','intervensi','neraca','siklus_dominan']`.
- **Pembaruan 2026-12-20 (batch live 05–10):**
  - Re-verified live `GET /v1/dashboard/eksekutif` → `200`, seluruh 7 key `['demo', 'ews', 'fiskal', 'inflasi', 'intervensi', 'neraca', 'siklus_dominan']` cocok kontrak.
- **Pembaruan 2026-12-21 (RED Metrics `:9090/metrics` & Parity Go ↔ Rust):**
  - `crates/adapters/http-core/src/metrics.rs` (`RedMetrics`) terpasang di L2 `stack.rs` dan diekspos di `GET :9090/metrics` (`apiv2_up`, `http_requests_total`, `http_request_errors_total`, `http_request_duration_seconds` histogram per route template).
  - Parity langsung Go `garda-api` ↔ Rust `garda-apiv2` (sesi `sid` aktif di `refresh_tokens`, 36 permissions): **11/11 HTTP `200`**, seluruh G1 (`eksekutif`, `kpi`, `siklus/aktif`, `siklus/aturan`, `master/komoditas`) cocok bentuk 1:1; revokasi Redis dua arah (`auth:revoked:$SID`) → **`401` di Go & Rust**; `verify-audit` → **`6334` baris `VALID`, `0` masalah**.
  - **Pembaruan 2026-12-21 (paritas G1–G4 15/15 selesai):** seluruh perbedaan shape G2–G4 (`dashboard/operasional/{kpi,stok,logistik}`, `harga`, `ews`, `audit`, `ml/{cycles,freshness}`) telah diseragamkan dan lulus uji paritas 15/15 Go ↔ Rust (`HTTP 200`, exact keys/counts); warm Redis cache `/v1/dashboard/eksekutif` = **`min 0.72ms`**.
- **Pembaruan 2026-12-21 (cutover Caddy 100% & `DB_APP_USER`):**
  - `docker/Caddyfile` sudah dialihkan ke `apiv2:8080` (`100% /api/v1/*`, `uri strip_prefix /api`, `flush_interval -1`), HTTPS canary `/api/v2/healthz` (`HTTP/2 200 {"status":"ok"}`), HTTP `Host: localhost` canary, rollback instan ke `api:8080`, dan `DB_APP_USER=garda_app` (`uid=10001`, 0 warning `audit_log`) semuanya lulus live.
- **Belum selesai:**
  - 2 putaran Playwright E2E penuh (`make test/e2e`) terhadap stack Rust.

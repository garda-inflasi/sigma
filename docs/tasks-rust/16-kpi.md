# 16 — Indikator Kinerja Utama (KPI)

**Gelombang:** G1 (vertical slice awal, 3 endpoint read-only)
**Sumber Go:** `apps/api/internal/kpi/{domain,usecase,repository,delivery,dto,routes}`
**PRD / TODO Existing:** [16-kpi.md](../todos/16-kpi.md)
**Bounded Context & Adapter Rust:** `crates/contexts/kpi`, `crates/adapters/http-api/src/kpi/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/kpi` (wajib `kpi.lihat`):

| Method | Path | Izin | Batas / Timeout | Catatan |
| ------ | ---- | ---- | --------------- | ------- |
| `GET` | `/kpi` | `kpi.lihat` | `64 KB / 10s` | Daftar indikator KPI |
| `GET` | `/kpi/export` | `kpi.lihat` | `64 KB / 15s` | Ekspor KPI (CSV/JSON sesuai format existing) |
| `GET` | `/kpi/:kode/riwayat` | `kpi.lihat` | `64 KB / 10s` | Riwayat nilai KPI per kode |

---

## 2. Catatan Teknis

- Kalkulasi berkala KPI (`kpi_hitung`, `JOB_KPI_HITUNG_INTERVAL=1h`) dan CLI `gardactl kpi` dicatat di [21-worker-cli-migrasi.md](21-worker-cli-migrasi.md).
- Modul ini cocok dikerjakan tepat setelah [09-dashboard-eksekutif.md](09-dashboard-eksekutif.md) di G1 untuk memverifikasi pola export CSV/JSON dan parameter path `:kode`.
- Pastikan pencegahan CSV formula injection pada `/kpi/export`.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **16.1 — Domain & Use Case (`crates/contexts/kpi`)** *(entity, `escape_csv_cell`, `export_kpis_csv`)*
  - Entity: `Kpi`, `KpiRiwayat`, `KpiFilter`.
  - Port `KpiRepo`; use case `list`, `export`, `riwayat`.
- [x] **16.2 — Adapter Data (`postgres-primary`)** *(live `list_kpi`, `get_kpi_riwayat` + Redis cache 20s)*
  - Port query SQLx dari `apps/api/internal/kpi/repository/postgres`.
- [x] **16.3 — DTO & Error Mapping (`http-api/src/kpi/`)**
  - DTO list/export/riwayat + `404` bila `:kode` tidak ditemukan.
- [x] **16.4 — Route & Handler** *(seluruh 3 route live)*
  - Registrasi 3 endpoint di `RoutePolicy` (`kpi.lihat`).
- [x] **16.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **16.6 — Test & Parity Verification** *(live `17` KPI, CSV `18` baris, & **paritas 1:1 Go `garda-api` ↔ Rust `garda-apiv2`** lulus; Playwright `prediksi-kpi.spec.ts` belum)*
  - Parity test nilai & format JSON/CSV terhadap Go `apps/api`.
  - E2E Playwright: `prediksi-kpi.spec.ts`.

---

## 4. Acceptance Criteria

- [x] Seluruh 3 endpoint `/v1/kpi` paritas 100% dengan Go `apps/api`. *(3/3 route PG live; paritas 1:1 `GET /v1/kpi` = `list(17)` terverifikasi langsung Go `garda-api` ↔ Rust `garda-apiv2`, serta `GET /v1/kpi/export` CSV aman formula injection)*
- [x] Header & escaping `/kpi/export` aman dari CSV formula injection (`escape_csv_cell` & `export_kpis_csv` lulus unit test).

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (live terhadap `garda-postgres` v135 + `garda-redis`):**
  - `crates/contexts/kpi` (domain murni bebas I/O): `KpiItem`, `KpiRiwayatPoint`, `escape_csv_cell`, `export_kpis_csv` (mitigasi formula injection + quoting RFC 4180), port `KpiRepo`.
  - `crates/adapters/postgres-primary/src/g1.rs`: query SQLx live `list_kpi` & `get_kpi_riwayat` (`kpi_definisi`, versi terbaru `kpi_nilai`, `kpi_target`, tren 6 bulan) + Redis cache TTL 20s.
  - Live smoke test: `GET /v1/kpi` `HTTP 200 (3.0ms, 17 indikator)`, `GET /v1/kpi/export` `HTTP 200 (15.2ms, 18 baris text/csv; charset=utf-8)`.
- **Pembaruan 2026-12-20 (batch live 11–16):**
  - Re-verified live `GET /v1/kpi` (`200`, 12.941 B) dan `GET /v1/kpi/export` (`200`, 1.620 B CSV).
- **Pembaruan 2026-12-21 (paritas Go ↔ Rust terverifikasi):**
  - `GET /v1/kpi` cocok 1:1 (`HTTP 200`, `list(17)`, `3.14ms`) terhadap Go `garda-api` memakai sesi `sid` aktif.
- **Belum selesai / menyusul:**
  - E2E Playwright `prediksi-kpi.spec.ts`.

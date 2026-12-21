# 11 — Prediksi, XAI, Registri Model & Simulasi Skenario

**Gelombang:** G2 (core domain; integrasi trigger ML di koordinasikan dengan [18-ml-integrasi.md](18-ml-integrasi.md))
**Sumber Go:** `apps/api/internal/prediksi/{domain,usecase,repository,delivery,dto,routes}`
**PRD / TODO Existing:** [11-prediksi-xai.md](../todos/11-prediksi-xai.md), [PIPELINE-DATA-ML.md](../PIPELINE-DATA-ML.md)
**Bounded Context & Adapter Rust:** `crates/contexts/prediksi`, `crates/adapters/http-api/src/prediksi/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/prediksi` (dasar: `prediksi.lihat`):

| Method | Path | Izin Tambahan | Catatan |
| ------ | ---- | ------------- | ------- |
| `GET` | `/prediksi` | — | Daftar hasil prediksi & metrik akurasi |
| `GET` | `/prediksi/registri` | — | Registri model ML |
| `GET` | `/prediksi/registri/:id/promosi` | — | Riwayat promosi model (staging → prod) |
| `GET` | `/prediksi/ml` | — | Status layanan ML |
| `GET` | `/prediksi/:kode` | — | Detail prediksi + penjelasan XAI |
| `GET` | `/prediksi/:kode/export` | — | Ekspor hasil prediksi |
| `POST` | `/prediksi/simulasi` | — | Hitung simulasi skenario inflasi |
| `POST` | `/prediksi/latih` | **`model.kelola`** | Trigger pelatihan model (`202 Accepted` bila async) |
| `POST` | `/prediksi/segarkan` | **`model.kelola`** | Segarkan prediksi |
| `POST` | `/prediksi/evaluasi` | **`model.kelola`** | Trigger evaluasi model |
| `POST` | `/prediksi/registri/bulk` | **`model.kelola`** | Aksi massal registri (promosi/arsip) |

---

## 2. Hal Kritis & Kompatibilitas

- **Integrasi layanan Python ML (`apps/ml`):** Endpoint `latih`/`segarkan`/`evaluasi`/`ml` berkomunikasi lewat HTTP client internal dengan **deadline propagation** (`RequestDeadline` dari L3) dan circuit breaker. Bila layanan ML down, hanya endpoint aksi tersebut yang mengembalikan `503` (graceful degradation).
- **Simulasi skenario:** Port rumus simulasi dari Go secara persis (unit test paritas numerik dengan toleransi float yang jelas, mis. `1e-6`).
- **Audit transaksional:** Setiap trigger `latih`, `segarkan`, `evaluasi`, dan `registri/bulk` (termasuk promosi model) dicatat di `audit_log`.
- **Anti-SSRF:** Base URL layanan `apps/ml` hanya diambil dari konfigurasi env (`ML_SERVICE_URL`), tidak pernah dari input request.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **11.1 — Domain & Use Case (`crates/contexts/prediksi`)** *(`simulate_scenario` paritas rumus Go, port `MlServiceClient`)*
  - Entity: `Prediksi`, `PenjelasanXai`, `ModelRegistri`, `RiwayatPromosi`, `SimulasiInput`, `SimulasiHasil`, `StatusMl`.
  - Port outbound: `PrediksiRepo`, `MlServiceClient`, `AuditWriter`, `Clock`.
  - Use case list/get/export, registri/promosi/bulk, simulasi, dan trigger latih/segarkan/evaluasi.
  - Unit test kalkulasi simulasi (paritas Go).
- [x] **11.2 — Adapter Data & HTTP Client** *(PG live + `MlServiceClient` di `http-api/src/ml_client.rs` selesai: `ML_SERVICE_URL` / `ML_CONTROL_URL`, propagasi `x-deadline-unix-ms`, clamp timeout, CB 3-state)*
  - `postgres-primary`: query SQLx prediksi, XAI, registri model, riwayat promosi.
  - HTTP client ke `apps/ml` dengan timeout/deadline propagation & mapping error upstream → `503`.
- [x] **11.3 — DTO & Error Mapping (`http-api/src/prediksi/`)**
  - DTO seluruh 11 endpoint (termasuk export CSV/JSON sesuai format existing).
- [x] **11.4 — Route & Handler** *(seluruh 11 route **LIVE** wired; `latih`/`segarkan`/`evaluasi` memanggil `MlServiceClient` → `202` atau terisolasi `503` saat breaker terbuka / env belum di-set)*
  - Registrasi 11 endpoint di `RoutePolicy` (pastikan 4 aksi MLOps menegakkan `model.kelola`).
- [x] **11.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **11.6 — Test & Parity Verification** *(rumus simulasi, guard `403`, GET live, & **`prediksi_mock_mlv2_deadline_and_isolated_503` lulus** verifikasi `x-deadline-unix-ms`, `202`, dan degradasi terisolasi; Playwright belum)*
  - Integration test Postgres + mock server `apps/ml`.
  - Test `503` saat `apps/ml` tidak tersedia (tidak menjatuhkan endpoint baca `/prediksi` yang dari DB).
  - E2E Playwright: `prediksi-kpi.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 11 endpoint `/v1/prediksi` paritas dengan Go `apps/api`. *(11/11 route PG live + `MlServiceClient` propagasi deadline & circuit breaker; uji E2E training penuh ke `mlv2` & Playwright `prediksi-kpi.spec.ts` belum)*
- [x] Kalkulasi `POST /prediksi/simulasi` cocok dengan rumus Go `apps/api/internal/prediksi/usecase/simulasi.go` (`simulate_scenario` lulus uji paritas numerik).
- [x] Kegagalan layanan `apps/ml` terisolasi (`503`) tanpa memengaruhi endpoint baca. *(terverifikasi oleh `ml_client_unreachable_degrades_to_isolated_503_and_trips_breaker` + live smoke test `POST /v1/prediksi/latih` → `503`, `GET /v1/kpi` tetap `200`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/prediksi` (domain murni bebas I/O): port persis `simulate_scenario` (`KOEF_HUJAN = 0.06`, `KOEF_PASOKAN = -0.35`, `KOEF_SUBSIDI = -0.18`, `CURAH_HUJAN_NORMAL = 100.0`, pembulatan 1 desimal) + port `MlServiceClient`.
  - `crates/adapters/http-api/src/prediksi.rs`: 11 endpoint `/v1/prediksi*` (`latih`/`segarkan`/`evaluasi`/`registri/bulk` wajib `model.kelola`, `bulk` = `256 KB / 15s`) + OpenAPI.
  - Integration test: user dengan `prediksi.lihat` tanpa `model.kelola` mendapat `403` pada `POST /v1/prediksi/latih`.
- **Pembaruan 2026-12-20 (batch live 11–16):**
  - `crates/adapters/postgres-primary/src/ops_11_16.rs` (`PgOps1116`).
  - Live verified (`200`): `GET /v1/prediksi`, `/registri`, `/registri/{id}/promosi`, `/ml`, `/{kode}` (XAI `faktor`), `/{kode}/export` (CSV aman formula injection), `POST /simulasi` (`proyeksi=14532`), dan `POST /latih` terisolasi **`503`**.
  - `POST /v1/prediksi/registri/bulk` live (update `model_registry` + `model_promosi` + `record_audit_tx`).
- **Pembaruan 2026-12-21 (adapter eksternal ML):**
  - `crates/adapters/http-api/src/ml_client.rs` (`MlServiceClient`): `ML_SERVICE_URL` (`mlv2:8000`) & `ML_CONTROL_URL` (`mlv2:8092`), propagasi `x-deadline-unix-ms`, clamp timeout ke sisa budget, circuit breaker 3-state (5 gagal → open 30s).
  - `POST /v1/prediksi/{latih,segarkan,evaluasi}` di-wire ke `MlServiceClient` (`202` / isolated `503`).
  - Verified di `external_adapters_and_ml_enrich.rs` & live smoke test (`POST /v1/prediksi/latih` → `503`, `GET /v1/kpi` tetap `200`).
- **Belum selesai / menyusul:**
  - Uji E2E training penuh dengan `ML_SERVICE_URL` riil mengarah ke `mlv2` & E2E Playwright `prediksi-kpi.spec.ts`.

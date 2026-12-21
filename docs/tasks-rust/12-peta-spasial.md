# 12 — Peta Spasial, Valhalla Routing, Gangguan Jalan & Optimasi Rute

**Gelombang:** G3 (integrasi Valhalla & Redis cache)
**Sumber Go:** `apps/api/internal/spasial/{domain,usecase,repository,delivery,dto,routes,routing}`
**PRD / TODO Existing:** [12-peta-spasial.md](../todos/12-peta-spasial.md)
**Bounded Context & Adapter Rust:** `crates/contexts/spasial`, `crates/adapters/http-api/src/spasial/`, `crates/adapters/{postgres-primary,redis,routing-valhalla}`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/spasial` (dasar: `spasial.lihat`):

| Method | Path | Izin Tambahan | Catatan |
| ------ | ---- | ------------- | ------- |
| `GET` | `/spasial/wilayah` | — | Data wilayah spasial |
| `GET` | `/spasial/neraca` | — | Neraca surplus–defisit antar wilayah |
| `GET` | `/spasial/rute` | — | Daftar rute distribusi |
| `GET` | `/spasial/kandidat-cold-storage` | — | Kandidat lokasi cold storage |
| `GET` | `/spasial/geometri` | — | Geometri GeoJSON wilayah |
| `GET` | `/spasial/lokasi` | — | Titik lokasi fasilitas/pasar |
| `GET` | `/spasial/titik-desa` | — | Titik desa |
| `GET` | `/spasial/jarak` | — | Hitung jarak/durasi jalan via **Valhalla** (+ Redis cache) |
| `GET` | `/spasial/gangguan-jalan` | — | Daftar gangguan jalan aktif |
| `POST` | `/spasial/gangguan-jalan` | **`logistik.kelola`** | Tambah gangguan jalan (+ invalidasi cache rute) |
| `PATCH` | `/spasial/gangguan-jalan/:id` | **`logistik.kelola`** | Ubah gangguan jalan (+ invalidasi cache rute) |
| `DELETE` | `/spasial/gangguan-jalan/:id` | **`logistik.kelola`** | Hapus gangguan jalan (+ invalidasi cache rute) |
| `POST` | `/spasial/optimasi-rute` | — | Jalankan optimasi rute distribusi |
| `GET` | `/spasial/optimasi-rute` | — | Riwayat optimasi rute |

---

## 2. Hal Kritis & Pattern Blueprint

- **Integrasi Valhalla (`crates/adapters/routing-valhalla`):**
  - Gunakan HTTP client dengan deadline propagation dari L3.
  - Cache hasil rute/jarak di Redis (`spasial:route:*`).
  - **Invalidasi cache:** Saat gangguan jalan dibuat/diubah/dihapus (`POST`/`PATCH`/`DELETE /gangguan-jalan`), invalidasi cache rute terkait agar kalkulasi jarak selalu segar.
  - **Graceful degradation:** Jika Valhalla atau Redis mati, jatuh ke estimasi haversine (bila selaras perilaku Go) atau `503` hanya pada `/jarak` tanpa memengaruhi endpoint peta lain.
- **Ukuran respons GeoJSON:** Pastikan batas body respons/kompresi gzip/br aktif pada `/geometri` (cache header sesuai kebijakan L4 bila perlu).
- **Audit transaksional:** CRUD gangguan jalan dan optimasi rute tercatat di `audit_log`.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **12.1 — Domain & Use Case (`crates/contexts/spasial`)** *(haversine fallback, `route_cache_key`, port `RoutingClient`/`RouteCache`)*
  - Entity: `WilayahSpasial`, `Neraca`, `Rute`, `KandidatColdStorage`, `Geometri`, `TitikDesa`, `GangguanJalan`, `HasilJarak`, `OptimasiRute`.
  - Port outbound: `SpasialRepo`, `RoutingClient`, `RouteCache`, `AuditWriter`, `Clock`.
  - Use case seluruh endpoint termasuk algoritma optimasi rute (paritas Go).
- [x] **12.2 — Adapter Data & Eksternal** *(PG live, Redis route cache `epoch`, HTTP Valhalla `reqwest` + `exclude_polygons` + Haversine fallback, `PATCH gangguan-jalan/{id}`, & solver greedy `POST optimasi-rute` selesai)*
  - `postgres-primary`: query SQLx spasial, gangguan jalan (migrasi `000133`), riwayat optimasi.
  - `routing-valhalla`: client Valhalla (`reqwest`) dengan exclude polygons untuk gangguan jalan.
  - `redis`: cache jarak/rute + invalidasi saat gangguan jalan berubah.
- [x] **12.3 — DTO & Error Mapping (`http-api/src/spasial/`)**
  - DTO seluruh 14 endpoint (termasuk GeoJSON payload).
- [x] **12.4 — Route & Handler** *(seluruh 14/14 route `/v1/spasial/*` **LIVE** + invalidasi Redis `apiv2:spasial:epoch`)*
  - Registrasi 14 endpoint di `RoutePolicy` (`logistik.kelola` untuk mutasi gangguan jalan).
- [x] **12.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **12.6 — Test & Parity Verification** *(haversine, guard `403`, & **`spasial_mock_valhalla_exclude_polygons_and_redis_epoch` lulus live** verifikasi `exclude_polygons` + increment `apiv2:spasial:epoch`; Playwright `peta.spec.ts` belum)*
  - Integration test CRUD gangguan jalan memicu invalidasi cache Redis.
  - Test `/spasial/jarak` dengan mock Valhalla + skenario Valhalla down.
  - E2E Playwright: `peta.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 14 endpoint `/v1/spasial` paritas dengan Go `apps/api`. *(14/14 route PG live + Redis cache rute + `routing-valhalla` `exclude_polygons` & fallback Haversine + solver `optimasi-rute`; uji live server Valhalla aktif & Playwright `peta.spec.ts` belum)*
- [x] Mutasi gangguan jalan otomatis menginvalidasi cache rute di Redis. *(diverifikasi `incr_epoch("apiv2:spasial:epoch")` di `spasial_mock_valhalla_exclude_polygons_and_redis_epoch`)*
- [x] Gangguan pada Valhalla tidak menjatuhkan endpoint baca peta/geometri. *(fallback `haversine_fallback_distance` terverifikasi di unit/integration test & live `GET /v1/spasial/jarak` → `200 haversine_fallback`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` → 96/96 passed, `./scripts/check_apiv2_boundaries.sh` → OK):**
  - `crates/contexts/spasial` (domain murni bebas I/O): `haversine_km`, `haversine_fallback_distance`, `route_cache_key`, entity `GangguanJalan`/`HasilJarak`, port `RoutingClient` & `RouteCache`.
  - `crates/adapters/http-api/src/spasial.rs`: 14 endpoint `/v1/spasial/*` (`POST`/`PATCH`/`DELETE /gangguan-jalan` wajib `logistik.kelola`, `POST /optimasi-rute` = `256 KB / 20s`) + OpenAPI.
- **Pembaruan 2026-12-20 (batch live 11–16):**
  - **10/10 GET live verified (`200`)**: `wilayah`, `neraca`, `rute`, `kandidat-cold-storage`, `geometri` (156 KB GeoJSON), `lokasi`, `titik-desa`, `gangguan-jalan`, `optimasi-rute`, dan `jarak` (`cached=False` → `cached=True`, `206.35 km`).
  - `POST/DELETE /v1/spasial/gangguan-jalan` live dgn `record_audit_tx` + bump Redis `apiv2:spasial:epoch`.
- **Pembaruan 2026-12-21 (adapter Valhalla & mutasi tersisa):**
  - `crates/adapters/routing-valhalla`: HTTP `reqwest` `POST {VALHALLA_URL}/route` dengan poligon oktagon `exclude_polygons` dari `gangguan_jalan` aktif, fallback otomatis ke `haversine_fallback`.
  - `PATCH /v1/spasial/gangguan-jalan/{id}` (audit transaksional + bump `apiv2:spasial:epoch`) dan solver greedy `POST /v1/spasial/optimasi-rute` (`optimasi_rute` + `audit_log`) live di `PgMedallionOps`.
  - Verified di `external_adapters_and_ml_enrich.rs` & live smoke test (`GET /v1/spasial/jarak` → `200 haversine_fallback 205.65`, `PATCH /gangguan-jalan/{random}` → `404`, `GET /optimasi-rute` → `200`, `POST /optimasi-rute` unauth → `401`).
- **Belum selesai / menyusul:**
  - Uji live terhadap server Valhalla aktif (bila di-deploy di Compose) & E2E Playwright `peta.spec.ts`.

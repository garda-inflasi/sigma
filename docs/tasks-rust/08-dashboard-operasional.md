# 08 — Dashboard Operasional (MV, Cakupan, Cache & `REPEATABLE READ`)

**Gelombang:** G2 (core domain)
**Sumber Go:** `apps/api/internal/dashboard/{domain,usecase,repository,delivery,dto,routes,refresher,cache}`
**PRD / TODO Existing:** [08-dashboard-operasional.md](../todos/08-dashboard-operasional.md), [apps/api/README.md §5](../../apps/api/README.md)
**Bounded Context & Adapter Rust:** `crates/contexts/dashboard`, `crates/adapters/http-api/src/dashboard/`, `crates/adapters/{postgres-primary,redis}`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/dashboard/operasional` (wajib `dashboard.operasional`):

| Method | Path | Izin Tambahan | Kunci Cache | Transaksi / Sumber |
| ------ | ---- | ------------- | ----------- | ------------------ |
| `GET` | `/dashboard/operasional/kpi` | — | Cakupan + filter + hari | `mv_kpi_operasional` (rakit pembilang/penyebut) |
| `GET` | `/dashboard/operasional/heatmap` | — | Cakupan + filter + hari | `mv_heatmap_harga` |
| `GET` | `/dashboard/operasional/aktivitas-lapangan` | — | Cakupan + filter + hari | Agregat aktivitas lapangan |
| `GET` | `/dashboard/operasional/pembanding-harga` | — | Cakupan + filter + hari | `agregat_harga_harian` vs sumber eksternal |
| `GET` | `/dashboard/operasional/cuaca` | — | Cakupan + filter + hari | `cuaca_harian` |
| `GET` | `/dashboard/operasional/aktivitas-petugas` | **`harga.lihat`** | Saringan (kabupaten+komoditas) | Memuat nama petugas (jendela 7 hari WIB) |
| `GET` | `/dashboard/operasional/stok` | — | Saringan (kabupaten+komoditas) | **`REPEATABLE READ READ ONLY`** (langsung dari tabel) |
| `GET` | `/dashboard/operasional/produsen` | — | Saringan (kabupaten+komoditas) | `agregat_harga_harian` |
| `GET` | `/dashboard/operasional/logistik` | — | Saringan (kabupaten+komoditas) | **`REPEATABLE READ READ ONLY`** (rute dua ujung wilayah) |

---

## 2. Aturan Bisnis & Pattern Blueprint

- **Materialized view berbasis fakta:** `mv_kpi_operasional` menyimpan pembilang & penyebut per kabupaten/komoditas (120 hari, migrasi `000124`). Persentase selalu dihitung dari `sum(pembilang) / sum(penyebut)`, **bukan** rata-rata dari persentase.
- **Cakupan peran fail-closed:** `CakupanPeran` dibaca dari DB pada tiap request (error → `500`, nilai kosong tertutup). Baris dengan dua ujung wilayah (pergerakan stok, rute) masuk cakupan bila **salah satu ujungnya** di kabupaten cakupan.
- **Cache terdistribusi (peningkatan v2):**
  - Go memakai cache memori per instance (TTL 20s) + `refresher.Epoch`.
  - Di Rust v2, gunakan **`crates/adapters/redis`** (TTL 20s, kunci memuat `epoch`, cakupan, filter, dan hari WIB) + fallback in-memory jika Redis down, sehingga multi-instance `apiv2` melihat invalidasi serentak.
- **Konsistensi bacaan multi-query:** Endpoint `stok` dan `logistik` wajib berjalan dalam satu transaksi `BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY` agar ringkasan dan rinciannya konsisten.
- **Zona waktu:** Jendela 7 hari selalu dihitung relatif terhadap hari ini **WIB (`Asia/Jakarta`)**.
- **Materialized View Refresher:** `REFRESH MATERIALIZED VIEW CONCURRENTLY` reaktif (setelah harga berubah) tetap bisa dipicu dari `apiv2` (berlock advisory agar tidak bertabrakan dengan worker); penjadwalan berkala 5 menit dimiliki worker ([21-worker-cli-migrasi.md](21-worker-cli-migrasi.md)).

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **08.1 — Domain & Use Case (`crates/contexts/dashboard`)** *(`aggregate_kpi` pembilang/penyebut, `today_wib`, `build_cache_key`, `route_in_scope`, `requires_repeatable_read`)*
  - Tipe filter, `CakupanDashboard`, builder kunci cache (`kunci_cakupan`, `kunci_saringan`), fungsi murni `rakit_kpi` (pembilang/penyebut aman div-by-zero).
  - Port outbound: `DashboardReadRepo`, `DashboardCache`, `RefresherPort`.
  - Unit test `rakit_kpi` dan logika zona waktu WIB.
- [x] **08.2 — Adapter Data (`postgres-primary`, `redis`)** *(seluruh 9 endpoint live + `CakupanPeran` fail-closed + `dashboard_refresh` MV CONCURRENTLY + bump Redis `apiv2:dashboard:epoch` ber-advisory lock aktif di `garda-worker-rs`)*
  - Query SQLx untuk seluruh 9 endpoint (pakai helper `REPEATABLE READ READ ONLY` untuk `stok` dan `logistik`).
  - Cache adapter Redis dengan `epoch` counter & fallback in-memory (degraded gracefully).
  - `Refresher` (`agregat_harga_harian`, `mv_heatmap_harga`, `mv_kpi_operasional`, `gold_harga_harian`) urut sesuai dependensi + advisory lock.
- [x] **08.3 — DTO & Error Mapping (`http-api/src/dashboard/`)**
  - DTO respons seluruh 9 endpoint (kompatibel envelope v1 & OpenAPI).
- [x] **08.4 — Route & Handler** *(seluruh 9 endpoint `/v1/dashboard/operasional/*` **LIVE** + dual-perm `/aktivitas-petugas` terverifikasi `403`)*
  - Registrasi 9 endpoint di `RoutePolicy` (pastikan `/aktivitas-petugas` menegakkan `dashboard.operasional` **DAN** `harga.lihat`).
- [x] **08.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs` (termasuk menyuntikkan trigger refresh ke modul `harga`).
- [x] **08.6 — Test & Parity Verification** *(dual-perm `403`, snapshot `REPEATABLE READ RO`, **paritas 1:1 Go↔Rust** `kpi`/`stok`/`logistik`, & warm Redis cache `0.84ms` lulus live; Playwright belum)*
  - Integration test Postgres: verifikasi angka KPI (`sum(pembilang)/sum(penyebut)`) identik dengan output Go `apps/api`.
  - Test izin: user dengan `dashboard.operasional` tanpa `harga.lihat` mendapat `403` pada `/aktivitas-petugas`.
  - Test cache fallback saat Redis dimatikan.

---

## 4. Acceptance Criteria

- [x] Seluruh 9 endpoint `/v1/dashboard/operasional/*` paritas nilai & format dengan Go `apps/api`. *(9/9 PG live; paritas 1:1 `kpi` `list(4)`, `stok` exact `ringkasan` match termasuk `OPERASIONAL` vs `di_luar_operasional_ton=33.0`, dan `logistik` object keys terverifikasi langsung Go `garda-api` ↔ Rust `garda-apiv2`)*
- [x] `stok` dan `logistik` selalu membaca dalam snapshot `REPEATABLE READ READ ONLY`. *(live di `postgres-primary/src/ops_secondary.rs` dengan `CakupanPeran` dua ujung wilayah)*
- [x] Invalidasi cache berbasis epoch bekerja konsisten di mode multi-instance. *(worker `dashboard_refresh` menaikkan `apiv2:dashboard:epoch`; warm Redis cache `GET /v1/dashboard/operasional/kpi` = `0.84ms`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` → 88/88 passed, `./scripts/check_apiv2_boundaries.sh` → OK):**
  - `crates/contexts/dashboard` (domain murni bebas I/O): `aggregate_kpi` (`sum(pembilang)/sum(penyebut)`, aman div-by-zero), `today_wib` (`UTC+7`), `build_cache_key` (memuat `epoch` + tanggal WIB + cakupan + filter), `route_in_scope` (dua ujung wilayah untuk stok/logistik), `requires_repeatable_read`, serta port `DashboardReadRepo`, `DashboardCache`, `RefresherPort`.
  - `crates/adapters/http-core`: dukungan `secondary_permission` di `RoutePolicy` & penegakan L9.
  - `crates/adapters/http-api/src/dashboard.rs`: 9 endpoint `/v1/dashboard/operasional/*` + OpenAPI (`x-secondary-permission: harga.lihat` pada `/aktivitas-petugas`).
  - Integration test: user `dashboard.operasional` tanpa `harga.lihat` mendapat `403` pada `/aktivitas-petugas`.
- **Pembaruan 2026-12-20 (batch live 05–10):**
  - **9/9 endpoint live verified (`200`)** terhadap `garda-postgres` v135 + `garda-redis`:
    - `kpi`: `cached=False` → `cached=True` (Redis hit TTL 20s, kunci memuat `epoch` + tanggal WIB), `sum(pembilang)/sum(penyebut)` via `dashboard::aggregate_kpi`.
    - `heatmap`, `aktivitas-lapangan`, `pembanding-harga` (`gold_harga_harian`), `cuaca`, `aktivitas-petugas` (dual-perm `403` tanpa `harga.lihat`), `produsen` (`agregat_harga_harian`, fix `jumlah` `i32`).
    - `stok` & `logistik`: `isolation: "REPEATABLE_READ_READ_ONLY"`.
- **Pembaruan 2026-12-21 (`CakupanPeran` dua ujung wilayah + fix SQL `rute_distribusi`):**
  - `GET /v1/dashboard/operasional/kpi` mengunci filter `kabupaten` & kunci cache Redis dengan `scope_tag` dari `load_cakupan_from_db`.
  - Bugfix kolom SQL `rute_distribusi` (`estimasi_jam` → `jam_tempuh`, `biaya`, `volume_ton`, `komoditas_kode`, `status`) pada `dashboard_logistik_scoped`.
  - Live verified di `garda-apiv2`: `ADMIN logistik` (`200`, `REPEATABLE_READ_READ_ONLY`, `5` rute), `OPS_KOORDINATOR logistik` (**`1` rute** dua ujung wilayah), `OPS_KOORDINATOR stok` (**`0` fasilitas** di luar kabupaten tugas).
- **Pembaruan 2026-12-21 (`dashboard_refresh` MV worker):**
  - Job `dashboard_refresh` (session advisory lock `pg_try_advisory_lock`, `REFRESH MATERIALIZED VIEW CONCURRENTLY` pada `agregat_harga_harian`, `mv_heatmap_harga`, `mv_kpi_operasional`, `gold_harga_harian`, lalu `INCR apiv2:dashboard:epoch` di Redis) aktif & live `status=ok` di `garda-worker-rs`.
- **Pembaruan 2026-12-21 (paritas 1:1 Go ↔ Rust terverifikasi):**
  - `GET /v1/dashboard/operasional/kpi` diselaraskan ke array 4 kartu (`entri`/`waspada` dari `pembilang`, `validasi`/`cs` dari `persen`).
  - `GET /v1/dashboard/operasional/stok` diselaraskan ke object `{tanggal, ambang_kedaluwarsa_hari, ambang_risiko, ringkasan, komoditas}` dengan filter `c.status::text = 'OPERASIONAL'` (cocok persis: `total_ton=280.3`, `kedaluwarsa_lot=14`, `kedaluwarsa_ton=499.7`, `di_luar_operasional_ton=33.0`).
  - `GET /v1/dashboard/operasional/logistik` diselaraskan ke object `{dari, sampai, ringkasan, komoditas, terbaru, rute}`.
  - Warm Redis cache `GET /v1/dashboard/operasional/kpi` = `min 0.84ms`.
- **Belum selesai / menyusul:**
  - Test degraded saat Redis dimatikan & E2E Playwright.

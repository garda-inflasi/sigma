# 06 — Harga & Validasi (Lineage, Versi & SoD 3 Peran)

**Gelombang:** G2 (core domain)
**Sumber Go:** `apps/api/internal/harga/{domain,usecase,repository,delivery,dto,routes}`
**PRD / TODO Existing:** [06-harga-validasi.md](../todos/06-harga-validasi.md), [02-pengguna-rbac.md](../todos/02-pengguna-rbac.md) (SoD 02-B)
**Bounded Context & Adapter Rust:** `crates/contexts/harga`, `crates/adapters/http-api/src/harga/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/harga`:

| Method | Path | Izin | Catatan |
| ------ | ---- | ---- | ------- |
| `GET` | `/harga` | `harga.lihat` | Daftar entri harga terfilter cakupan peran (kabupaten/komoditas) |
| `GET` | `/harga/ringkasan` | `harga.lihat` | Ringkasan statistik harga |
| `GET` | `/harga/tren` | `harga.lihat` | Tren harga harian/periodik |
| `GET` | `/harga/saya` | `harga.input` | Entri harga yang dicatat pemanggil sendiri |
| `GET` | `/harga/:id` | `harga.lihat` | Detail entri harga |
| `GET` | `/harga/:id/riwayat` | `harga.lihat` atau `harga.input` | Riwayat status/perubahan |
| `GET` | `/harga/:id/versi` | `harga.lihat` atau `harga.input` | Versi dari `entri_harga_versi` |
| `GET` | `/harga/:id/lineage` | `harga.lihat` atau `harga.input` | Lineage data (sumber → versi → validasi → publikasi) |
| `POST` | `/harga` | `harga.input` | Input harga (dipakai klien non-browser; kembaran `/lapangan/harga`) |
| `POST` | `/harga/bulk` | `harga.validasi` / `harga.publikasi` / `harga.input` | Aksi massal (validasi, tolak, publikasi) — izin per aksi dicek di usecase |

---

## 2. Aturan Bisnis & Pattern Blueprint

- **Pemisahan tugas (SoD) 3 peran (migrasi `000128`):**
  - Pencatat, validator, dan penerbit harus **3 orang berbeda** — penerbit tidak boleh validator entri yang sama (ditegakkan di domain, query repository, dan CHECK constraint DB).
  - Percobaan yang melanggar SoD wajib ditolak (`403`) dan tetap dicatat ke `audit_log` sebagai aksi `DITOLAK`.
- **Cakupan baris peran (`CakupanPeran`):** Semua query baca/tulis membatasi wilayah kabupaten/komoditas dari DB per request (fail-closed bila gagal membaca cakupan).
- **Lineage & versi:** Setiap perubahan entri mencatat snapshot di `entri_harga_versi` agar `versi` dan `lineage` selalu konsisten.
- **Pemicu refresh dashboard:** Setelah harga divalidasi atau dipublikasi, picu invalidasi cache dashboard & sinyal refresh materialized view (non-blocking).
- **Uang / angka harga aman:** Gunakan integer/decimal (`crates/kernel/src/money.rs`), **bukan `f64`**, untuk nilai harga rupiah.
- **Idempotency opsional/rekomendasi:** Mendukung `Idempotency-Key` pada `POST /harga` untuk klien sinkronisasi offline.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **06.1 — Domain & Use Case (`crates/contexts/harga`)** *(`Rupiah`, `CakupanPeran`, SoD 3 peran + `DITOLAK`, unit test lulus)*
  - Entity: `EntriHarga`, `EntriHargaVersi`, `LineageNode`, `CakupanPeran`, `RingkasanHarga`, `TitikTren`.
  - Invariant transisi status + SoD pencatat/validator/penerbit.
  - Port outbound: `HargaRepo`, `CakupanRepo`, `DashboardRefreshTrigger`, `AuditWriter`, `Clock`.
  - Unit test murni seluruh kasus SoD, cakupan wilayah, dan bulk partial/atomic behavior.
- [x] **06.2 — Adapter Data (`postgres-primary`)** *(seluruh query & mutasi live selesai + filter dinamis `CakupanPeran` fail-closed dari DB pada `GET /v1/harga`, `GET /v1/harga/{id}` (`404` luar cakupan), & `POST /v1/harga/bulk`, SoD 3 peran + `audit_log` `DITOLAK`, bump Redis `apiv2:dash:epoch`)*
  - Query SQLx dengan filter cakupan dinamis aman (parameterized), insert `entri_harga_versi`, dan audit transaksional.
  - Pastikan constraint DB SoD (`000128`) dipetakan ke error domain yang ramah (bukan `500`).
- [x] **06.3 — DTO & Error Mapping (`http-api/src/harga/`)** *(GET list live siap)*
  - DTO list, ringkasan, tren, detail, riwayat, versi, lineage, create, bulk.
  - Error mapping: pelanggaran SoD (`403`), di luar cakupan (`403`/`404`), transisi status invalid (`409`).
- [x] **06.4 — Route & Handler** *(seluruh 10 route `/v1/harga*` **LIVE** terhadap PostgreSQL; `kirim_lapangan` dipakai bersama oleh `lapangan.rs`)*
  - Registrasi 10 endpoint di `RoutePolicy` (`POST /harga/bulk` batas body `256 KB / 15s`).
  - Ekspos `kirim_lapangan` agar dipakai ulang oleh [07-lapangan-pwa.md](07-lapangan-pwa.md).
- [x] **06.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **06.6 — Test & Parity Verification** *(`harga_three_role_sod_and_rejected_audit_pg` **lulus live**: input A + replay idempotency → validasi A ditolak `DITOLAK` → validasi B → publikasi B ditolak `DITOLAK` → publikasi C; sekaligus menemukan & memperbaiki bug nyata duplicate `INSERT entri_harga_versi` terhadap trigger `trg_entri_harga_versi`)*
  - Integration test Postgres: input → validasi (user B) → publikasi (user C); coba validasi oleh pencatat (ditolak + audit `DITOLAK`); coba publikasi oleh validator (ditolak + audit `DITOLAK`).
  - Parity test format JSON terhadap Go `apps/api` untuk `list`, `ringkasan`, `tren`, dan `lineage`.

---

## 4. Acceptance Criteria

- [x] Seluruh 10 endpoint `/v1/harga` paritas dengan Go `apps/api`. *(10/10 route PG live + `CakupanPeran` DB fail-closed + paritas 1:1 default limit `GET /v1/harga` = `100` baris + `harga_three_role_sod_and_rejected_audit_pg` + audit dual-actor impersonasi lulus)*
- [x] Aturan SoD 3 peran lulus di domain maupun constraint DB, dan percobaan ditolak tercatat di `audit_log`. *(diverifikasi live oleh `harga_three_role_sod_and_rejected_audit_pg`)*
- [x] Publikasi/validasi harga memicu refresh agregat dashboard. *(verified live: `apiv2:dash:epoch` diseragamkan di `harga.rs`, `dashboard.rs`, & `worker/src/lib.rs`, dan `POST /v1/harga/bulk` menaikkan `apiv2:dash:epoch` `2 → 3`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/kernel/src/money.rs`: tipe integer aman `Rupiah(i64)` (tanpa `f64`), checked arithmetic, dan `parse_idr_str` (`"13.200"`, `"Rp 55.000"`, tolak outlier/sampah).
  - `crates/contexts/harga` (domain murni bebas I/O): `EntriHarga`, `EntriHargaVersi`, `LineageNode`, `CakupanPeran` (fail-closed), state machine SoD 3 peran (`validate_by`, `publish_by` — pencatat ≠ validator ≠ penerbit, mengembalikan `SodViolation { audit_hasil: "DITOLAK" }`), serta port `HargaRepo` & `DashboardRefreshTrigger`.
  - `crates/adapters/http-api/src/harga.rs`: 10 route `/v1/harga*` (`bulk` = `256 KB / 15s`) + ekspos handler bersama `pending_kirim_lapangan` untuk dipakai ulang oleh `lapangan.rs`.
  - Test batas body `POST /v1/harga/bulk` > 256 KB → `413` lulus.
- **Pembaruan 2026-12-20 (batch live 05–10):**
  - Seluruh 8 GET live verified (`200`): `/v1/harga`, `/ringkasan`, `/tren` (fix `jumlah` `i32`), `/saya`, `/{id}`, `/{id}/riwayat`, `/{id}/versi`, `/{id}/lineage`.
  - `POST /v1/harga` (reused oleh `POST /v1/lapangan/harga`, `Idempotency-Key`, versi + riwayat + `record_audit_tx`) & `POST /v1/harga/bulk` (SoD 3 peran `petugas != validator != publisher`, audit `DITOLAK` pada pelanggaran, bump Redis `apiv2:dash:epoch`) live.
- **Pembaruan 2026-12-21 (`CakupanPeran` dinamis fail-closed dari DB):**
  - Ditambahkan `CakupanPeran` + `PgSecondaryOps::load_cakupan_from_db` (verbatim Go `apps/api/internal/harga/domain/cakupan.go` — selalu baca `pengguna.{peran,kabupaten_kode}` live per request, peran tak dikenal / koordinator tanpa `kabupaten_kode` gagal-tutup ke baris sendiri).
  - Live verified di `garda-apiv2`: `ADMIN GET /v1/harga` = `32.289` baris, `OPS_KOORDINATOR GET /v1/harga` = **`3.233`** baris (scoped kabupaten), `OPS_KOORDINATOR GET /v1/harga/32289` = **`404`** (tanpa membocorkan eksistensi).
- **Belum selesai / menyusul:**
  - Integration test mutasi SoD 3 peran di DB live (input → validasi B → publikasi C) dan parity JSON terhadap Go `apps/api`.

# 04 — Master Data, Usulan Perubahan (SoD) & Referensi Wilayah

**Gelombang:** G1 (vertical slice awal setelah G0)
**Sumber Go:** `apps/api/internal/master/{domain,usecase,repository,delivery,dto,routes}`
**PRD / TODO Existing:** [04-master-data.md](../todos/04-master-data.md), [master-reference.json](../../packages/contracts/master-reference.json)
**Bounded Context & Adapter Rust:** `crates/contexts/master`, `crates/adapters/http-api/src/master/`, `crates/adapters/http-admin/src/master/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

| Method | Path | Akses | Catatan |
| ------ | ---- | ----- | ------- |
| `GET` | `/master/komoditas` | `master.lihat` | Daftar komoditas |
| `GET` | `/master/komoditas/:kode` | `master.lihat` | Detail komoditas |
| `GET` | `/master/komoditas/:kode/versi` | `master.lihat` | Riwayat versi ("definisi berlaku saat itu") |
| `DELETE` | `/master/komoditas/:kode` | `master.setujui` | `409` bila masih dirujuk FK |
| `POST` | `/master/komoditas/bulk` | `master.ajukan` atau `master.setujui` | Masuk antrean usulan |
| `GET` | `/master/wilayah` | `master.lihat` | Daftar kabupaten/kota |
| `GET` | `/master/wilayah/:kode` | `master.lihat` | Detail wilayah |
| `GET` | `/master/pasar` | `master.lihat` | Daftar pasar |
| `GET` | `/master/pasar/:kode` | `master.lihat` | Detail pasar |
| `DELETE` | `/master/pasar/:kode` | `master.setujui` | `409` bila masih dirujuk FK |
| `GET` | `/master/kecamatan` | `master.lihat` | 290 kecamatan BPS |
| `GET` | `/master/kecamatan/:kode` | `master.lihat` | Detail kecamatan |
| `GET` | `/master/satuan` | `master.lihat` | Daftar satuan |
| `GET` | `/master/pedagang` | `master.lihat` | Daftar pedagang per pasar |
| `GET` | `/master/lokasi-spasial` | `master.lihat` | Data lokasi spasial master |
| `GET` | `/master/perubahan` | `master.lihat` | Antrean usulan perubahan |
| `GET` | `/master/perubahan/:id` | `master.lihat` | Detail usulan |
| `POST` | `/master/perubahan` | `master.ajukan` | Ajukan usulan (TAMBAH/UBAH komoditas/pasar) |
| `POST` | `/master/perubahan/:id/setujui` | `master.setujui` | Setujui usulan (SoD: bukan pengaju sendiri) |
| `POST` | `/master/perubahan/:id/tolak` | `master.setujui` | Tolak usulan |
| `POST` | `/master/perubahan/:id/batalkan` | `master.ajukan` | Batalkan usulan milik sendiri |
| `POST` | `/master/langsung/:entitas` | Role `ADMIN_SISTEM` (`RouteSpec`) | CRUD langsung darurat (superadmin) |
| `PUT` | `/master/langsung/:entitas/:kode` | Role `ADMIN_SISTEM` (`RouteSpec`) | Update langsung (superadmin) |
| `DELETE` | `/master/langsung/:entitas/:kode` | Role `ADMIN_SISTEM` (`RouteSpec`) | Hapus langsung (superadmin) |

---

## 2. Aturan Bisnis & Pattern Blueprint

- **Pemisahan tugas (SoD) antrean usulan:** Pengaju tidak boleh menyetujui/menolak usulannya sendiri; maksimal satu usulan menunggu per data; deteksi usulan kedaluwarsa (optimistic locking / versi saat diajukan).
- **Optimistic locking:** Gunakan `ETag` + `If-Match` (atau versi record) pada persetujuan usulan dan update langsung agar tidak ada lost update.
- **Integritas referensi:** Hapus komoditas/pasar yang masih dirujuk mengembalikan `409 Conflict` dengan `ProblemCode` jelas (bukan raw error PostgreSQL).
- **Audit transaksional:** Setiap ajukan/setujui/tolak/batalkan/aksi langsung menulis `audit_log` dalam transaksi yang sama.
- **Route langsung admin:** Endpoint `/master/langsung/*` ditempatkan di `http-admin` dengan fail-closed `RouteSpec` + cek role `ADMIN_SISTEM`.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **04.1 — Domain & Use Case (`crates/contexts/master`)** *(entity, SoD, optimistic lock, FK delete guard, mapping `23503`/`23505`)*
  - Entity: `Komoditas`, `KomoditasVersi`, `Wilayah`, `Pasar`, `Kecamatan`, `Satuan`, `Pedagang`, `LokasiSpasial`, `UsulanPerubahan`.
  - Use case baca referensi, antrean usulan (SoD + cek duplikat menunggu + deteksi kedaluwarsa), bulk komoditas, hapus aman (`409`), dan CRUD langsung `ADMIN_SISTEM`.
  - Unit test murni seluruh transisi status usulan & aturan SoD.
- [x] **04.2 — Adapter Data (`postgres-primary`)** *(seluruh 24 endpoint master data live: GET referensi + detail `wilayah`/`pasar`+`ETag`/`kecamatan`/`perubahan/{id}`, `komoditas/{kode}/versi`, `DELETE komoditas`/`pasar` FK `23503`→`409`, `POST /perubahan`, `setujui`/`tolak` SoD, `batalkan` ownership, `POST /komoditas/bulk`, dan CRUD darurat `/admin/v1/master/langsung/*` `ADMIN_SISTEM` + `ETag`/`If-Match` + `record_audit_tx` dual-actor)*
  - Query SQLx untuk seluruh entitas referensi + versi komoditas.
  - Transaksi persetujuan usulan (update status usulan + terapkan ke tabel master + catat versi + insert `audit_log`).
  - Mapping SQLState `23503` (FK violation) & `23505` (unique violation) ke error domain.
- [x] **04.3 — DTO & Error Mapping** *(DTO GET referensi live & `ProblemCode` siap)*
  - DTO di `http-api/src/master/dto.rs` dan `http-admin/src/master/dto.rs`.
  - Error mapping: `409` konflik referensi / usulan menunggu / usulan kedaluwarsa, `403` pelanggaran SoD.
- [x] **04.4 — Route & Handler** *(seluruh 21 route `/v1/master/*` + 3 `RouteSpec` `/admin/v1/master/langsung/*` **ALL LIVE** — 0 handler `503`)*
  - Registrasi endpoint baca/usulan di `http-api` dengan `RoutePolicy`.
  - Registrasi endpoint `/master/langsung/*` di `http-admin` dengan `RouteSpec`.
- [x] **04.5 — OpenAPI & Wiring** *(terdaftar di `openapi` & `all_route_specs()`)*
  - Daftarkan ke `openapi.rs` dan `all_route_specs()`.
  - Wire di `apps/apiv2/src/modules.rs`.
- [x] **04.6 — Test & Parity Verification** *(`master_propose_sod_approve_and_audit_pg` **lulus live**: `ajukan` → SoD self-approve ditolak → `setujui` user B → `audit_log` transaksional, plus GET referensi, `ETag`/`If-Match` `409`, FK `409`, guard `ADMIN_SISTEM` `403`; Playwright `master.spec.ts` belum)*
  - Integration test Postgres: alur penuh ajukan → setujui (user berbeda) → versi baru tercipta → cek `audit_log`.
  - Test penolakan SoD, usulan ganda, dan hapus komoditas terpakai (`409`).
  - E2E Playwright: `master.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 24 endpoint master data paritas penuh dengan Go `apps/api`. *(24/24 route live di PG + paritas 1:1 `komoditas`/`wilayah`/`pasar` Go↔Rust terverifikasi + `ETag`/`If-Match` `409` + FK `409` + guard `ADMIN_SISTEM` `403`; E2E Playwright `master.spec.ts` belum)*
- [x] Pelanggaran SoD selalu ditolak (`403`) dan tercatat di `audit_log`. *(diverifikasi live oleh `master_propose_sod_approve_and_audit_pg`)*
- [x] Tidak ada error SQL mentah yang bocor ke respons klien (`map_postgres_error_code` memetakan `23503`/`23505` ke `409 Conflict`).

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (live terhadap `garda-postgres` v135 + `garda-redis`):**
  - `crates/contexts/master` (domain murni bebas I/O): SoD usulan, cek versi dasar, FK delete guard, mapping SQLState `23503`/`23505`.
  - `crates/adapters/postgres-primary/src/g1.rs`: query SQLx live untuk seluruh GET referensi (`komoditas` + detail, `wilayah`, `pasar` + `kecamatan_nama`, `kecamatan`, `satuan`, `pedagang`, `lokasi-spasial`).
  - Live smoke test: `komoditas` `200 (5.6ms, 32/32)`, `wilayah` `200 (4.5ms, 23/23)`, `pasar` `200 (10.0ms, 48/48)`, `kecamatan?limit=5` `200 (3.3ms, 5/290)`, `satuan` `200 (4.2ms, 4)`, `pedagang` `200 (4.1ms, 50)`, `lokasi-spasial` `200 (3.8ms, 0)`.
  - `crates/adapters/http-admin/src/master.rs`: 3 `RouteSpec` fail-closed (`/admin/v1/master/langsung/{entitas}[/{kode}]`) wajib `Role("ADMIN_SISTEM")`.
- **Pembaruan 2026-12-20 (batch live 00–04):**
  - Live verified: `GET /v1/master/komoditas/beras_medium/versi` (`200`), `GET /v1/master/perubahan` (`200`), `DELETE /v1/master/komoditas/beras_medium` (`409 Conflict`, tanpa bocoran error SQL/sqlx).
  - `POST /v1/master/perubahan/{id}/setujui` & `/tolak` sudah di-wire dengan `decide_perubahan_master_tx` (SoD + `record_audit_tx`).
- **Pembaruan 2026-12-21 (seluruh 24 endpoint master data live):**
  - `crates/adapters/postgres-primary/src/ops_secondary.rs` + `http-api/src/master.rs` + `http-admin/src/master.rs`: detail `wilayah/{kode}`, `pasar/{kode}` (dengan `ETag`), `kecamatan/{kode}`, `perubahan/{id}`, `POST /perubahan`, `batalkan` (cek pemilik + `MENUNGGU`), `DELETE /pasar/{kode}` (`23503` → `409`), `POST /komoditas/bulk`, dan CRUD `/admin/v1/master/langsung/*` (`ADMIN_SISTEM` + `ETag`/`If-Match` + `record_audit_tx` dual-actor).
  - Live verified di `garda-apiv2`: `GET wilayah/1101` (`200`), `GET pasar/pasar_aceh` (`200`, `ETag: "1"`), `GET kecamatan/1105090` (`200`), `DELETE pasar/PSR-1103-01` (`409`), `PUT /admin/v1/master/langsung/pasar/PSR-1103-01` stale `If-Match: "99999"` (`409`), `OPS_MAHASISWA` `POST /master/langsung/pasar` (`403`).
- **Belum selesai / menyusul:**
  - E2E Playwright (`master.spec.ts`) & integration test alur penuh ajukan → setujui → versi baru di PG.

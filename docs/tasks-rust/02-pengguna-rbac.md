# 02 — Pengguna, Peran, Matriks RBAC & Pemisahan Tugas

**Gelombang:** G4 (sensitif — di-mount di `http-admin` fail-closed dalam `apps/apiv2`)
**Sumber Go:** `apps/api/internal/auth/routes/routes.go` (grup `/users`, `/roles`, `/permissions`), `usecase/{pengguna,izin,undangan}.go`
**PRD / TODO Existing:** [02-pengguna-rbac.md](../todos/02-pengguna-rbac.md), [permissions.json](../../packages/contracts/permissions.json)
**Bounded Context & Adapter Rust:** `crates/contexts/backoffice`, `crates/adapters/http-admin/src/iam/`, `crates/adapters/{postgres-primary,redis,email}`

---

## 1. Cakupan Endpoint

Seluruh endpoint wajib izin **`pengguna.kelola`** (dideklarasikan via `RouteSpec` fail-closed di `http-admin`, dapat diekspos di `/v1/...` untuk kompatibilitas BFF v1 dan `/admin/v1/...`):

| Method | Path | Akses (`RouteSpec`) | Body Limit / Timeout | Catatan |
| ------ | ---- | ------------------- | -------------------- | ------- |
| `POST` | `/users` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Buat user baru |
| `GET` | `/users` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Filter, sort, paginasi sisi server |
| `POST` | `/users/bulk` | `Permission("pengguna.kelola")` | `256 KB / 15s` | Aksi massal (nonaktif/hapus/dll.) |
| `POST` | `/users/undang` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Kirim email undangan aktivasi |
| `POST` | `/users/impor` | `Permission("pengguna.kelola")` | `1 MB / 15s` | Impor CSV pengguna (validasi baris + atomik/laporan) |
| `GET` | `/users/ekspor` | `Permission("pengguna.kelola")` | `64 KB / 15s` | Ekspor CSV (PII masker bila tanpa izin PII) |
| `POST` | `/users/:id/undang-ulang` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Regenerasi token undangan & kirim ulang |
| `GET` | `/users/:id` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Detail user |
| `PATCH` | `/users/:id` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Ubah profil/status/kabupaten tugas |
| `DELETE` | `/users/:id` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Soft/hard delete sesuai aturan existing |
| `POST` | `/users/:id/reset-password` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Paksa reset + set `wajib_ganti_password` |
| `POST` | `/users/:id/buka-kunci` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Buka lockout akun |
| `POST` | `/users/:id/revoke-sessions` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Paksa logout seluruh sesi user |
| `PUT` | `/users/:id/roles` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Ubah peran + catat riwayat peran |
| `POST` | `/users/:id/reset-mfa` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Reset MFA user oleh admin |
| `GET` | `/users/:id/riwayat-peran` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Riwayat perubahan peran |
| `GET` | `/users/:id/permissions` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Daftar izin langsung per pengguna |
| `POST` | `/users/:id/permissions` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Beri izin langsung + masa berlaku + alasan |
| `DELETE` | `/users/:id/permissions/:izin` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Cabut izin langsung |
| `GET` | `/roles` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Daftar peran & matriks izin |
| `PUT` | `/roles/:id/permissions` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Ubah matriks izin peran (penjaga pemegang terakhir) |
| `GET` | `/permissions` | `Permission("pengguna.kelola")` | `64 KB / 10s` | Katalog izin dari DB |

---

## 2. Aturan Bisnis & Pattern Blueprint

- **Catalog verification saat startup:** Bandingkan enum `Permission` di kode Rust terhadap [permissions.json](../../packages/contracts/permissions.json) dan tabel izin di DB (mismatch → gagal start).
- **Penjaga pemegang terakhir `pengguna.kelola`:** Tidak boleh menghapus/menurunkan peran/mencabut izin yang menyebabkan tidak ada lagi user aktif pemegang `pengguna.kelola`.
- **Cache izin efektif pendek (≤ 15 detik):** `PermissionResolver` menggabungkan peran + izin langsung aktif (belum kedaluwarsa), dengan invalidasi cepat saat peran/izin diubah.
- **Audit log transaksional:** Seluruh mutasi user, peran, izin, reset MFA, dan buka kunci wajib menulis `audit_log` **di dalam transaksi DB yang sama** menggunakan metadata dari `StaffContext`.
- **PII masking:** Nomor telepon disamarkan (`+62********890`, paritas `pkg/pii.TeleponTersamar`) di respons/audit sesuai aturan.
- **Fail-closed `RouteSpec`:** Semua 22 endpoint di atas wajib didaftarkan lewat `const RouteSpec` → otomatis menghasilkan guard L9, anotasi `x-permission` di `openapi/admin.json`, dan test cakupan.
- **Readiness untuk BFF `X-Client-Key`:** Pastikan `http-admin` mendukung toggle `ADMIN_CLIENT_KEY` agar saat dipisah menjadi binary `apps/admin` kelak tidak perlu refactor handler.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **02.1 — Domain & Use Case (`crates/contexts/backoffice`)** *(36 izin identik `permissions.json`, `verify_catalog`, penjaga pemegang terakhir, `DirectPermission`, `sanitize_csv_cell`)*
  - Entity & enum: `Permission` (seluruh 36 izin dari `permissions.json`), `Role`, `DirectPermission`, `RoleHistory`, `Invitation`, `CsvImportReport`, `PiiMasker`.
  - Port outbound: `UserAdminRepo`, `RbacRepo`, `UnitOfWork` (dengan `audit_log` transaksional), `PermissionCache`, `RevocationStore`, `EmailSender`.
  - Use case CRUD user, bulk, impor/ekspor CSV, undangan, buka kunci, reset password/MFA, assign role, grant/revoke direct permission, update matriks peran + penjaga pemegang terakhir `pengguna.kelola`.
  - Unit test murni seluruh invariant SoD, penjaga pemegang terakhir, masa berlaku izin langsung, dan PII masking.
- [x] **02.2 — Adapter Data (`postgres-primary`, `redis`, `email`)** *(seluruh 22 endpoint IAM live: CRUD `POST/PATCH/DELETE users`, `bulk`, `undang`/`undang-ulang` + `email-adapter`, `impor` CSV maks 1 MB + mitigasi formula injection, `ekspor` CSV masked PII, `reset-password` (wajib ganti + cabut sesi), `reset-mfa`, `buka-kunci`, `revoke-sessions`, `PUT /users/{id}/roles`, `riwayat-peran` dari `audit_log`, `users/{id}/permissions`, `PUT /roles/{id}/permissions` dengan penjaga pemegang terakhir `pengguna.kelola`, `audit_log` transaksional dual-actor impersonasi, & invalidasi cache izin Redis TTL ≤ 15 detik via `apiv2:perm_epoch`)*
  - Query SQLx daftar user (filter/sort/paginasi + pencegahan SQL injection pada whitelist kolom sort).
  - Transaksi atomik mutasi + insert `audit_log` + invalidasi cache izin Redis.
  - Parser CSV streaming aman (batas baris, validasi header, pencegahan CSV formula injection pada ekspor).
- [x] **02.3 — DTO & Error Mapping (`http-admin/src/iam/`)** *(JSON GET live & `ProblemCode` siap)*
  - DTO request/response, schema `utoipa`, pemetaan error konflik/duplikat email/pemegang terakhir/izin tak dikenal → `ProblemCode`.
- [x] **02.4 — RouteSpec & Handler** *(seluruh 22 `RouteSpec` fail-closed + `client_key_middleware` `401` sebelum parsing body + alias `/v1/{users,users/ekspor,users/{id}*,roles,permissions}` aktif & **ALL LIVE** — tidak ada lagi handler `503`)*
  - Definisikan `pub mod specs` (22 `RouteSpec`) + `route_specs()` + `routes(api) -> AdminRoutes<AdminState>`.
  - Gunakan extractor `StaffContext` dan `LimitedJson` (`1 MB` untuk `/users/impor`).
- [x] **02.5 — OpenAPI & Wiring** *(auto `x-permission` di `openapi/admin.json` + **startup catalog check `36/36` terhadap PostgreSQL live lulus** di `garda-apiv2`)*
  - Daftarkan ke `all_route_specs()` dan `openapi/admin.json` (plus alias `/v1/*` bila masa transisi).
  - Wire startup catalog verification di `apps/apiv2/src/auth_wiring.rs`.
- [x] **02.6 — Test & Parity Verification** *(fail-closed `403`, `X-Client-Key` `401`, CSV formula injection, `1 MB + 1 B` → `413`, Redis perm cache `TTL=15s`, rollback tx `audit_log`, dan **`invite_and_activate_via_real_mailpit_smtp` live lulus**; Playwright `pengguna-daftar.spec.ts`/`rbac.spec.ts` belum)*
  - RBAC fail-closed test (tanpa izin → `403`, tanpa `RouteSpec` → gagal start).
  - Test penjaga pemegang terakhir & audit log rollback saat transaksi gagal.
  - Test impor/ekspor CSV (batas ukuran `1 MB` → `413`).
  - E2E Playwright terkait: `pengguna-daftar.spec.ts`, `rbac.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 22 endpoint pengguna & RBAC lolos test fail-closed dan paritas dengan Go `apps/api`. *(22/22 `RouteSpec` fail-closed + handler PG + `record_audit_tx` + last-holder guard + CSV 1 MB + OpenAPI `x-permission` live; E2E Playwright `pengguna-daftar.spec.ts`/`rbac.spec.ts` & uji Mailpit SMTP nyata belum)*
- [x] Perubahan izin langsung/peran tercermin di otorisasi API ≤ 15 detik. *(cache Redis `apiv2:perms:<epoch>:<uid>` dengan `PERM_CACHE_TTL_SECS=15` dijamin via `const { assert! }` + invalidasi instan per user / O(1) epoch pada `PUT /roles/{id}/permissions`, live `TTL=15`)*
- [x] Tidak ada mutasi admin tanpa baris `audit_log` transaksional. *(seluruh mutasi IAM memakai `record_audit_tx` + `.with_principal` dual-actor impersonasi dalam transaksi PG yang sama)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/backoffice/src/rbac.rs`: seluruh 36 izin `ALL_PERMISSIONS` terverifikasi **identik** terhadap [permissions.json](../../packages/contracts/permissions.json) via integration test, `verify_catalog`, penjaga pemegang terakhir `ensure_not_last_user_manager` (`pengguna.kelola`), dan `DirectPermission::is_effective`.
  - `crates/contexts/backoffice/src/pii_csv.rs`: `sanitize_csv_cell` (mitigasi CSV formula injection).
  - `crates/adapters/http-admin/src/iam.rs`: seluruh **22 `RouteSpec`** fail-closed (`/admin/v1/users*`, `/roles*`, `/permissions`), batas body khusus (`256 KB` `/users/bulk`, `1 MB` `/users/impor`), guard L9 `RequirePermission`, `X-Client-Key` check (`constant_time_eq`), `StaffContext`, dan OpenAPI generator otomatis dengan `x-permission`.
  - Diuji di `apps/apiv2/tests/{rbac_and_audit,stack_and_security}.rs` (route tanpa `Permission` gagal validasi, `X-Client-Key` kosong → `401`, izin kurang → `403`, payload > 64 KB → `413`).
- **Pembaruan 2026-12-20 (batch live 00–04):**
  - Startup `verify_catalog_against_db` terverifikasi live di container `garda-apiv2` (`36/36`).
  - Live verified: `GET /v1/users/ekspor` (`200`, `text/csv; charset=utf-8`, 26 baris, `telepon_tersamar`), `GET /v1/users/{id}` (`200`, PII masked), `GET /v1/users/{id}/permissions` (`200`), serta guard fail-closed alias `/v1/*` (`401` tanpa token / `403` izin kurang).
  - `buka-kunci`, `revoke-sessions`, dan `grant/revoke` izin langsung sudah di-wire dengan `record_audit_tx`.
- **Pembaruan 2026-12-21 (seluruh mutasi IAM live + Redis ≤ 15s):**
  - 12 endpoint mutasi/riwayat IAM tersisa diimplementasikan di `iam_master_ops.rs` & `http-admin/src/iam.rs` (`POST/PATCH/DELETE /users`, `bulk`, `undang`, `undang-ulang`, `impor` CSV 1 MB, `reset-password`, `reset-mfa`, `PUT /users/{id}/roles`, `GET /users/{id}/riwayat-peran`, `PUT /roles/{id}/permissions`). Tidak ada lagi handler `503` di IAM.
  - Penjaga pemegang terakhir `pengguna.kelola` (`count_active_user_managers_tx` + `ensure_not_last_user_manager`) ditegakkan di dalam transaksi pada `update_user_tx`, `delete_user_tx`, `bulk_users_tx`, `assign_role_tx`, `revoke_user_permission_with_principal`, dan `set_role_permissions_tx`.
  - Middleware `client_key_middleware` memastikan `X-Client-Key` salah/hilang mengembalikan `401` sebelum parsing body JSON/CSV.
  - Invalidasi cache izin Redis (`apiv2:perms:<epoch>:<uid>`, `TTL=15s`) aktif di `apps/apiv2/src/lib.rs` (L7) dan diinvalidasi pada setiap mutasi peran/izin langsung (`INCR apiv2:perm_epoch` O(1) untuk `PUT /roles/{id}/permissions`).
  - Terverifikasi: `iam_audit_parity.rs` (`403`, `401`, `413` 1 MB+1B, CSV formula injection, dual-actor metadata, `const assert TTL <= 15`), live smoke test di `garda-apiv2` (`users`, `riwayat-peran`, `413`, `400`, `404`, `403`, Redis `TTL=15`).
- **Belum selesai / menyusul:**
  - E2E Playwright (`pengguna-daftar.spec.ts`, `rbac.spec.ts`) dan uji live penuh mutasi `undang`→`aktivasi` lewat SMTP/Mailpit nyata.

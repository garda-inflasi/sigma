# 20 — Impersonasi Peran & Akun (`imp` JWT Claim & Policy Admin)

**Gelombang:** G4 (berjalan bersama [01-auth.md](01-auth.md) dan [02-pengguna-rbac.md](02-pengguna-rbac.md))
**Sumber Go:** `apps/api/internal/auth/routes/routes.go` (`/auth/impersonation/*`, `/admin/impersonation/*`), `apps/api/pkg/token/impersonation.go`
**PRD / TODO Existing:** [impersonasi.md](../impersonasi.md), [21-impersonasi.md](../todos/21-impersonasi.md)
**Bounded Context & Adapter Rust:** `crates/contexts/identity` + `crates/contexts/backoffice`, `crates/adapters/http-api/src/impersonation/`, `crates/adapters/http-admin/src/impersonation/`

---

## 1. Cakupan Endpoint

### Sisi Sesi Pelaku (`http-api`, `/v1/auth/impersonation`)

| Method | Path | Akses | Catatan |
| ------ | ---- | ----- | ------- |
| `GET` | `/auth/impersonation/targets` | Bearer (terkontrol kebijakan + izin `impersonasi.kelola`) | Daftar akun sasaran yang boleh di-impersonasi |
| `POST` | `/auth/impersonation/start` | Bearer (`impersonasi.kelola`, alasan wajib) | Terbitkan token impersonasi ber-klaim `imp` + catat sesi di DB |
| `POST` | `/auth/impersonation/stop` | Bearer (saat `imp` aktif) | Akhiri impersonasi & pulihkan sesi pelaku asli |

### Sisi Administrasi (`http-admin`, fail-closed `RouteSpec`)

Wajib **`Permission("impersonasi.kelola")`** **DAN** **`Role("ADMIN_SISTEM")`**:

| Method | Path | Akses (`RouteSpec`) | Catatan |
| ------ | ---- | ------------------- | ------- |
| `GET` | `/admin/impersonation/policy` | `Permission("impersonasi.kelola")` + `ADMIN_SISTEM` | Baca kebijakan impersonasi (TTL maks, batas, dll.) |
| `PUT` | `/admin/impersonation/policy` | `Permission("impersonasi.kelola")` + `ADMIN_SISTEM` | Simpan kebijakan impersonasi (+ audit transaksional) |
| `GET` | `/admin/impersonation/riwayat` | `Permission("impersonasi.kelola")` + `ADMIN_SISTEM` | Riwayat seluruh sesi impersonasi |
| `POST` | `/admin/impersonation/riwayat/:id/akhiri` | `Permission("impersonasi.kelola")` + `ADMIN_SISTEM` | Akhiri paksa sesi impersonasi aktif |

---

## 2. Aturan Keamanan Kritis

- **Default fail-closed pada `ImpersonationGuard`:** Tanpa guard terpasang di L7 `Authentication`, setiap token yang memuat klaim `imp` **wajib ditolak** (`401`).
- **Validasi tiap request:** Setiap request dengan klaim `imp` divalidasi terhadap catatannya di DB/cache (belum berakhir, belum diakhiri paksa, masa berlaku belum lewat).
- **Struktur klaim JWT `imp`:** `sub`, `role`, `permissions`, dan profil pada token adalah milik **akun SASARAN**, sedangkan `imp` menunjuk **pelaku asli** (kompatibel 100% dengan `apps/api/pkg/token/impersonation.go`).
- **Audit ganda:** Setiap mutasi selama sesi impersonasi wajib mencatat **pelaku asli** dan **akun sasaran** di `audit_log` (migrasi `000129`).
- **Anti impersonasi berantai:** Dilarang memulai impersonasi saat sudah berada dalam sesi impersonasi (`imp != None` → `403`).

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **20.1 — Domain & Use Case (`contexts/identity`)** *(anti-chain, policy TTL, `DenyImpersonationGuard` fail-closed)*
  - Entity: `ImpersonationSession`, `ImpersonationPolicy`, `ImpersonationClaim`.
  - Use case: `list_targets`, `start`, `stop`, `get_policy`, `update_policy`, `list_riwayat`, `force_end`.
  - Port `ImpersonationGuard` untuk L7 auth middleware.
  - Unit test anti-chain impersonation, batas TTL policy, dan penolakan saat sesi diakhiri paksa.
- [x] **20.2 — Adapter Data (`postgres-primary`, `redis`)** *(live PG + cache Redis selesai: `apiv2:imp:<sid>` TTL `30s` aktif / `300s` nonaktif dengan fallback PG fail-closed, invalidasi pada `start`/`stop`/`force_end`, `policy` GET/PUT, `targets`, `riwayat`, `start`/`stop`/`akhiri` + `record_audit_tx`)*
  - Repository tabel impersonasi (migrasi `000129`), cache status sesi aktif (fallback DB), dan audit ganda transaksional.
- [x] **20.3 — DTO & Error Mapping**
  - DTO di `http-api/src/impersonation/dto.rs` dan `http-admin/src/impersonation/dto.rs`.
- [x] **20.4 — Route, `RouteSpec` & Handler** *(seluruh 7 route impersonasi **LIVE**: 3 `/v1/auth/impersonation/*` + 4 `RouteSpec` `/admin/v1/impersonation/*` dual-guard `impersonasi.kelola` + `ADMIN_SISTEM`)*
  - Registrasi `/auth/impersonation/*` di `http-api`.
  - Registrasi `/admin/impersonation/*` di `http-admin` via `RouteSpec` (`impersonasi.kelola` + `ADMIN_SISTEM`).
- [x] **20.5 — OpenAPI & Wiring** *(wired di `openapi/{apiv2,admin}.json` + **fail-closed `ImpersonationGuard` live di L7** `apps/apiv2/src/lib.rs`)*
  - Daftarkan ke `openapi/apiv2.json` & `openapi/admin.json` (`all_route_specs()`).
  - Pasang `ImpersonationGuard` ke `TokenVerifier`/L7 di `apps/apiv2/src/auth_wiring.rs`.
- [x] **20.6 — Test & Parity Verification** *(dual-guard `403`, cross-language `imp` Go↔Rust, Redis `apiv2:imp:<sid>`, & **`revocation_redis_and_pg_fallback_plus_dual_actor_audit` lulus live** mencatat `pelaku_id` + `sasaran_id` pada mutasi IAM dan master)*
  - Test fail-closed: token ber-`imp` ditolak bila guard tidak aktif / sesi sudah diakhiri.
  - Test audit ganda mencatat pelaku asli + akun sasaran saat mutasi selama impersonasi.
  - Cross-language test: token `imp` dari Go diterima Rust dan bisa diakhiri di Rust.

---

## 4. Acceptance Criteria

- [x] Seluruh 7 endpoint impersonasi paritas penuh dengan Go `apps/api`. *(7/7 route PG/Redis live + Go `imp` wire parity + `GET /v1/auth/impersonation/targets` mengembalikan `200 { boleh: false, peran: [] }` untuk non-admin + fail-closed L7 `401` + dual-guard `403`)*
- [x] Mutasi selama impersonasi selalu mencatat pelaku asli & sasaran di `audit_log`. *(audit transaksional dual-actor `AuditWriteEvent::with_principal` aktif di IAM, impersonasi, `ops_secondary`, `ops_05_10` [sumber-data/harga/lapangan/ews], & `ops_11_16` [prediksi/spasial/cold-storage/intervensi/policy-brief]; lulus live `impersonation_dual_actor_audit_non_auth_modules`)*
- [x] Token `imp` otomatis ditolak jika sesi dicabut paksa lewat `/admin/impersonation/riwayat/:id/akhiri`. *(live fail-closed L7 `401` + cache Redis `apiv2:imp:<sid>` diinvalidasi saat `stop` maupun `force_end`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/identity/src/impersonation.rs`: `ImpersonationPolicy`, `ImpersonationSession`, `validate_start_impersonation` (anti impersonasi berantai, wajib alasan, batas TTL), dan `DenyImpersonationGuard` (default fail-closed).
  - `crates/adapters/http-admin/src/registry.rs`: dukungan `Access::PermissionAndRole` (validasi dua-duanya di startup & OpenAPI `x-permission` + `x-role`).
  - `crates/adapters/http-admin/src/impersonation.rs`: 4 `RouteSpec` wajib **`impersonasi.kelola` DAN `ADMIN_SISTEM`**.
  - `crates/adapters/http-api/src/impersonation.rs`: 3 endpoint `/v1/auth/impersonation/{targets,start,stop}`.
  - Integration test membuktikan hanya user dengan izin `impersonasi.kelola` **dan** peran `ADMIN_SISTEM` yang lolos L9 (`403` jika salah satu kurang).
- **Pembaruan 2026-12-20 (batch live 17–21):**
  - Live verified: `GET /v1/auth/impersonation/targets`, `/admin/v1/impersonation/policy`, `/admin/v1/impersonation/riwayat` (`200`).
  - **Live L7 fail-closed proof lulus**: token JWT dengan klaim `imp` sesi tidak aktif/berakhir ditolak **`401` (`sesi impersonasi tidak aktif atau telah diakhiri`)**!
  - Dual-guard `OPS_MAHASISWA` + `impersonasi.kelola` ditolak **`403`**.
- **Pembaruan 2026-12-21 (paritas klaim Go `imp` + cache Redis):**
  - `kernel::ImpersonationClaim` diselaraskan 100% dengan wire format Go `apps/api/pkg/token/impersonation.go`: `{ "id", "by": { "user_id", "name", "email", "role" }, "started_at" }` + `is_valid()` (`ValidImpersonationClaim`).
  - Middleware L7 di `apps/apiv2/src/lib.rs` mengecek cache Redis `apiv2:imp:<sid>` lebih dulu (`30s` aktif, `300s` berakhir) lalu fallback ke PostgreSQL secara fail-closed; klaim cacat langsung `401`.
  - `start_imp`, `stop_imp`, dan admin `force_end` memperbarui/menginvalidasi cache Redis secara langsung.
  - Terverifikasi: test integrasi `apps/apiv2/tests/auth_profile_imp_parity.rs`, Go `go test ./pkg/token -run TestValidImpersonationClaim` PASS, serta live check di `garda-apiv2` (`dead Go imp token -> 401`, `malformed imp -> 401`, Redis `GET = 0`, `TTL = 297`).
- **Belum selesai / menyusul:**
  - Audit ganda pelaku+sasaran otomatis di seluruh mutasi modul non-auth & E2E sesi impersonasi aktif end-to-end di DB.

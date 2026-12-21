# 19 — Profil Terpadu & Keamanan Akun (`/auth/me`)

**Gelombang:** G4 (berjalan bersama [01-auth.md](01-auth.md))
**Sumber Go:** `apps/api/internal/auth/routes/routes.go` (`/auth/me`, `/change-password`, `/auth/mfa/*`, `/auth/me/riwayat-sesi`), `apps/api/internal/audit/routes/routes.go` (`/auth/me/aktivitas`)
**PRD / TODO Existing:** [20-profile.md](../todos/20-profile.md)
**Bounded Context & Adapter Rust:** `crates/contexts/identity`, `crates/adapters/http-api/src/identity/`, `crates/adapters/{security,postgres-primary,redis}`

---

## 1. Cakupan Endpoint

Seluruh endpoint wajib `Bearer` (pemilik akun sendiri; lihat aturan allowlist untuk `wajib_ganti_password` & `wajib_setup_mfa`):

| Method | Path (`/v1/...`) | Catatan |
| ------ | ---------------- | ------- |
| `GET` | `/auth/me` | Profil & izin efektif akun pemanggil (tetap diizinkan saat `wajib_ganti_password`/`wajib_setup_mfa`) |
| `PATCH` | `/auth/me` | Ubah nama & nomor telepon (format E.164), catat audit `UPDATE_PROFIL` |
| `POST` | `/auth/change-password` | Ubah kata sandi (cek batas byte bcrypt, verifikasi sandi lama, hapus flag `wajib_ganti_password`) |
| `POST` | `/auth/mfa/setup` | Generate secret TOTP baru (disimpan tersegel `v1:`) + URI QR |
| `POST` | `/auth/mfa/verify` | Verifikasi OTP pertama, aktifkan MFA, terbitkan backup codes |
| `POST` | `/auth/mfa/backup-codes` | Regenerasi backup codes (wajib konfirmasi kata sandi) |
| `POST` | `/auth/mfa/disable` | Nonaktifkan MFA (wajib konfirmasi kata sandi; tolak jika peran mewajibkan MFA) |
| `GET` | `/auth/me/riwayat-sesi` | Riwayat sesi login akun sendiri |
| `GET` | `/auth/me/aktivitas` | Riwayat aktivitas audit akun sendiri (wired dari [03-audit.md](03-audit.md)) |

---

## 2. Aturan Keamanan & Kompatibilitas

- **Allowlist sesi wajib tindakan:**
  - Saat `wajib_ganti_password=true`: hanya izinkan `/auth/me`, `/auth/change-password`, `/auth/logout`.
  - Saat `wajib_setup_mfa=true`: hanya izinkan `/auth/me`, `/auth/mfa/setup`, `/auth/mfa/verify`, `/auth/logout`.
- **Konfirmasi kata sandi MFA:** `backup-codes` dan `disable` wajib memverifikasi hash kata sandi lewat `PasswordHasher` (selaras perbaikan regresi di Go `konfirmasi_kata_sandi_test.go`).
- **Validasi telepon E.164 & PII:** Simpan/validasi telepon dalam format E.164; samarkan telepon pada respons audit (`+62********890`).
- **QR code / `otpauth://`:** Kembalikan URI & QR sesuai format yang diharapkan UI `/profil`.
- **Secret redaksi:** Secret TOTP, backup codes, dan password tidak boleh muncul di log JSON.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **19.1 — Domain & Use Case (`crates/contexts/identity`)** *(allowlist wajib ganti password/MFA, E.164, kebijakan bcrypt)*
  - Use case: `get_me`, `update_me` (E.164 + audit `UPDATE_PROFIL`), `change_password`, `setup_mfa`, `verify_mfa`, `regenerate_backup_codes`, `disable_mfa`, `riwayat_sesi`.
  - Unit test validasi E.164, konfirmasi sandi untuk disable/backup-codes, dan allowlist klaim wajib.
- [x] **19.2 — Adapter Data (`postgres-primary`, `security`, `geoip`)** *(seluruh 9 endpoint live selesai: `get_me`, `PATCH /me` E.164 + masked audit, `change-password` bcrypt 12, `mfa/setup` AES-256-GCM `v1:` + QR SVG & `data:image/svg+xml;base64,...`, `mfa/verify` TOTP + `mfa_kode_cadangan`, `backup-codes` & `disable` wajib konfirmasi sandi + cek `mfa_wajib`, `riwayat-sesi` + GeoIP/UA enrichment, `aktivitas`)*
  - Enkripsi secret TOTP via `SecretCipher` (`v1:`), hash backup codes, simpan transaksi + `audit_log`.
- [x] **19.3 — DTO & Error Mapping (`http-api/src/profile.rs`)**
  - DTO respons seluruh 9 endpoint (kompatibel envelope v1 & OpenAPI).
- [x] **19.4 — Route & Handler** *(seluruh 9 route `/v1/auth/me*`, `/change-password`, `/mfa/*` **LIVE** + allowlist `wajib_ganti_password`/`wajib_setup_mfa` aktif di L7)*
  - Registrasi di `RoutePolicy` dengan flag allowlist eksplisit (`AllowWhenPasswordChangeRequired`, `AllowWhenMfaSetupRequired`).
- [x] **19.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/auth_wiring.rs`.
- [x] **19.6 — Test & Parity Verification** *(GET live `/me`/`/riwayat-sesi`/`/aktivitas`, E.164 invalid `400`, QR SVG, & **`mfa_setup_verify_backup_codes_and_disable_pg` lulus live** (`v1:` seal → TOTP anti-replay → single-use backup code → disable cek sandi); Playwright `profil.spec.ts` belum)*
  - Integration test: alur setup MFA → verify → regenerate backup codes → disable (salah password ditolak).
  - Test E.164 & audit `UPDATE_PROFIL`.
  - E2E Playwright: `profil.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 9 endpoint profil & MFA berfungsi paritas penuh dengan Go `apps/api`. *(9/9 route PG live + keyring `v1:` + QR SVG + GeoIP/UA; integration test live setup→verify→backup-codes→disable & Playwright `profil.spec.ts` belum)*
- [x] Flag `wajib_ganti_password` & `wajib_setup_mfa` memblokir endpoint di luar allowlist. *(diverifikasi unit test `identity::policy` dan live L7 `403` di `garda-apiv2`)*
- [x] Tidak ada secret TOTP atau backup code yang tercatat di log (`redact` & `SecretString` terverifikasi).

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/adapters/http-api/src/profile.rs`: 8 endpoint `/v1/auth/me`, `/change-password`, `/mfa/{setup,verify,backup-codes,disable}`, `/me/riwayat-sesi` (melengkapi `/v1/auth/me/aktivitas` di `auth.rs` = 9 endpoint profil total) + OpenAPI.
  - Kebijakan allowlist `wajib_ganti_password` & `wajib_setup_mfa` (`identity::policy`) dan kripto TOTP/AES-256-GCM `v1:`/bcrypt cost 12 (`security`) lulus unit & cross-language test.
- **Pembaruan 2026-12-20 (batch live 17–21):**
  - Live verified: `GET /v1/auth/me`, `/me/riwayat-sesi`, `/me/aktivitas` (`200`), `PATCH /v1/auth/me` telepon invalid → **`400`**.
  - `change-password`, `mfa/setup` (keyring `v1:` wired di `main.rs`), `mfa/verify` (TOTP + 8 SHA-256 backup codes), `mfa/backup-codes`, dan `mfa/disable` (cek `mfa_wajib` + konfirmasi sandi) live.
- **Pembaruan 2026-12-21 (QR SVG & GeoIP/UA):**
  - Ditambahkan `crates/adapters/security/src/qr.rs` (`encode_base32_nopad`, `build_otpauth_uri`, `render_qr_svg`, `render_qr_data_url` via `qrcode 0.14`); `/v1/auth/mfa/setup` kini mengembalikan `otpauth_uri`, `qr_svg`, dan `qr_data_url` (secret TOTP tidak pernah di-log).
  - `/v1/auth/me/riwayat-sesi` diperkaya metadata `browser`, `os`, `device_type`, serta `country`/`city` (jika `GEOIP_DB_PATH` tersedia).
- **Belum selesai / menyusul:**
  - Integration test live siklus penuh setup → verify → backup-codes → disable MFA di PostgreSQL (termasuk salah password ditolak) dan Playwright `profil.spec.ts`.

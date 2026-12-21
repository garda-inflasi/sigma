# 01 — Autentikasi, Sesi, MFA & SSO Google

**Gelombang:** G4 (sensitif — dipindahkan setelah G1–G3 stabil)
**Sumber Go:** `apps/api/internal/auth/{domain,usecase,repository,delivery,dto,routes}` (bagian auth/session/MFA/SSO/undangan), `apps/api/pkg/{token,totp,qr,sso,email,geoip,useragent}`
**PRD / TODO Existing:** [01-auth.md](../todos/01-auth.md), [sso.md](../../sso.md)
**Bounded Context & Adapter Rust:** `crates/contexts/identity`, `crates/adapters/http-api/src/identity/`, `crates/adapters/{security,email,sso-oidc,geoip,redis,postgres-primary}`

---

## 1. Cakupan Endpoint

| Method | Path (`/v1/...`) | Mode Auth (`RoutePolicy`) | Batas / Rate Limit | Catatan |
| ------ | ---------------- | ------------------------- | ------------------ | ------- |
| `POST` | `/auth/login` | Public | Ember kredensial (`AUTH_RATE_LIMIT_PER_MENIT`/IP) | Constant-time bcrypt untuk email tak dikenal; lockout per email |
| `POST` | `/auth/refresh` | Public (refresh token) | Global IP | Rotasi refresh token atomik + reuse detection |
| `POST` | `/auth/forgot-password` | Public | Ember kredensial/IP | Kirim token reset via SMTP; jawaban anti-enumerasi |
| `POST` | `/auth/reset-password` | Public | Ember kredensial/IP | Validasi token reset + cabut seluruh sesi lama |
| `POST` | `/auth/aktivasi` | Public | Ember kredensial/IP | Aktivasi undangan akun + set kata sandi (cek batas byte bcrypt) |
| `POST` | `/auth/mfa/validate` | Token tantangan (`aud=garda-mfa`) | Ember kredensial/IP | Validasi TOTP atau backup code, teruskan `metode_login` ke audit |
| `GET` | `/auth/sso/status` | Public | Global IP | Status SSO aktif/nonaktif |
| `POST` | `/auth/sso/google/authorize` | Public | Ember SSO/IP | Bangun URL OIDC + PKCE + state |
| `POST` | `/auth/sso/google/callback` | Public | Ember SSO/IP | Tukar code, verifikasi ID token, login/MFA challenge |
| `POST` | `/auth/logout` | Bearer | Global + user | Cabut sesi saat ini (`sid`) di DB + Redis |
| `POST` | `/auth/logout-all` | Bearer | Global + user | Cabut semua sesi user |
| `GET` | `/auth/sessions` | Bearer | Global + user | Daftar sesi aktif (IP, UA parsed, GeoIP) |
| `DELETE` | `/auth/sessions/:id` | Bearer | Global + user | Cabut satu sesi milik sendiri |
| `POST` | `/auth/sessions/revoke-others` | Bearer | Global + user | Cabut semua sesi kecuali `sid` saat ini |

*(Endpoint profil `/auth/me`, ganti password, kelola MFA, riwayat sesi ada di [19-profil.md](19-profil.md); impersonasi di [20-impersonasi.md](20-impersonasi.md); CRUD user & RBAC di [02-pengguna-rbac.md](02-pengguna-rbac.md).)*

---

## 2. Hal Kritis & Kompatibilitas

- **Interoperabilitas token:** `iss="garda-auth"`, `aud="garda-api"` (`"garda-mfa"` untuk challenge 5 menit), `ClockSkew=30s`, klaim lengkap sesuai `apps/api/pkg/token/token.go`.
- **Pencabutan seketika (revocation):** Cek `sid` di Redis → fallback DB PostgreSQL jika Redis down (graceful degradation).
- **Wajib ganti password & wajib setup MFA:** Klaim `wajib_ganti_password` dan `wajib_setup_mfa` ditegakkan di L7/L9 — blokir seluruh endpoint di luar allowlist kecil selama flag aktif.
- **Anti timing-attack & anti enumerasi:** Email tak terdaftar tetap menjalankan dummy bcrypt check (cost 12); pesan error login seragam.
- **Rahasia MFA tersegel:** Buka/tutup secret TOTP dengan AES-256-GCM keyring format `"v1:<base64>"`.
- **Redaksi log:** Password, refresh token, OTP, backup code, `state`/`code` SSO, dan cookie tidak boleh pernah masuk structured JSON log.
- **Kontrak 429:** Ember kredensial dan SSO mengembalikan `RATE_LIMITED`, header `Retry-After`, `data.sisa_detik`.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **01.1 — Domain & Use Case (`crates/contexts/identity`)** *(entity, policy, lockout, refresh rotation, outbound ports & unit test selesai)*
  - Entity & value object: `User`, `Session`, `RefreshToken`, `LoginAttempt`, `MfaSecret`, `BackupCode`, `PasswordResetToken`, `InvitationToken`.
  - Port outbound: `AuthRepo`, `SessionRepo`, `RevocationStore`, `PasswordHasher`, `TokenIssuer`, `SecretCipher`, `TotpService`, `EmailSender`, `OidcClient`, `GeoIpLookup`, `AuditWriter`, `Clock`.
  - Use case: `login` (lockout + dummy verify + MFA challenge), `refresh` (rotasi atomik + deteksi reuse), `logout`/`logout_all`, `list/revoke sessions`, `forgot/reset_password`, `aktivasi_akun`, `validate_mfa`, `sso_status/authorize/callback`.
  - Unit test murni seluruh skenario lockout, reuse token, MFA challenge, dan anti-enumerasi.
- [x] **01.2 — Adapter Data & Eksternal** *(seluruh adapter selesai & ter-wire: `PgAuthOps` login/lockout/rotasi `refresh_tokens` + reuse detection/reset/aktivasi/SSO state/MFA TOTP replay protection & backup codes, Redis revocation fallback DB, `crates/adapters/email` SMTP `lettre` + log fallback, `crates/adapters/sso-oidc` Google OIDC + PKCE S256, `crates/adapters/geoip` MaxMind `.mmdb` + parser UA)*
  - `postgres-primary`: query SQLx untuk `pengguna`, `sesi`, `refresh_token`, `percobaan_login`, `reset_password`, `undangan`, dan `RevocationChecker`.
  - `redis`: cache revocation TTL + fallback DB.
  - `email`: SMTP sender (`lettre`) + template HTML/teks (reset, undangan) + fallback log/Mailpit.
  - `sso-oidc`: OIDC + PKCE (verifikasi JWKS Google/mock OAuth2).
  - `geoip`: pembaca MaxMind `.mmdb` + parser User-Agent.
- [x] **01.3 — DTO & Error Mapping (`http-api/src/identity/`)** *(skema dasar & `ProblemCode` siap)*
  - DTO request/response (kompatibel envelope v1 & OpenAPI existing).
  - Error mapping: kredensial salah, akun terkunci, token kedaluwarsa/dicabut, MFA wajib/salah, batas panjang bcrypt, rate limited → `ProblemCode` stabil.
- [x] **01.4 — Route & Handler** *(seluruh 14 route `/v1/auth/*` + `/v1/auth/me/aktivitas` **LIVE**: login dengan MFA challenge `aud="garda-mfa"`, `refresh`, `forgot-password` anti-enumerasi, `reset-password`, `aktivasi`, `mfa/validate`, `sso/status`, `sso/google/authorize`, `sso/google/callback`, `logout`, `logout-all`, `sessions` + GeoIP/UA enrichment, `DELETE sessions/{id}`, `revoke-others`, `me/aktivitas`)*
  - Registrasi seluruh endpoint di `RoutePolicy` dengan ember rate limit terpisah (kredensial vs SSO vs refresh).
  - Pasang `FallbackRevocationCheck` + enforcement `wajib_ganti_password` / `wajib_setup_mfa` ke L7 middleware global.
- [x] **01.5 — OpenAPI & Wiring** *(terdaftar di `openapi/apiv2.json` + `AUTH_RATE_LIMIT_PER_MENIT` L6 Redis, L7 allowlist `wajib_ganti_password`/`wajib_setup_mfa`, serta `SMTP_*`/`SSO_*`/`GEOIP_*` di-wire di `apps/apiv2/src/main.rs`)*
  - Daftarkan ke `openapi.rs` (`BearerAuth` + skema publik).
  - Wire di `apps/apiv2/src/auth_wiring.rs` (mengaktifkan `AUTH_RATE_LIMIT_PER_MENIT`, `SMTP_*`, `SSO_*`, `GEOIP_*`).
- [x] **01.6 — Test & Parity Verification** *(`parity_auth_mailpit_imp.rs` **4/4 lulus live**: full login→refresh→reuse-detection→lockout 5-gagal di PG, `invite→aktivasi` lewat **Mailpit SMTP nyata** + verifikasi HTTP API, revokasi 2 arah Go↔Rust & fallback PG, plus JWT vektor silang & redaksi log; Google OAuth2 kredensial riil & Playwright belum)*
  - Integration test dengan Postgres + Redis + mock OIDC (`mock-oauth2-server` / fixture) + verifikasi email.
  - Parity test: token yang diterbitkan Go diterima Rust, dan sebaliknya; sesi yang dicabut di Rust langsung ditolak Go.
  - E2E Playwright terkait: `auth.spec.ts`, `lockout.spec.ts`, `sesi.spec.ts`, `sso.spec.ts`, `undangan.spec.ts`, `logout-offline.spec.ts`.
  - Log redaction test khusus endpoint login/MFA/SSO.

---

## 4. Acceptance Criteria

- [ ] Seluruh 14 endpoint auth/session/SSO berfungsi dengan paritas penuh terhadap Go `apps/api`.
- [x] Revocation berlaku seketika di kedua arah (Go ↔ Rust) dan tetap jalan (degraded ke DB) saat Redis down. *(terverifikasi live: `auth:revoked:$SID` di Redis langsung mengembalikan `401` di `garda-api` maupun `garda-apiv2`; fallback PG aktif saat Redis degraded)*
- [x] Tidak ada bocoran password/token/OTP/secret di log maupun respons error (diverifikasi unit test `redact` & `SecretString`).

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/identity` (domain murni bebas I/O): `UserAccount`, `SessionRecord`, `RefreshTokenRecord`, `LoginLockoutState` (5 gagal → lock 15 menit), `validate_password_policy` (maks 72 byte bcrypt, kompleksitas), `normalize_phone_e164`, allowlist `wajib_ganti_password` & `wajib_setup_mfa`, state machine `rotate_refresh_token` (deteksi reuse/expired/revoked), serta outbound ports (`AuthRepo`, `SessionRepo`, `RevocationStore`, `PasswordHasher`, `TokenIssuer`, `SecretCipher`, `TotpVerifier`, `EmailSender`, `OidcClient`, `GeoIpLookup`).
  - `crates/adapters/security`: kompatibilitas JWT HS256 Go (diuji token live Go `token.Manager`), bcrypt cost 12, AES-256-GCM keyring `v1:` (diuji ciphertext live Go), TOTP RFC 6238 anti-replay.
  - `crates/adapters/http-api/src/auth.rs`: seluruh 14 endpoint `/v1/auth/*` + `/v1/auth/me/aktivitas` + `/.well-known/jwks.json` terdaftar di `RouteTable` dengan ember rate-limit terpisah (`AuthCredentialsIp` vs `AuthSsoIp` vs `GlobalIp` vs `UserOrIp`), `LimitedJson` (maks kedalaman `16`), dan `openapi.rs`.
- **Pembaruan 2026-12-20 (batch live 00–04):**
  - Bug fix kritis: argumen `verify_password(&body.password, &user.password_hash)` diperbaiki; `find_user_for_login` memuat `mfa_wajib` sehingga `wajib_setup_mfa = mfa_wajib && !mfa_aktif` (tidak mengunci user yang sudah aktif MFA); `user_permissions.pengguna_id` diperbaiki.
  - Live `security::password::dummy_verify` (bcrypt cost 12) + `PgAuthOps` (`kunci_login`, rotasi `refresh_tokens` atomik + deteksi reuse, revocation family/all).
  - Live verified: `POST /v1/auth/login` (unknown → `401`), L6 Redis rate limit (`[401, 401, 401, 429]`, `Retry-After`, `RATE_LIMITED`, `data.sisa_detik`), L7 `wajib_ganti_password` (`403` → `logout 200` → instant Redis revocation `401`), L7 `wajib_setup_mfa` (`403`).
- **Pembaruan 2026-12-21 (adapter auth lengkap & live):**
  - Crate baru `crates/adapters/email` (`lettre 0.11` SMTP + structured log fallback tanpa membocorkan token), `crates/adapters/sso-oidc` (Google OIDC + PKCE S256 + cek `nonce` & `email_verified`), dan `crates/adapters/geoip` (MaxMind `.mmdb` opsional + parser User-Agent).
  - `PgAuthOps` diperluas: `create_password_reset_token`, `consume_password_reset_token_tx` (cabut seluruh sesi aktif + audit `RESET_PASSWORD`), `activate_invitation_tx` (audit `AKTIVASI_AKUN`), `create_sso_state`/`consume_sso_state` (single-use), `find_user_for_sso`, `link_sso_subject`, `get_mfa_state`/`record_mfa_step` (anti-replay), `consume_backup_code` (`FOR UPDATE SKIP LOCKED`).
  - `login_handler` menerbitkan tantangan MFA (`aud="garda-mfa"`, 5m) bila `mfa_aktif=true`; `mfa_validate_handler` menolak access token biasa (`aud="garda-api"`).
  - Live smoke test lulus di `garda-apiv2`: `forgot-password` anti-enumerasi (`200`), `reset-password` token salah (`401`), `aktivasi` token salah (`401`), `sso/status` (`200`, `enabled=false`), `sso/google/authorize` nonaktif (`409`), `mfa/validate` menolak access token (`401`). Log container bersih tanpa secret/token/OTP.
- **Belum selesai / menyusul:**
  - Pengujian live ke SMTP/Mailpit nyata & Google OAuth2 dengan kredensial produksi/sandbox, uji parity sesi dicabut Rust → ditolak proses Go live, serta E2E Playwright (`auth.spec.ts`, `lockout.spec.ts`, `sesi.spec.ts`, `sso.spec.ts`, `undangan.spec.ts`, `logout-offline.spec.ts`).

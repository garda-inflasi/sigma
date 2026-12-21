# 15 — Refactor IAM: `auth` (#01), `users/rbac` (#02), `audit` (#03), `profile` (#19) & `impersonation` (#20)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 3 (Read Models, Master/CS & IAM) — **DIMIGRASIKAN TERAKHIR** |
| **Requirement ID** | `CTX-01`, `CTX-02`, `CTX-03`, `CTX-19`, `CTX-20` |
| **Jenis PR** | Refactor Arsitektur + Fix UI RBAC (`rbac.spec.ts` #8–#10) |
| **Prasyarat** | `06` *(disarankan dijalankan terakhir setelah `07`–`14` stabil karena menyentuh middleware auth lintas route!)* |
| **Dapat Paralel Dengan** | Tidak *(PR risiko tertinggi PRD §10)* |
| **ADR Terkait** | **ADR-01** (`http-admin` feature + `security`), **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-06** (atomic `audit_tx`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3–2.5, §5.3 (`CTX-01`..`03`, `19`, `20`), §6 (`NFR-02`), §7, §9.3, §10 |
| **Status** | `[~]` Selesai `domain::iam` (domain, 11 ports, 5 services), `pg-app/repos/iam.rs`, & hapus seluruh 4 `if let Ok` di `auth.rs`/`profile.rs`; cutover route & verifikasi `rbac.spec.ts` #8–#10 dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/15-refactor-iam-auth-rbac-audit.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-01..03, CTX-19, CTX-20).

PERINGATAN: Ini adalah migrasi berisiko tertinggi (PRD §10) karena menyentuh middleware autentikasi/RBAC/audit lintas seluruh endpoint. Jalankan HANYA setelah Golden Slice & modul domain lain (`06`–`14`) stabil!

Sumber existing:
- Context lama: `crates/contexts/identity`, `crates/contexts/backoffice`
- SQL lama: `crates/adapters/postgres-primary/src/{auth_ops,iam_master_ops,audit_tx,domain,ops_17_21}.rs`
- Route lama:
  * `crates/adapters/http-api/src/{auth,profile,impersonation}.rs` (auth: 2× `if let Ok`, profile: 2× `if let Ok`)
  * `crates/adapters/http-admin/src/{access,audit,iam,impersonation,lib,live,openapi,registry}.rs`
- Trait `identity` (10 output port + 1 guard aktif):
  `AuthRepo`, `SessionRepo`, `RevocationStore`, `PasswordHasher`, `TokenIssuer`, `SecretCipher`, `TotpVerifier`, `EmailSender`, `OidcClient`, `GeoIpLookup`, `ImpersonationGuard` (`DenyImpersonationGuard`)

Tujuan PR ini:
1. Buat `crates/domain/src/iam.rs` + `iam/{domain,ports,service}.rs` (self-named, tanpa `mod.rs`, 0 `axum`/`sqlx`/`redis`):
   - `domain/{auth,rbac,profile,impersonation}.rs`: invariants sesi/token/SSO, role/permission/`CakupanPeran` fail-closed non-optional, validasi profil E.164, guard impersonasi `DenyImpersonationGuard` (fail-closed).
   - `ports.rs`: satukan output port aktif saja (tanpa trait `*UseCase` spekulatif).
   - `service/{auth,rbac,audit,profile,impersonation}.rs`: concrete services dengan `#[tracing::instrument]`, tanpa menelan error.
2. Buat `crates/pg-app/src/repos/iam.rs` dan `crates/pg-app/src/repos/audit.rs`:
   - `repos/iam.rs`: pindahkan seluruh SQL dari `auth_ops.rs`, sisa IAM dari `iam_master_ops.rs`, `effective_permissions` dari `domain.rs`, dan SQL profil/impersonasi dari `ops_17_21.rs`. Pertahankan:
     * last-holder guard `pengguna.kelola`,
     * bypass/invalidasi cache izin Redis TTL ≤ 15 detik (`has_expiring_direct_permission`),
     * `401 PERMISSIONS_CHANGED` bila token basi setelah mutasi izin,
     * Go parity `GET /v1/auth/impersonation/targets` (`200 { boleh: false, peran: [] }` untuk non-admin),
     * `change_password` menerbitkan token segar.
   - `repos/audit.rs`: pindahkan append-only/query audit & `verify_audit_chain_live` (`garda-audit-v1`, parity `{items, next_cursor}`). Pastikan **dual-actor atomic `audit_tx`** (`pelaku_id` + `sasaran_id`) di seluruh mutasi IAM/impersonasi.
3. Wire 10 output port `iam` di `crates/infra-clients` (features: `valkey`, `email`, `geoip`, `sso`, `security`) → `apps/apiv2/src/state.rs` (`AppState` + `FromRef`).
4. Migrasikan seluruh route:
   - `auth` (14+1 route), `profile` (9 route), `impersonation` (7 route), `users`/RBAC (22 route), `audit` (4 route) ke `State<AppState>` + `FromRef` dengan `#[deny(deprecated)]` (nol `G1LiveDeps`/`AdminLiveDeps`!).
   - Hapus seluruh `if let Ok(...)` di `auth.rs` (2 tempat) dan `profile.rs` (2 tempat).
   - Pertahankan **fail-closed `RouteSpec` registry** (`http-admin`, di balik `feature = "admin"` sesuai ADR-01) dan guard `X-Client-Key` BFF + `RequirePermission` + redaksi log (`Authorization`, `Cookie`, `X-Client-Key`, password, token, OTP, secret).
   - Pertahankan batas CSV impor 1 MB (`413`) & sanitasi CSV formula injection.
5. Perbaiki celah UI RBAC `rbac.spec.ts` #8–#10 (dialog `Izin langsung` di `/pengguna` — cek apakah penyebabnya ada di shape response `GET /v1/users` / `PUT /v1/users/{id}/permissions` atau selector tombol aksi di UI; catat jujur dan perbaiki minimal yang diperlukan).
6. Verifikasi `verify-audit` (`valid: true, jumlah_masalah: 0`), revokasi dua arah Go↔Rust, fallback PG saat Redis down, alur login/refresh/reuse-detection/lockout, MFA, dan dual-actor impersonasi audit.

Guardrails:
- JANGAN hapus `crates/contexts/{identity,backoffice}` atau `crates/adapters/http-admin` sebelum Task `16`.
- Jangan ubah atau tampilkan isi `.env` (khususnya `SMTP_*`, `SSO_GOOGLE_*`, keyring/JWT secrets).
- Pertahankan kemampuan rollback instan Caddy ke `api:8080`.
```

---

## Scope & Konteks Teknis Aktual
- **Cakupan Endpoint (57 route):**
  - `#01` Auth & SSO (14+1 route)
  - `#02` Pengguna & RBAC (22 route)
  - `#03` Audit Trail (4 route)
  - `#19` Profil (9 route)
  - `#20` Impersonasi (7 route)
- **Target File Baru:**
  ```text
  crates/domain/src/iam.rs
  crates/domain/src/iam/{domain,ports,service}.rs
  crates/domain/src/iam/domain/{auth,rbac,profile,impersonation}.rs
  crates/domain/src/iam/service/{auth,rbac,audit,profile,impersonation}.rs
  crates/pg-app/src/repos/{iam,audit}.rs
  ```
- **Catatan `if let Ok`:** `auth.rs` (2 tempat), `profile.rs` (2 tempat) wajib dihilangkan.

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah skema `audit_log` atau memodifikasi baris historis (rantai hash `garda-audit-v1` harus tetap 100% `VALID`).
- Tidak mematikan `garda-api` Go sebelum Task `16` (2× Playwright E2E penuh).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo test -p domain -p pg-app -p infra-clients -p apiv2
cargo deny check
cargo xtask check-arch
# Verifikasi rantai hash audit bila DB lokal aktif:
# docker exec garda-apiv2 /usr/local/bin/apiv2 verify-audit
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] Seluruh kontrak port IAM aktif (`AuthRepo`, `SessionRepo`, `RevocationStore`, `PasswordHasher`, `TokenIssuer`, `SecretCipher`, `TotpVerifier`, `EmailSender`, `OidcClient`, `GeoIpLookup`, `AuditQueryRepo`) + `DenyImpersonationGuard` fail-closed selesai di `crates/domain/src/iam/` tanpa trait `*UseCase` spekulatif.
- [ ] Seluruh 57 route IAM bebas `G1LiveDeps`/`AdminLiveDeps` dengan `#[deny(deprecated)]` *(4× `if let Ok` di `http-api/src/auth.rs` & `profile.rs` sudah diganti `match` dengan logging eksplisit; cutover penuh menunggu Task `16`)*.
- [x] Unit test domain `iam` (`crates/domain/tests/iam_service.rs`: normalisasi email, last-holder guard `pengguna.kelola`, E.164 phone, password policy, `DenyImpersonationGuard`) hijau tanpa DB/Redis/Axum.
- [ ] Test parity live auth/MFA/lockout/revokasi Go↔Rust, `verify-audit`, & `rbac.spec.ts` #8–#10 (10/10) pasca cutover `AppState`.
- [x] Helper `count_other_pengguna_kelola_holders` tersedia di `crates/pg-app/src/repos/iam.rs` & `cargo xtask check-arch` lulus (`[WARN-LEGACY]` tercatat hingga Task `16`).

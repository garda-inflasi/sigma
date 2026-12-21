# 00 — Arsitektur, Fondasi & Parity Harness (`apps/apiv2`)

**Gelombang:** G0 (prasyarat seluruh fitur)
**Sumber Go:** `apps/api/cmd/api/main.go`, `apps/api/internal/modules/registry.go`, `apps/api/internal/platform/*`, `apps/api/pkg/{cache,crypto,database,errors,idx,logger,middleware,pii,response,swagger,token,useragent}`
**Referensi:** [ARCHITECTURE.md](../ARCHITECTURE.md), [SKEMA-DATABASE.md](../SKEMA-DATABASE.md), [openapi.yaml](../../packages/contracts/openapi.yaml), [permissions.json](../../packages/contracts/permissions.json)

---

## 1. Struktur Cargo Workspace & Merged `apps/apiv2`

```text
garda-inflasi/
├── Cargo.toml                           # Workspace root (tambahkan atau di apps/apiv2/Cargo.toml jika terisolasi)
├── apps/
│   ├── api/                             # Go v1 (tetap hidup selama masa transisi Strangler Fig)
│   ├── apiv2/                           # Rust v2 (merged binary: Public API + Admin/Backoffice + CLI)
│   │   ├── src/
│   │   │   ├── main.rs                  # Composition root tipis + CLI (serve, healthcheck, openapi, migrate, seed)
│   │   │   ├── auth_wiring.rs           # Wiring identity, backoffice, impersonasi, RBAC catalog check
│   │   │   ├── modules.rs               # Wiring use case domain -> http-api & http-admin
│   │   │   ├── s2s.rs                   # Placeholder/wiring HMAC S2S + replay nonce store
│   │   │   └── seeds.rs                 # Registry SQL seeder per profil (system, bootstrap, demo)
│   │   └── tests/                       # Process/smoke test binary `apiv2`
│   └── worker/                          # Binary worker Rust (dibangun di task 21; fase awal boleh tetap Go)
├── crates/
│   ├── kernel/                          # Kontrak murni lintas context (ID, Clock, Auth, Audit, Outbox, Pagination, Error)
│   ├── runtime/                         # Config, telemetry, metrics, ops server (:9090), readiness, db pool, migration/seed runner, secret
│   ├── contexts/                        # Bounded context murni (tanpa axum, sqlx, redis, object_store)
│   │   ├── identity/
│   │   ├── backoffice/
│   │   ├── master/
│   │   ├── ingestion/
│   │   ├── harga/
│   │   ├── lapangan/
│   │   ├── dashboard/
│   │   ├── ews/
│   │   ├── prediksi/
│   │   ├── spasial/
│   │   ├── cold-storage/
│   │   ├── intervensi/
│   │   ├── policy-brief/
│   │   ├── kpi/
│   │   ├── siklus/
│   │   └── ml/
│   ├── adapters/
│   │   ├── http-core/                   # 9-Layer stack, RouteTable, ClientIp, Redact, Headers, RateLimit, Auth, CSRF, LimitedJson, Problem, Health
│   │   ├── http-api/                    # Adapter /v1, /s2s/v1, /v1/webhooks/*, /.well-known/jwks.json
│   │   ├── http-admin/                  # Adapter /admin/v1 (fail-closed RouteSpec + x-permission + X-Client-Key + StaffContext)
│   │   ├── postgres-common/             # Pool, migrator, seeder, advisory lock, outbox, SQL helpers
│   │   ├── postgres-primary/            # Implementasi repo & UoW untuk primary_db
│   │   ├── object-store/                # Adapter S3/MinIO (Parquet arsip/delta, manifest.json, foto/artefak opsional)
│   │   ├── redis/                       # Client, Lua GCRA rate limiter, lock, revocation, pub/sub SSE, route cache
│   │   ├── security/                    # JWT (HS256 compat Go + EdDSA target v2), bcrypt 12, Argon2id, AES-256-GCM keyring v1:, HMAC, TOTP, CSPRNG
│   │   ├── email/                       # SMTP (lettre) + log sink
│   │   ├── sso-oidc/                    # OIDC + PKCE client (Google)
│   │   ├── geoip/                       # MaxMind MMDB reader
│   │   ├── webpush/                     # WebPush VAPID sender
│   │   ├── routing-valhalla/            # HTTP client Valhalla + fallback
│   │   ├── llm-claude/                  # Client Anthropic API + template fallback
│   │   └── ingestion-connectors/        # Konektor PIHPS, BMKG, BPS, Bapanas, OpenWeather + Fetcher (rate limit/robots/retry/CB)
│   └── testkit/                         # Helper testcontainers Postgres/Redis/MinIO, JWT helper, fakes
├── openapi/
│   ├── apiv2.json                       # Generated dari `apiv2 openapi`
│   └── admin.json                       # Generated khusus spec fail-closed (dengan x-permission)
└── migrations/                          # Symlink/referensi ke db/migrations selama transisi Go v1 -> Rust v2
```

> **Catatan Isolasi Admin:** Meski di fase ini `http-api` dan `http-admin` di-mount ke satu binary `apps/apiv2`, **dependency rule wajib dijaga**: `http-api` tidak boleh mengimpor `http-admin`, dan `http-admin` tidak boleh mengimpor `http-api`. Untuk route operasional/admin existing (seperti `/v1/users`, `/v1/roles`, `/v1/permissions`, `/v1/admin/impersonation`, `/v1/audit`, `/v1/master/langsung`), implementasi memakai `RouteSpec` + `RequirePermission` di `http-admin` dan dapat diekspos di alias path v1 maupun prefix `/admin/v1/*` sesuai kebutuhan cutover.

---

## 2. Core Patterns yang Wajib Ada Sebelum Fitur Pertama

### 2.1 Dual-Port & CLI Subcommand (`apps/apiv2`)
- **App port:** `:8080` (`APP_ADDR`).
- **Ops port internal:** `:9090` (`OPS_ADDR`) — hanya melayani `/metrics` (Prometheus), `/healthz`, dan `/readyz`. Tidak diekspos melalui Caddy publik.
- **CLI subcommands:**
  - `serve` (default; mendukung `--no-migrate`)
  - `healthcheck` (HTTP GET ke `http://127.0.0.1:9090/readyz` untuk Docker/K8s)
  - `openapi` (cetak OpenAPI JSON ke `stdout` → simpan ke `openapi/apiv2.json` & `openapi/admin.json`)
  - `migrate [--dry-run]` (advisory lock; transisi memakai `db/migrations` yang sama)
  - `seed --profile {system|bootstrap|demo}` (wajib menolak `demo` bila `APP_ENV=production`)

### 2.2 9-Layer HTTP Middleware Stack (Pre-Routing, Satu `ServiceBuilder`)
Deklarasi atas → bawah = luar → dalam pada **satu `ServiceBuilder`**, memakai `RouteTable` (`matchit`) untuk mencocokkan `RoutePolicy` sebelum routing:

- **L1 `TrustedProxy`:** Ekstraksi `ClientIp` dari `X-Forwarded-For` hanya bila remote addr masuk CIDR `TRUSTED_PROXIES`.
- **L2 `RequestId` & Tracing:** Generate/validasi `x-request-id`, match route template, structured JSON log + redaksi secret/PII (`Authorization`, `Cookie`, `X-Client-Key`, password, token, OTP, secret API), metrik RED (Rate/Errors/Duration).
- **L3 `BodyLimit` & `Timeout`:** Tolak `413` dan `504` sebelum menyentuh kripto/DB. Default `64 KB / 10s`; data/upload besar `256 KB` (atau khusus foto lapangan sesuai batas existing); webhook & impor CSV/batch `1 MB / 15s`.
- **L4 `SecurityHeaders`:** HSTS (hanya jika TLS / delegasi Caddy sesuai kontrak RFC 6797), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, `Permissions-Policy`, `Cross-Origin-Opener-Policy`, CSP, `Cache-Control: no-store` (kecuali JWKS publik).
- **L5 `CORS`:** Allowlist origin eksak dari `APP_ALLOWED_ORIGINS` (tanpa `*` + credentials). **Mati total** untuk route `/admin/v1/*`.
- **L6 `RateLimiter`:** Distributed GCRA di Redis + fallback in-memory jika Redis down. Scope: global per IP, ember kredensial auth per IP (`AUTH_RATE_LIMIT_PER_MENIT`, bawaan 10/m), ember SSO terpisah, per `user_id`/`staff_id:ip`, dan per `provider+ip` (webhook).
- **L7 `Authentication`:**
  - `http-api`: Bearer JWT (`aud=garda-api`) + cek revocation (Redis → fallback DB) + resolver izin efektif + guard impersonasi (`imp`). Mendukung `Public`, `OptionalBearer`, `Bearer`, `CookieSession`, dan `S2sHmac`.
  - `http-admin`: `X-Client-Key` (jika diaktifkan via env/BFF) → JWT staf/admin (`aud=garda-api` saat kompatibilitas v1 atau `aud=garda-admin` saat dipisah) → cache permission.
- **L8 `CSRF`:** Validasi `Origin` + HMAC terikat sesi hanya untuk mutasi cookie. No-op untuk Bearer/S2S/Admin BFF.
- **L9 `Authorization`:** Guard ownership/scope/RBAC (`RequirePermission`, `RequireAnyPermission`, `RequireRole`). Untuk `http-admin` wajib fail-closed dari `RouteSpec`.
- **Inner `CatchPanic`:** Tangkap panic, log tanpa bocor ke klien, normalisasi seluruh error ke `application/problem+json` (atau envelope compat).

### 2.3 Kompatibilitas dengan Go `apps/api` (Wajib Selama Transisi)
- **Format Error & Response (Keputusan Transisi):**
  - Default v2 mengikuti **RFC 9457 `application/problem+json`** (`type`, `title`, `status`, `detail`, `code`, `request_id`).
  - Sediakan **response compatibility adapter** opsional untuk `/v1/*` yang membungkus payload `{ code, message, data?, ml?, data_env? }` agar BFF Next.js & e2e existing tetap bisa berpindah bertahap lewat Caddy tanpa perubahan serentak. Kontrak 429 (`RATE_LIMITED`, `Retry-After`, `data.sisa_detik`) tetap dipertahankan.
- **JWT Interoperabilitas:**
  - Terima `HS256` dengan `JWT_SECRET`, `iss = "garda-auth"`, `aud = "garda-api"` (challenge MFA: `"garda-mfa"`), `ClockSkew = 30s`, klaim `user_id`, `role`, `permissions`, `wajib_ganti_password`, `wajib_setup_mfa`, `sid`, `metode_login`, `name`, `email`, `org`, `kab`, `imp`.
  - Siapkan jalur rotasi/dukungan **EdDSA (`Ed25519`)** + publikasi public key user di `/.well-known/jwks.json` (key admin/staf tidak pernah ikut).
- **Kriptografi:**
  - Password: verifikasi hash **bcrypt cost 12** yang sudah ada; opsi *lazy rehash* ke **Argon2id** untuk login berikutnya (non-breaking bila diaktifkan setelah cutover Go).
  - Secret tersegel (MFA, dll.): dukung format keyring `"v1:<base64(nonce || ciphertext || tag)>"` dengan **AES-256-GCM** (`AES_KEY`, tolak `DevKey` saat `APP_ENV=production`).
- **Context Header Khusus:** `X-Garda-Data-Env` / query `data_env` (`staging` | `prod`) → diteruskan lewat request extensions dan dipantulkan di header respons (terkait integrasi middleware pengaya `ml` di [18-ml-integrasi.md](18-ml-integrasi.md)).
- **Audit Log & Least Privilege:** `apps/apiv2` terhubung memakai `DB_APP_USER`; jika `APP_ENV=production` dan user DB masih punya hak `UPDATE` pada `audit_log`, log peringatan (atau gagal start sesuai konfigurasi `STRICT_PROD_CHECK`).

---

## 3. Daftar Task Implementasi (G0)

- [x] **00.1 — Workspace & Crate Skeleton** *(done; `crates/runtime` & `crates/testkit` selesai: `FakeClock`, `TestJwtFixture`, loader migrasi `db/migrations`, `InfraConfig`, `wait_for_tcp`)*
  - Buat `Cargo.toml` workspace, `apps/apiv2`, `crates/{kernel,runtime,testkit}`, `crates/contexts/*`, `crates/adapters/*`.
  - Konfigurasi lint bersama (`#![forbid(unsafe_code)]` di domain/http, `clippy::all`), `rustfmt.toml`, dan `Cargo.deny`/boundary check agar `contexts/*` bebas framework dan `http-api` tidak menarik `http-admin`.
- [x] **00.2 — `crates/kernel`** *(inti: `auth`, `clock`, `error`, `money::Rupiah`, `pii::mask_phone`, `secret::SecretString`; trait `outbox`/`pagination`/`lock` saat ini langsung di adapter, belum dipisah ke `kernel`)*
  - Implementasi `id.rs` (UUIDv7/UUIDv4 compat wrapper & strongly-typed ID), `money.rs` (integer/decimal aman, tanpa float), `clock.rs` (trait `Clock` + `SystemClock`/`FixedClock`), `auth.rs` (`Principal`, `Impersonation`, `TokenVerifier`, `RevocationChecker`, `PermissionResolver`), `audit.rs` (`AuditEvent`, `AuditActor`, `AuditWriter` trait), `outbox.rs` (`OutboxEvent`), `pagination.rs` (keyset cursor & offset compat wrapper), `cache.rs`, `lock.rs`, `rate_limit.rs`, `error.rs`.
- [x] **00.3 — `crates/runtime`** *(`AppConfig`, `prodcheck`, `validate_seed_profile`, `ReadinessReport` (`Ok`/`Degraded`/`NotReady`), `RedMetrics` Prometheus (`:9090/metrics`), dan CLI `apiv2 migrate [--dry-run]` selesai; OTLP exporter penuh opsional)*
  - Typed config (`env` + validasi startup ala `prodcheck`: tolak `JWT_SECRET`/`AES_KEY` lemah/dev di production), `secret.rs` (`SecretString` anti-leak di `Debug`/`Display`/`Serialize`).
  - `telemetry.rs` (JSON structured log + redaksi + OTLP opsional), `metrics.rs` (Prometheus recorder + process metrics), `ops.rs` (server `:9090` dengan `/metrics`, `/healthz`, `/readyz`), `readiness.rs` (status `ok`/`degraded`/`not_ready`: Redis down = `degraded` 200; Postgres down = `not_ready` 503).
  - `db.rs` (SQLx pool + schema version watcher), `migration.rs` (runner + advisory lock), `seed.rs` (profil `system`/`bootstrap`/`demo`, tolak `demo` di production), `app.rs` (lifecycle + graceful shutdown `SIGINT`/`SIGTERM`), `healthcheck.rs`.
- [x] **00.4 — `crates/adapters/security`** *(JWT HS256, bcrypt 12, AES-256-GCM `v1:`, HMAC-SHA256, SHA-256, TOTP, dan QR SVG lulus vektor silang Go; Argon2id/EdDSA opsional belum diaktifkan)*
  - JWT verifier/issuer (HS256 compat Go + kerangka EdDSA + JWKS serializer).
  - Password hasher (`bcrypt` cost 12 compat + `argon2id` siap pakai + dummy verify anti timing leak).
  - Keyring AES-256-GCM format `"v1:<base64>"` (test vektor silang dengan Go `pkg/crypto`).
  - HMAC-SHA256 (CSRF & S2S signature + timestamp window), SHA-256 hex, CSPRNG, TOTP helper.
- [x] **00.5 — `crates/adapters/http-core`** *(L1–L9 + `CatchPanic` + `LayerProbe`, `RouteTable`, `LimitedJson`, `ProblemCode`, `DataEnv`, `RedMetrics` L2, L6 Redis `RateLimitFn` `429 RATE_LIMITED`, L7 `BearerAuthFn` + `wajib_ganti_password`/`wajib_setup_mfa` allowlists live; L8 CSRF mutasi cookie opsional karena API memakai Bearer token)*
  - `routes.rs` (`Routes`, `RouteTable` berbasis `matchit`, `RoutePolicy`).
  - `stack.rs` (satu `ServiceBuilder` L1 → L2 → L3 → L4 → L5 → L6 → L7 → L8 → L9 → `CatchPanic` + `LayerProbe` untuk unit test urutan).
  - `client_ip.rs`, `redact.rs`, `headers.rs`, `rate_limit.rs`, `auth.rs` (`Authenticator`, `DenyAuthenticated` default), `csrf.rs`.
  - `extract.rs` (`LimitedJson` batas ukuran + batas kedalaman nesting maks `16`, `Query`, `Path`), `problem.rs` (`ProblemCode`, `ApiError`, RFC 9457 + adapter compat envelope v1).
  - `deadline.rs` (`RequestDeadline` propagasi timeout ke downstream/RPC), `health.rs`, `openapi.rs` (schema error bersama + Swagger UI non-prod).
- [x] **00.6 — `crates/adapters/http-admin` (Registry Fail-Closed)** *(33 `RouteSpec`, `x-permission`/`x-role`, `X-Client-Key`, alias `/v1/*` aktif)*
  - `registry.rs`: `RouteSpec { method, path, access: Login | Authenticated | Permission(code), body_limit, timeout }`, `UNGUARDED` allowlist ketat (hanya login & `/me`), validator startup yang menggagalkan build/boot jika ada route tanpa `Permission`.
  - `access.rs`: `X-Client-Key` guard (terkontrol env), `StaffAuthenticator`, `RequirePermission`, extractor `StaffContext` (principal + IP + user agent + request ID untuk audit log).
  - `openapi.rs`: auto-annotate `x-permission` & `security` (`ClientKey`, `StaffBearer`) dari `RouteSpec`.
- [x] **00.7 — `crates/adapters/postgres-primary` & `crates/adapters/redis`** *(pool, `REPEATABLE READ RO`, advisory lock, `record_audit_tx`, `verify_audit_chain_live`, tabel & relay `outbox` `000136`, Lua rate limit + fallback, Pub/Sub `apiv2:ews:events`/`apiv2:ml:jobs`, timeout 3s; pemisahan crate `postgres-common` opsional)*
  - Postgres: pool builder, `REPEATABLE READ READ ONLY` helper, advisory lock helper, transactional outbox writer, helper audit transaksional (`INSERT INTO audit_log` dalam transaksi yang sama).
  - Redis: client + Lua GCRA rate limiter + fallback in-memory, distributed lock, revocation cache, key namespace ACL (`apiv2:*`), pub/sub helper untuk SSE.
- [x] **00.8 — `crates/testkit` & `apps/apiv2` Skeleton** *(`crates/testkit` dengan `FakeClock`, `TestJwtFixture`, loader migrasi `db/migrations`, `InfraConfig`, `wait_for_tcp` selesai; `apps/apiv2` healthy di `docker/compose.yaml` + blok canary `/api/v2/healthz` di `docker/Caddyfile`; reload Caddy menunggu Prompt cutover)*
  - Setup `testkit` (Postgres/Redis/MinIO via `testcontainers`, loader `db/migrations`, fixture JWT & fake clock).
  - Wiring `apps/apiv2` (semua CLI subcommand + `/healthz` + `/readyz` + `/.well-known/jwks.json` + OpenAPI export).
  - Tambahkan service `apiv2` (port `8082`/`9090` sementara) di `compose.yaml` dan rute uji di Caddy (`/api/v2/healthz`).
- [x] **00.9 — CI Guardrails & Parity Test Harness** *(LayerProbe, RBAC coverage, log redaction, boundary check termasuk `runtime`, vektor Go↔Rust JWT/AES/Audit, `openapi/{apiv2,admin}.json` ter-commit + drift test otomatis, dan guard `/v1/*` admin alias lulus)*
  - Test `LayerProbe`: pastikan urutan L1 → L2 → L3 → L4 → L5 → L6 → L7 → L8 → L9 → `CatchPanic` tidak bergeser.
  - Test `OpenAPI drift`: bandingkan output `apiv2 openapi` dengan `openapi/*.json` yang di-commit.
  - Test `RBAC coverage`: setiap route di `all_route_specs()` ada di `openapi/admin.json` beserta `x-permission`, dan sebaliknya.
  - Test `Log redaction`: pastikan `Authorization`, `Cookie`, `X-Client-Key`, password, token, OTP, API key tidak pernah muncul di JSON log.
  - Test `Catalog verification`: bandingkan enum `Permission` Rust dengan [permissions.json](../../packages/contracts/permissions.json) dan tabel izin di DB (beda → gagal start).
  - Test `Dependency boundary`: cek otomatis via `cargo tree` / script CI (`http-api` ↮ `http-admin`, `contexts/*` tanpa framework IO).
  - Test vektor silang Go ↔ Rust untuk JWT (`token.go`) dan AES-256-GCM keyring (`keyring.go`).

---

## 4. Acceptance Criteria (G0)

- [x] `apiv2 healthcheck` mengembalikan exit code `0` saat Postgres sehat (dan tetap `200` `degraded` saat Redis mati — diverifikasi live di container `garda-apiv2`).
- [x] Semua guardrail CI (`LayerProbe`, log redaction, boundary check, vektor crypto Go ↔ Rust, RBAC `RouteSpec` ↔ OpenAPI `x-permission`, dan OpenAPI drift check file ter-commit) hijau.
- [x] Token JWT yang diterbitkan Go `apps/api` lolos verifikasi di `apps/apiv2`, dan data `v1:` terenkripsi Go berhasil didekripsi Rust.
- [x] `apiv2 seed --profile demo` gagal dengan exit non-zero bila `APP_ENV=production`. *(diverifikasi unit test `prodcheck_rejects_dev_secrets_and_demo_seed_in_production`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi (`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` → 69/69 passed, `./scripts/check_apiv2_boundaries.sh` → OK):**
  - `Cargo.toml` workspace diperluas dengan `apps/apiv2`, `crates/kernel`, `crates/contexts/{identity,backoffice}`, `crates/adapters/{security,http-core,http-api,http-admin}`.
  - `crates/kernel` (`auth`, `clock`, `error`, `pii::mask_phone`, `secret::SecretString`).
  - `crates/adapters/security` (`jwt` HS256 compat Go, `keyring` AES-256-GCM `v1:`, `password` bcrypt cost 12, `totp` anti-replay, `sha256_hex`, `hmac_sha256`, `constant_time_eq`).
  - `crates/adapters/http-core` (single `ServiceBuilder` L1→L9→`CatchPanic` + `LayerProbe`, `RouteTable`/`matchit`, `ClientIp`, `redact`, `headers`, `LimitedJson` max depth `16`, `ProblemCode` RFC 9457 + `V1CompatEnvelope` + `429 RATE_LIMITED`, `X-Garda-Data-Env`).
  - `crates/adapters/http-admin` (`RouteSpec` fail-closed, `UNGUARDED_ALLOWLIST`, `validate_route_specs`, `X-Client-Key`, `StaffContext`, OpenAPI generator dengan `x-permission`) — isolasi mutlak tanpa dep ke `http-api`.
  - `crates/adapters/http-api` (scaffold `/v1/auth/*` + `/.well-known/jwks.json` + OpenAPI generator) — isolasi mutlak tanpa dep ke `http-admin`.
  - `apps/apiv2` (`config.rs` dengan `prodcheck`, `ops.rs` `:9090`, CLI `serve`/`healthcheck`/`openapi`/`seed`/`verify-audit`).
  - Vektor silang **Go ↔ Rust langsung** lulus: `garda-audit-v1` SHA-256 (`29a81da8...c81f`), AES-256-GCM `v1:` (`JBSWY3DPEHPK3PXP`), dan JWT HS256 (`u-cross`, `ADMIN_SISTEM`, `s-cross`).
- **Pembaruan 2026-12-20 (batch live 00–04):**
  - `crates/runtime` dipisah (`AppConfig`, `prodcheck`, `validate_seed_profile`, `ReadinessReport`).
  - L6 Redis rate limiter (`429 RATE_LIMITED` + `Retry-After` + `data.sisa_detik`) dan L7 `wajib_ganti_password`/`wajib_setup_mfa` allowlist aktif & terverifikasi live (`garda-apiv2` healthy, `RBAC 36/36`).
  - Artifact `openapi/apiv2.json` (3.786 baris) & `openapi/admin.json` (1.038 baris) ter-commit + test drift `openapi_artifacts_match_live_generators` lulus.
  - Perbaikan keamanan: seluruh `/v1/*` admin aliases (`users/ekspor`, `users/{id}`, `users/{id}/buka-kunci`, `users/{id}/revoke-sessions`, `users/{id}/permissions*`, `audit/export`) kini didaftarkan di `RouteTable` fail-closed (`401`/`403`, CORS off) + test `admin_v1_aliases_keep_fail_closed_route_policies`.
- **Masih menyusul:**
  - `crates/testkit` (testcontainers), `postgres-common`/outbox table writer terpisah, L8 CSRF mutasi cookie, Argon2id/EdDSA JWKS, OTLP/Prometheus exporter penuh.

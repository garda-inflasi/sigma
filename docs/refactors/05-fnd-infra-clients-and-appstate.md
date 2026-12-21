# 05 — Fondasi: `infra-clients` Feature-Gated, `http-api/core` & `AppState` (`FromRef`)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 1 (Fondasi & Golden Slice) |
| **Requirement ID** | `FND-03`, `FND-04`, `FND-05` |
| **Jenis PR** | Refactor Arsitektur |
| **Prasyarat** | `04` |
| **Dapat Paralel Dengan** | Tidak *(membuka Golden Slice `06` dan Read Models `12`)* |
| **ADR Terkait** | **ADR-01** *(12 crate vs crate ke-13 `http-core`)*, **ADR-03** (`FromRef` & `#[deprecated]` `G1LiveDeps`), **ADR-08** (`apps/worker` standalone & pemecahan `ml_enrich.rs`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.2, §2.5, §3, §4.1–4.3, §5.2, §6 (`NFR-04`), §7 |
| **Status** | `[x]` Selesai (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/05-fnd-infra-clients-and-appstate.md berdasarkan docs/prd-refactor-rust-architecture.md (FND-03, FND-04, FND-05, ADR-01, ADR-03, ADR-08).

Prasyarat: Task `04` (`crates/kernel`, `pg-shared`, `pg-app`, `pg-ml`) sudah selesai.

Fakta aktual repo (terverifikasi):
- `crates/adapters/http-api/src/live.rs` mendefinisikan `G1LiveDeps` dengan 24 field `Option<...>` (PRD menulis 23; aktualnya: `pg`, `domain`, `auth_ops`, `master_ops`, `ops_05_10`, `ops_11_16`, `ops_17_21`, `secondary`, `medallion`, `redis`, `jwt`, `keyring`, `email`, `sso`, `geoip`, `s3`, `ml_client`, `valhalla`, `claude`, `brief_memory`, `webpush`, `upload_dir`, `ews_tx`, `ml_jobs_tx`).
- `crates/adapters/http-api/src/ml_enrich.rs` saat ini mencampur 3 tanggung jawab: (1) normalisasi envelope `"OK"|"CREATED"|"ACCEPTED"` → `"200"|"201"|"202"` untuk Next.js BFF, (2) penyaringan data demo (`X-Garda-Data-Env: prod`), dan (3) pengayaan field `ml`.
- Adapter eksternal saat ini tersebar di: `redis`, `object-store`, `email`, `geoip`, `ingestion-connectors`, `routing-valhalla`, `llm-claude`, `webpush`, `sso-oidc`, `security`.

Tujuan PR ini (HANYA fondasi `domain` skeleton + `infra-clients` + `http-api/core` + `AppState`/`WorkerState` + deprecation; JANGAN migrasikan route fitur dulu — itu dimulai di `06`):
1. Buat `crates/domain/` (0 `axum`, 0 `sqlx`, 0 `redis`, 0 `object_store`):
   - Self-named module style (tanpa `mod.rs`).
   - Lint ketat: `unreachable_pub = "warn"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `mod_module_files = "deny"`.
   - Buat skeleton modul kosong/facade untuk 8 bounded context + `read_models`:
     `iam`, `master`, `ingestion`, `harga`, `ews`, `intervensi`, `siklus`, `cold_storage`, `read_models`.
   - Tambahkan kontrak `domain::read_models::prediksi` untuk filter data demo (dipakai pemecahan `ml_enrich.rs`).
2. Buat `crates/infra-clients/` (feature-gated ketat — **cegah Cargo feature unification leak**!):
   - `Cargo.toml`: `default = []`; `domain = { path = "../domain", optional = true }`.
   - Feature flags eksplisit:
     * `valkey` (Redis/Valkey client + `CacheEpochPort` + GCRA + revocation + Pub/Sub)
     * `object-storage` (S3/R2 Parquet reader/writer — TIDAK boleh mengaktifkan `domain`!)
     * `email` (SMTP/Mailpit)
     * `geoip` (MaxMind `.mmdb` + UA parser)
     * `ml-client = ["dep:domain", ...]` (outbound HTTP `mlv2` dari `http-api/src/ml_client.rs`)
     * `ingestion = ["dep:domain", ...]` (konektor `pihps`, `bmkg`, `bps`, `bapanas`, `openweather`)
     * `valhalla` (HTTP routing + Haversine fallback)
     * `claude` (Anthropic Messages API)
     * `webpush` (VAPID sender)
     * `sso` (Google OIDC + PKCE)
     * `security` (JWT EdDSA, Argon2id, keyring, HMAC — sesuai ADR-01)
   - Implementasikan re-export / adapter bridge tipis ke implementasi existing sehingga tidak memutus workspace saat transisi.
3. Pecah `crates/adapters/http-api/src/ml_enrich.rs` (ADR-08):
   - Normalisasi envelope `"code": "OK"|"CREATED"|"ACCEPTED"` → `"200"|"201"|"202"` → pindah ke `http-api/src/core/response.rs`.
   - Penyaringan demo (`X-Garda-Data-Env: prod`) → helper murni di `domain::read_models::prediksi`.
   - Outbound HTTP client `ml_client.rs` → pindah ke `infra-clients::ml_client` (feature `ml-client`).
   - Pastikan behavior runtime middleware pengaya `ml` tetap identik 100% (BFF Next.js tetap menerima `"200"|"201"|"202"`!).
4. Siapkan `http-api/src/core/` (konsolidasi `http-core` sesuai ADR-01; jika ADR-01 memilih crate ke-13 `http-core`, jadikan crate terpisah dan dokumentasikan alasannya):
   - `core/{error,extractors,policy,response}.rs` (`AppError`/`ProblemCode`, `AuthUser`, `RoutePolicy`, envelope BFF).
5. Bangun `apps/apiv2/src/state.rs` (`AppState` dengan `#[derive(Clone, FromRef)]`) dan `apps/worker/src/state.rs` (`WorkerState`), merakit seluruh output port produksi yang sudah siap (untuk port yang belum dimigrasikan pada `06`–`15`, sediakan field typed non-optional bertahap saat tiap slice bermigrasi).
6. Tandai `G1LiveDeps` (`crates/adapters/http-api/src/live.rs`) dan `AdminLiveDeps` (`crates/adapters/http-admin/src/live.rs`) dengan `#[deprecated(note = "Gunakan State<AppState> + FromRef; lihat docs/refactors/05-fnd-infra-clients-and-appstate.md")]` *(pakai `#[allow(deprecated)]` sementara hanya di route yang belum bermigrasi agar build tetap hijau dengan `-D warnings`)*.
7. Tambahkan integration wiring test awal di `apps/apiv2/tests/` & `apps/worker/tests/` untuk memverifikasi konstruksi `AppState`/`WorkerState` dan **uji negatif Cargo feature unification**: pastikan `cargo check -p mlv2 --no-default-features` dan `cargo xtask check-arch` lulus dengan `0` referensi `domain`, `pg-app`, atau `http-api` di graf `mlv2`.

Guardrails:
- JANGAN hapus `G1LiveDeps`, `AdminLiveDeps`, atau crate adapter lama (dihapus di Task `16`).
- JANGAN migrasikan route bisnis (`harga`, `siklus`, dll.) di PR ini (mulai di Task `06`).
- Pastikan `crates/infra-clients` memiliki `default = []` agar `apps/mlv2` yang memakai `infra-clients[object-storage]` tetap 100% steril dari `domain`.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual

### Daftar 24 Field `G1LiveDeps` (`crates/adapters/http-api/src/live.rs`)
`pg`, `domain`, `auth_ops`, `master_ops`, `ops_05_10`, `ops_11_16`, `ops_17_21`, `secondary`, `medallion`, `redis`, `jwt`, `keyring`, `email`, `sso`, `geoip`, `s3`, `ml_client`, `valhalla`, `claude`, `brief_memory`, `webpush`, `upload_dir`, `ews_tx`, `ml_jobs_tx`.

### Target Feature Matrix `crates/infra-clients/Cargo.toml`
| Feature | Aktivasi `dep:domain`? | Dipakai Oleh |
|---|:---:|---|
| `default = []` | Tidak | Semua |
| `object-storage` | **TIDAK** | `apps/mlv2`, `apps/worker`, `apps/apiv2` |
| `valkey` | Tidak | `apps/apiv2`, `apps/worker` |
| `email`, `geoip`, `valhalla`, `claude`, `webpush`, `sso`, `security` | Tidak | `apps/apiv2` |
| `ml-client` | **Ya** | `apps/apiv2`, `apps/worker` |
| `ingestion` | **Ya** | `apps/worker` (+ `apps/apiv2` trigger manual) |

---

## Di Luar Lingkup & Guardrails
- Tidak memindahkan SQL domain (`ops_05_10.rs`, `ops_11_16.rs`, dll.) ke `pg-app`.
- Tidak mengubah endpoint atau kontrak OpenAPI (`openapi/apiv2.json`, `openapi/admin.json`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo check -p mlv2 --no-default-features        # WAJIB: 0 domain/pg-app/http-api
cargo tree -p mlv2 --no-default-features | grep -E '^(domain|pg-app|http-api) ' && exit 1 || echo "OK: mlv2 isolated"
cargo test -p domain -p infra-clients -p apiv2 -p worker
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] `crates/domain` (skeleton 8 BC + `read_models`) dan `crates/infra-clients` (`default = []`, `domain` opsional hanya pada `ml-client` & `ingestion`) terdaftar di workspace dan lulus `cargo xtask check-arch`.
- [x] `ml_enrich.rs` sudah dipecah: envelope `"200"|"201"|"202"` di `http-api/src/core/response.rs`, demo filter di `domain::read_models::prediksi`, outbound client di `infra-clients::ml_client`.
- [x] `apps/apiv2/src/state.rs` (`AppState` + `FromRef`) dan `apps/worker/src/state.rs` (`WorkerState`) tersedia dengan wiring test awal.
- [x] `G1LiveDeps` dan `AdminLiveDeps` bertanda `#[deprecated]`.
- [x] `cargo check -p mlv2 --no-default-features` lulus tanpa menarik `domain`, `pg-app`, atau `http-api`.

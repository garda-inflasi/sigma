# Panduan Split `apps/admin` Terpisah (Opsional Masa Depan)

Dokumen ini menjelaskan cara memisahkan `http-admin` dari binary merged `apps/apiv2` menjadi binary independen `apps/admin` (`:8081`, ops `:9091`) tanpa mengubah kode domain maupun `http-api`.

## Prasyarat Arsitektur yang Sudah Terjaga
- `crates/contexts/*` murni bebas framework (`axum`, `sqlx`, `redis`, `reqwest`).
- `crates/adapters/http-api` **tidak** mengimpor `crates/adapters/http-admin` (dan sebaliknya), diverifikasi otomatis oleh `./scripts/check_apiv2_boundaries.sh`.
- Seluruh route admin sudah dideklarasikan melalui `RouteSpec` fail-closed di `crates/adapters/http-admin` dengan header `X-Client-Key` (BFF), guard RBAC `RequirePermission`, `Cache-Control: no-store`, dan CORS mati total.

## Langkah Split (Tanpa Refactor Domain)
1. Buat crate binary baru `apps/admin/Cargo.toml` & `apps/admin/src/main.rs` dan daftarkan di root `Cargo.toml`.
2. Di `apps/admin/src/main.rs`, salin composition root tipis dari `apps/apiv2/src/main.rs` dengan:
   - `APP_ADDR=0.0.0.0:8081`, `OPS_ADDR=0.0.0.0:9091`
   - Hanya mount `http_admin::build_admin_router(admin_access)` (jangan mount `http_api::build_api_router()`!)
   - Wajibkan `ADMIN_CLIENT_KEY` terisi di `APP_ENV=production`
   - Gunakan audience JWT terpisah bila diinginkan (`garda-admin`), dengan tabel `RouteSpec` & verifikasi katalog RBAC (`verify_catalog_against_db`) tetap aktif saat startup.
3. Di `apps/apiv2/src/main.rs`, hapus `.merge(http_admin::build_admin_router(...))` sehingga permukaan serangan publik `:8080` tidak lagi memuat `/admin/v1/*`.
4. Tambahkan `docker/admin.Dockerfile` (non-root `uid=10001`, `read_only: true`, `cap_drop: [ALL]`) dan service `admin` di `docker/compose.yaml` (hanya diakses oleh server BFF `web`, tidak diekspos publik melalui Caddy).
5. Verifikasi batas crate dengan `./scripts/check_apiv2_boundaries.sh` dan uji drift OpenAPI (`openapi/admin.json` & `openapi/apiv2.json`).

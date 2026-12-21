# 03 — Audit Trail, Rantai Hash SHA-256 & Integritas

**Gelombang:** G4 (harus siap sebelum mutasi produksi G4 dialihkan penuh; trait `AuditWriter` dipakai sejak G0/G1)
**Sumber Go:** `apps/api/internal/audit/{audit.go,arsip,domain,usecase,repository,delivery,dto,middleware,routes}`
**PRD / TODO Existing:** [03-audit.md](../todos/03-audit.md)
**Bounded Context & Adapter Rust:** `crates/contexts/backoffice` (audit), `crates/adapters/http-admin/src/audit/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

| Method | Path | Akses | Catatan |
| ------ | ---- | ----- | ------- |
| `GET` | `/audit` | `Permission("audit.lihat")` (`RouteSpec`) | Daftar audit log dengan filter (aksi, entitas, aktor, tanggal, status) + paginasi |
| `GET` | `/audit/export` | `Permission("audit.lihat")` (`RouteSpec`) | Ekspor CSV/JSON sesuai format existing (PII tersamar) |
| `GET` | `/audit/integritas` | `Permission("audit.lihat")` (`RouteSpec`) | Status verifikasi rantai hash SHA-256 terakhir |
| `GET` | `/audit/:id` | `Permission("audit.lihat")` (`RouteSpec`) | Detail entri audit |
| `GET` | `/auth/me/aktivitas` | Authenticated (pemilik akun sendiri) | Riwayat aktivitas akun sendiri (lihat juga [19-profil.md](19-profil.md)) |

---

## 2. Hal Kritis & Kompatibilitas

- **Rantai hash SHA-256 identik 100% dengan Go & trigger DB:**
  - Trigger PostgreSQL menghitung SHA-256 berantai pada `audit_log` (migrasi `000116`–`000119`).
  - Algoritma verifikasi ulang di Rust **wajib** memakai canonical serialization yang byte-for-byte identik dengan Go `internal/audit/usecase` agar `GET /audit/integritas` dan job `audit_verifikasi` menghasilkan hash yang sama pada baris lama maupun baru.
- **Partisi bulanan & append-only:**
  - Runtime `apps/apiv2` berjalan dengan user berhak minimum `DB_APP_USER` (tanpa hak `UPDATE`/`DELETE`/DDL pada `audit_log`).
  - Pembuatan partisi masa depan dan retensi arsip dijalankan oleh worker ([21-worker-cli-migrasi.md](21-worker-cli-migrasi.md)), bukan request handler.
- **Audit transaksional:**
  - Menyediakan helper `AuditWriter::record_tx(&mut PgTransaction, event)` agar seluruh mutasi domain/admin menulis baris audit di transaksi DB yang sama (commit gagal → audit ikut batal).
- **Dukungan impersonasi:** Saat klaim `imp` aktif, entri audit wajib mencatat baik pelaku asli maupun akun sasaran.
- **Redaksi PII:** Sebelum menulis metadata audit, jalankan penyamaran secret/token/password dan masker telepon.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **03.1 — Domain & Use Case (`crates/contexts/backoffice/src/audit/`)** *(`compute_hash`, `AuditVerifier`, `SegmenArsip` identik byte-for-byte Go)*
  - Entity: `AuditLog`, `AuditFilter`, `IntegritasStatus`, `ManifestArsip`.
  - Use case: `list_audit`, `get_audit`, `export_audit`, `status_integritas`, `verifikasi_rantai_hash`, `list_aktivitas_saya`.
  - Unit test murni verifikasi rantai hash (rantai valid, baris diubah, baris hilang, genesis block).
- [x] **03.2 — Adapter Data (`postgres-primary`)** *(`record_audit_tx`, `list_audit`, `get_audit`, `list_my_activity`, `verify_audit_chain_live` 6.332 baris live valid!)*
  - Implementasi `AuditWriter` (standalone & transaksional `PgTransaction`).
  - Query list/filter/export dengan paginasi efisien (optimasi untuk tabel berpartisi bulanan).
  - Pembaca status verifikasi integritas terakhir.
- [x] **03.3 — DTO & Error Mapping (`http-admin/src/audit/`)** *(list/detail/integritas/export CSV live)*
  - DTO list/detail/integritas/export + schema `utoipa`.
  - Mapping error `404` & filter tanggal invalid → `ProblemCode`.
- [x] **03.4 — RouteSpec & Handler** *(seluruh 4 `RouteSpec` `/admin/v1/audit*` + alias `/v1/audit*` fail-closed + `/v1/auth/me/aktivitas` **LIVE**)*
  - Daftarkan 4 endpoint `/audit*` via `RouteSpec` fail-closed (`audit.lihat`).
  - Daftarkan `/auth/me/aktivitas` di `http-api` (hanya `Bearer`, selalu difilter `actor_id = caller.user_id`).
- [x] **03.5 — OpenAPI & Wiring** *(terdaftar & CLI `apiv2 verify-audit` live)*
  - Tambahkan ke `openapi/admin.json` & `openapi/apiv2.json`.
  - Wire `AuditWriter` ke seluruh modul lain melalui `apps/apiv2/src/modules.rs`.
- [x] **03.6 — Test & Parity Verification** *(vektor silang Go↔Rust + **6.332/6.332 baris PG live valid** + **rollback tx proof** `in_tx=6333 -> after_rb=6332` + guard `401`/`403` `/v1/audit/export` lulus)*
  - Cross-language test: tulis baris audit via Go & Rust, verifikasi rantai hash valid di kedua arah.
  - Test rollback: mutasi gagal → baris `audit_log` tidak tercipta.
  - Test izin: user tanpa `audit.lihat` → `403`, `/auth/me/aktivitas` tidak pernah membocorkan log user lain.

---

## 4. Acceptance Criteria

- [x] Verifikasi rantai hash Rust identik **byte-for-byte** dengan Go `apps/api/internal/audit/domain/rantai.go` (`garda-audit-v1`, SHA-256 `29a81da8...c81f` cocok 100%, **6.332/6.332 baris live PG valid**).
- [x] `apps/apiv2` tidak memerlukan hak `UPDATE`/`DELETE` pada `audit_log`. *(script idempoten `scripts/provision_db_app_user.sh` berbasis role `garda_aplikasi` + verifikasi PG `ROLLBACK` membuktikan `UPDATE=f, DELETE=f, TRUNCATE=f, SELECT=t, INSERT=t, goose_db_version=f`)*
- [x] Seluruh mutasi di modul lain mendukung audit transaksional dengan metadata impersonasi. *(`AuditWriteEvent::with_principal` & `attach_impersonation_metadata` tersedia di `postgres-primary` dan terpasang pada seluruh mutasi IAM + impersonasi)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/backoffice/src/audit.rs`: `compute_hash` & `AuditVerifier` (`garda-audit-v1`, termasuk dukungan `SegmenArsip`, deteksi `ISI_BERUBAH`, `RANTAI_PUTUS`, `ARSIP_TIDAK_COCOK`).
  - **Vektor silang Go ↔ Rust langsung lulus** terhadap `apps/api/internal/audit/domain.HitungHash` (`29a81da8244647908d6f82d82fcd653e9017fd38ac693f214b2a208619f5c81f`).
  - `crates/adapters/http-admin/src/audit.rs`: 4 `RouteSpec` fail-closed (`/admin/v1/audit`, `/export`, `/integritas`, `/{id}`) wajib `audit.lihat`.
  - `crates/adapters/http-api/src/auth.rs`: route `/v1/auth/me/aktivitas` terdaftar (`Bearer`).
  - Hook CLI `apiv2 verify-audit` tersedia.
- **Pembaruan 2026-12-20 (batch live 00–04):**
  - `GET /v1/audit/export` & `/admin/v1/audit/export` live & terverifikasi (`200`, `text/csv; charset=utf-8`, 5.001 baris, `401` tanpa token / `403` tanpa `audit.lihat`).
  - `check_audit_log_privileges` aktif saat startup `garda-apiv2` (log `WARN` saat role DB dev masih punya `UPDATE`/`DELETE`; gagal start bila `APP_ENV=production` & `STRICT_PROD_CHECK=true`).
  - Bukti rollback transaksi `audit_log` live lulus (`in_tx=6333` → `ROLLBACK` → `after_rb=6332`).
- **Pembaruan 2026-12-21 (`DB_APP_USER` least-privilege & dual-actor impersonasi):**
  - Ditambahkan `scripts/provision_db_app_user.sh` (idempoten, memakai role `garda_aplikasi` dari migrasi `000119`, menolak superuser/pemilik skema) dan diverifikasi dalam transaksi PG `ROLLBACK`: `audit_log` `UPDATE=f, DELETE=f, TRUNCATE=f, SELECT=t, INSERT=t`, `goose_db_version` `SELECT=f`.
  - Ditambahkan `attach_impersonation_metadata` & `AuditWriteEvent::with_principal` di `crates/adapters/postgres-primary/src/audit_tx.rs` agar mutasi admin/impersonasi mencatat `metadata.impersonasi.{id,pelaku_id,pelaku_nama,pelaku_email,pelaku_peran,sasaran_id,sasaran_peran}` di transaksi DB yang sama.
- **Pembaruan 2026-12-21 (paritas `GET /v1/audit` 1:1 Go ↔ Rust):**
  - `GET /v1/audit` diselaraskan ke object `{items, next_cursor?}` (dengan `meta` pendamping) dan lulus parity test 1:1 dengan Go `garda-api` (`HTTP 200`).
- **Belum selesai / menyusul:**
  - Mengaktifkan login `DB_APP_USER` pada `.env` deployment produksi (agar warning startup `UPDATE`/`DELETE` hilang) dan cross-language test tulis berurutan Go + Rust di PG yang sama.

# 14 — Intervensi (Kanban, Persetujuan Berjenjang & Workflow EWS)

**Gelombang:** G2 (core domain)
**Sumber Go:** `apps/api/internal/intervensi/{domain,usecase,repository,delivery,dto,routes,workflow}`
**PRD / TODO Existing:** [14-intervensi.md](../todos/14-intervensi.md), [intervensi-tahap.json](../../packages/contracts/intervensi-tahap.json)
**Bounded Context & Adapter Rust:** `crates/contexts/intervensi`, `crates/adapters/http-api/src/intervensi/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/intervensi`:

| Method | Path | Izin | Catatan |
| ------ | ---- | ---- | ------- |
| `GET` | `/intervensi` | `intervensi.lihat` | Daftar kartu kanban intervensi (filter tahap/wilayah/komoditas) |
| `GET` | `/intervensi/tahap` | `intervensi.lihat` | Definisi tahap (selaras `intervensi-tahap.json`) |
| `GET` | `/intervensi/alur` | `intervensi.lihat` | Daftar alur transisi tahap |
| `GET` | `/intervensi/persetujuan` | `intervensi.lihat` | Antrean persetujuan |
| `GET` | `/intervensi/:id/riwayat` | `intervensi.lihat` | Riwayat perubahan kartu & keputusan |
| `POST` | `/intervensi` | `intervensi.kelola` | Buat kartu intervensi baru |
| `POST` | `/intervensi/:id/persetujuan` | `intervensi.kelola` | Ajukan persetujuan |
| `POST` | `/intervensi/persetujuan/:pid/keputusan` | `intervensi.setujui` atau `intervensi.setujui_fiskal` | Keputusan setuju/tolak (SoD + cek jenis persetujuan) |
| `POST` | `/intervensi/bulk` | `intervensi.kelola` | Aksi massal kartu |
| `PATCH` | `/intervensi/:id/tahap` | `intervensi.kelola` / `intervensi.setujui` / `intervensi.setujui_fiskal` | Pindah tahap (izin tepat menurut tahap tujuan dicek di usecase) |

---

## 2. Aturan Bisnis & Pattern Blueprint

- **Pemisahan tugas (SoD) persetujuan berjenjang (`14-B`):**
  - Pengaju tidak boleh menyetujui pengajuannya sendiri.
  - SoD **diperiksa ulang di dalam transaksi DB** saat keputusan diambil; penolakan wajib dicatat ke `audit_log`.
- **Cakupan wilayah pada aksi tulis:** Bukan hanya baca, aksi buat/ubah tahap/ajukan/keputusan wajib memeriksa cakupan kabupaten peran pemanggil.
- **Optimistic locking:** Gunakan `ETag` / `If-Match` (atau kolom versi) saat `PATCH /:id/tahap` untuk mencegah konflik drag-and-drop kanban konkuren.
- **Observer otomatis dari EWS (`workflow`):**
  - Di Go, `intervensiworkflow.Shared` didaftarkan sebagai observer in-memory pada `ews.Engine`.
  - Di Rust v2, terapkan lewat **port event/observer** (atau **Transactional Outbox** agar event alert EWS → kartu intervensi tidak hilang saat restart dan tidak double-trigger di multi-instance).
- **Idempotency:** Cek idempotency saat pembuatan kartu otomatis dari alert EWS yang sama.

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **14.1 — Domain & Use Case (`crates/contexts/intervensi`)** *(16 tahap identik `intervensi-tahap.json`, optimistic lock, SoD)*
  - Entity: `Intervensi`, `Tahap`, `AlurTahap`, `Persetujuan`, `Keputusan`, `RiwayatIntervensi`.
  - Port outbound: `IntervensiRepo`, `PersetujuanRepo`, `CakupanRepo`, `AuditWriter`, `Clock`.
  - Use case CRUD, ajukan, putus (SoD dalam transaksi), update tahap (matriks izin per tahap tujuan), bulk, dan handler event `OnEwsAlert`.
  - Unit test murni transisi tahap (selaras `intervensi-tahap.json`) & SoD.
- [x] **14.2 — Adapter Data (`postgres-primary`)** *(seluruh 10 endpoint live: `list`, `tahap`, `alur`, `persetujuan`, `riwayat`, `POST /intervensi` dengan **advisory-lock anti-duplikat `ews_alert_id`**, `POST /{id}/persetujuan`, `POST /bulk`, `PATCH tahap` `ETag`/`If-Match`, `keputusan` SoD in-tx + `audit_log` `DITOLAK`, plus consumer idempoten outbox `EwsAlertTriggered` live di `garda-worker-rs`)*
  - Query SQLx + transaksi atomik keputusan persetujuan & perubahan tahap + `audit_log` transaksional.
  - Unique guard pembuatan kartu otomatis dari alert EWS (anti duplikat).
- [x] **14.3 — DTO & Error Mapping (`http-api/src/intervensi/`)**
  - DTO untuk seluruh 10 endpoint + header `ETag` pada detail/update tahap.
  - Error mapping: transisi tidak sah (`409`), konflik versi (`412`/`409`), pelanggaran SoD (`403`), luar cakupan wilayah (`403`).
- [x] **14.4 — Route & Handler** *(seluruh 10 route `/v1/intervensi*` **ALL LIVE** — 0 handler `503`)*
  - Registrasi 10 endpoint di `RoutePolicy`.
- [x] **14.5 — OpenAPI & Wiring** *(consumer idempoten `EwsAlertTriggered` → `intervensi` terpasang di `garda-worker-rs`)*
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
  - Sambungkan observer `OnEwsAlert` ke modul `ews` (atau outbox worker di [21-worker-cli-migrasi.md](21-worker-cli-migrasi.md)).
- [x] **14.6 — Test & Parity Verification** *(paritas 16 tahap, GET live `46` kartu, & **`intervensi_sod_and_concurrent_optimistic_lock_pg` lulus live** konflik konkuren optimistic-lock 1 menang/1 gagal + SoD `DITOLAK` + perbaikan bug nyata `chk_intervensi_riwayat_aksi` `'SETUJU'`/`'TOLAK'`; Playwright belum)*
  - Integration test: alur ajukan → setujui (user berbeda) → setujui fiskal (`intervensi.setujui_fiskal`); uji SoD ditolak + tercatat audit.
  - Test konflik konkuren `PATCH /:id/tahap`.
  - E2E Playwright: `intervensi.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 10 endpoint `/v1/intervensi` paritas dengan Go `apps/api`. *(10/10 route PG live + outbox consumer `EwsAlertTriggered` aktif; uji konflik konkuren `PATCH /{id}/tahap` & Playwright `intervensi.spec.ts` belum)*
- [x] Aturan SoD dan cakupan wilayah pada aksi tulis lulus uji integrasi. *(SoD & optimistic-lock konkuren terverifikasi live di `intervensi_sod_and_concurrent_optimistic_lock_pg`)*
- [x] Alert EWS tidak pernah menghasilkan kartu intervensi duplikat. *(live verified: `pg_advisory_xact_lock` + cek aktif `ews_alert_id` → **`409 CONFLICT`** di `garda-apiv2`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/intervensi` (domain murni bebas I/O): seluruh 16 tahap `TAHAP_CATALOG` **terverifikasi identik** terhadap [intervensi-tahap.json](../../packages/contracts/intervensi-tahap.json), `KartuIntervensi::ensure_can_move` (optimistic locking + kecocokan siklus + izin tepat per tahap tujuan), dan `ensure_approval_sod`.
  - `crates/adapters/http-api/src/intervensi.rs`: 10 endpoint `/v1/intervensi*` (`bulk` = `256 KB / 15s`) + OpenAPI.
- **Pembaruan 2026-12-20 (batch live 11–16):**
  - **5/5 GET live verified (`200`)**: `intervensi`, `tahap` (16 baris), `alur` (5 baris), `persetujuan`, `/{id}/riwayat`.
  - `PATCH /v1/intervensi/{id}/tahap` (optimistic locking `versi` / `If-Match` + `ETag` response) & `POST /persetujuan/{pid}/keputusan` (SoD in-tx + commit `audit_log` `DITOLAK`) live.
- **Pembaruan 2026-12-21 (`POST`, persetujuan, `bulk` & guard anti-duplikat EWS):**
  - `POST /v1/intervensi`, `POST /v1/intervensi/{id}/persetujuan` (`uq_intervensi_persetujuan_terbuka` → `409`), dan `POST /v1/intervensi/bulk` live di `garda-apiv2`.
  - Live verified: `POST /v1/intervensi` dengan `ews_alert_id` aktif yang sudah memiliki kartu mengembalikan **`409 CONFLICT`** (dijaga `pg_advisory_xact_lock` agar aman terhadap race condition).
- **Belum selesai / menyusul:**
  - Uji konflik konkuren `PATCH /{id}/tahap` dan Playwright `intervensi.spec.ts`.

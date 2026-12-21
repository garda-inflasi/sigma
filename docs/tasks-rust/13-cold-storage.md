# 13 — Cold Storage, Telemetri Partisi & Transaksi Stok

**Gelombang:** G2 (core domain)
**Sumber Go:** `apps/api/internal/cold-storage/{domain,usecase,repository,delivery,dto,routes}`
**PRD / TODO Existing:** [13-cold-storage.md](../todos/13-cold-storage.md)
**Bounded Context & Adapter Rust:** `crates/contexts/cold-storage`, `crates/adapters/http-api/src/cold_storage/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/cold-storage`:

| Method | Path | Izin | Batas Body | Catatan |
| ------ | ---- | ---- | ---------- | ------- |
| `GET` | `/cold-storage` | `coldstorage.lihat` | `64 KB / 10s` | Daftar fasilitas, lot, dan ringkasan risiko |
| `POST` | `/cold-storage/bulk` | `coldstorage.kelola` atau `logistik.kelola` | `256 KB / 15s` | Izin per aksi dicek di usecase |
| `GET` | `/cold-storage/fasilitas/:id` | `coldstorage.lihat` | `64 KB / 10s` | Detail fasilitas + lot + telemetri terbaru |
| `PATCH` | `/cold-storage/fasilitas/:id` | `coldstorage.kelola` | `64 KB / 10s` | Ubah konfigurasi/ambang suhu fasilitas |
| `POST` | `/cold-storage/telemetri` | `coldstorage.kelola` | `64 KB / 10s` | Ingest telemetri suhu tunggal |
| `POST` | `/cold-storage/telemetri/batch` | `coldstorage.kelola` | `256 KB / 15s` | Ingest telemetri batch (tabel partisi `000127`) |
| `POST` | `/cold-storage/transaksi` | `coldstorage.kelola` atau `logistik.kelola` | `64 KB / 10s` | Transaksi stok (pindah stok boleh `logistik.kelola`; jenis lain wajib `coldstorage.kelola`) |

---

## 2. Aturan Bisnis & Pattern Blueprint

- **Tabel partisi telemetri suhu (migrasi `000127`):** Gunakan batch insert efisien (SQLx `UNNEST` / `COPY`) untuk `/telemetri/batch` agar throughput tinggi dan tidak memicu N+1 insert.
- **Integritas transaksi stok:** Perubahan saldo lot & pencatatan pergerakan stok dilakukan atomik dalam satu transaksi DB (+ audit log transaksional); cegah stok negatif (race condition pakai `SELECT ... FOR UPDATE` atau `CHECK` constraint + optimistic locking).
- **Idempotency:** Mendukung `Idempotency-Key` pada `POST /cold-storage/transaksi` agar pengiriman ulang tidak menggandakan pergerakan stok.
- **Pemisahan izin aksi:**
  - `pindah_stok`: `coldstorage.kelola` atau `logistik.kelola`.
  - jenis transaksi lain & ubah fasilitas: wajib `coldstorage.kelola`.
- **Cakupan wilayah:** Pergerakan stok antar-wilayah terlihat bila asal **atau** tujuan berada di cakupan pemanggil (selaras dengan definisi dashboard operasional `08`).

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **13.1 — Domain & Use Case (`crates/contexts/cold-storage`)** *(split perm `PindahStok`, anti stok negatif/overflow, risiko suhu)*
  - Entity: `Fasilitas`, `LotStok`, `TelemetriSuhu`, `TransaksiStok`, `AmbangRisiko`.
  - Use case list/detail/ubah fasilitas, ingest telemetri tunggal/batch, transaksi stok (validasi izin per jenis & anti stok negatif), bulk.
  - Unit test murni kalkulasi risiko & aturan izin per jenis transaksi.
- [x] **13.2 — Adapter Data (`postgres-primary`)** *(seluruh 7 endpoint live: `list`, `fasilitas/{id}`, `PATCH fasilitas/{id}`, `POST bulk`, `telemetri` & batch `UNNEST`, `transaksi` `SELECT ... FOR UPDATE` + **`Idempotency-Key`** atomik via `transaksi_stok.kode` unik + `audit_log` dual-actor)*
  - Query SQLx fasilitas, lot, telemetri partisi (batch insert `UNNEST`), transaksi atomik `FOR UPDATE` + `audit_log`.
- [x] **13.3 — DTO & Error Mapping (`http-api/src/cold_storage/`)**
  - DTO untuk seluruh 7 endpoint + error mapping (stok kurang `409`, kapasitas terlampaui `409`, fasilitas tak ditemukan `404`, izin jenis transaksi `403`).
- [x] **13.4 — Route & Handler** *(seluruh 7 route `/v1/cold-storage*` **ALL LIVE** — 0 handler `503`)*
  - Registrasi 7 endpoint di `RoutePolicy` (batas body batch `256 KB / 15s`).
- [x] **13.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **13.6 — Test & Parity Verification** *(GET live, limit `413`, `PATCH` suhu invalid `400`, uji konkuren `[409, 409]`, & **`cold_storage_idempotency_and_unnest_telemetry_pg` lulus live** replay `Idempotency-Key` tanpa double-deduct + `UNNEST` partisi `telemetri_suhu`; Playwright belum)*
  - Integration test konkuren: dua transaksi stok keluar simultan tidak menyebabkan stok negatif.
  - Test ingest telemetri batch terhadap tabel partisi `telemetri_suhu`.
  - Test izin: `logistik.kelola` hanya boleh `pindah_stok`, ditolak untuk transaksi non-pindah.
  - E2E Playwright: `cold-storage.spec.ts`.

---

## 4. Acceptance Criteria

- [ ] Seluruh 7 endpoint `/v1/cold-storage` paritas dengan Go `apps/api`. *(7/7 route PG live + `PATCH`/`bulk`/`Idempotency-Key` + uji konkuren `[409, 409]`; Playwright `cold-storage.spec.ts` & replay `Idempotency-Key` lot terisolasi belum)*
- [x] Transaksi stok aman terhadap race condition dan tidak pernah menghasilkan stok negatif. *(`LotStok::apply_delta` + `SELECT ... FOR UPDATE` + live test 2 transaksi keluar konkuren simultan → `[409, 409]`)*
- [x] Batch telemetri menyimpan efisien ke tabel partisi `telemetri_suhu`. *(`POST /telemetri/batch` memakai SQLx `UNNEST` ke tabel partisi `000127` di `garda-apiv2`)*

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/cold-storage` (domain murni bebas I/O): `JenisTransaksiStok::ensure_authorized` (`logistik.kelola` hanya boleh `PindahStok`), `LotStok::apply_delta`, `evaluate_temp_risk` (`Aman`/`Waspada`/`Bahaya`).
  - `crates/adapters/http-api/src/cold_storage.rs`: 7 endpoint `/v1/cold-storage*` (`bulk` & `telemetri/batch` = `256 KB / 15s`) + OpenAPI.
  - Integration test: `POST /v1/cold-storage/telemetri/batch` > 256 KB → `413`.
- **Pembaruan 2026-12-20 (batch live 11–16):**
  - Live verified (`200`): `GET /v1/cold-storage` & `GET /v1/cold-storage/fasilitas/{id}` (lot + 48 telemetri terbaru).
  - `POST /telemetri`, `POST /telemetri/batch` (`UNNEST` partisi `000127`), dan `POST /transaksi` (`SELECT ... FOR UPDATE`, split permission `JenisTransaksiStok::ensure_authorized`, `record_audit_tx`) live.
- **Pembaruan 2026-12-21 (`PATCH`, `bulk`, `Idempotency-Key` & uji konkuren):**
  - `PATCH /v1/cold-storage/fasilitas/{id}`, `POST /v1/cold-storage/bulk`, dan `Idempotency-Key` pada `POST /v1/cold-storage/transaksi` (`transaksi_stok.kode = 'idemp:<sha256>'`, aman meski Redis mati) live di `garda-apiv2`.
  - Live verified: `PATCH` rentang suhu invalid (`suhu_min >= suhu_maks`) → `400`; **2 request keluar konkuren simultan** melebihi saldo → **`[(409, 'CONFLICT'), (409, 'CONFLICT')]`** (saldo tidak pernah negatif).
- **Belum selesai / menyusul:**
  - Playwright `cold-storage.spec.ts` dan uji replay `Idempotency-Key` end-to-end dengan lot pengujian terisolasi.

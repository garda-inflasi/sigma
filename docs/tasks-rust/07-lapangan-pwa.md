# 07 — Aplikasi Lapangan (PWA, Tugas, Upload Foto & Kode Etik)

**Gelombang:** G2 (core domain)
**Sumber Go:** `apps/api/internal/lapangan/{domain,usecase,repository,delivery,dto,routes}` (+ reuse use case `harga` untuk kirim harga lapangan)
**PRD / TODO Existing:** [07-lapangan-pwa.md](../todos/07-lapangan-pwa.md)
**Bounded Context & Adapter Rust:** `crates/contexts/lapangan` (+ port ke `contexts/harga`), `crates/adapters/http-api/src/lapangan/`, `crates/adapters/postgres-primary`

---

## 1. Cakupan Endpoint

Seluruh endpoint di bawah `/v1/lapangan`:

| Method | Path | Izin | Batas Body | Catatan |
| ------ | ---- | ---- | ---------- | ------- |
| `GET` | `/lapangan/tugas/saya` | `tugas.lihat_sendiri` atau `tugas.kelola` | `64 KB / 10s` | Daftar tugas petugas aktif |
| `GET` | `/lapangan/tugas/:id` | `tugas.lihat_sendiri` atau `tugas.kelola` | `64 KB / 10s` | Detail tugas (cek kepemilikan bila tanpa `tugas.kelola`) |
| `POST` | `/lapangan/tugas/bulk` | `tugas.lihat_sendiri` atau `tugas.kelola` | `256 KB / 15s` | Petugas menutup tugasnya sendiri; `tugas.kelola` untuk petugas lain |
| `POST` | `/lapangan/harga` | `harga.input` | `64 KB / 10s` | Kiriman harga dari sync engine PWA (pakai usecase `harga`) |
| `POST` | `/lapangan/harga/:id/foto` | `harga.input` | Multipart sesuai limit upload foto (konfigurasi L3 khusus) | Lampiran foto bukti lapangan |
| `GET` | `/lapangan/harga/:id/foto` | `harga.input` / `harga.lihat` / `harga.validasi` | — | Stream/download foto dengan header `nosniff` |
| `GET` | `/lapangan/acuan` | `harga.input` | `64 KB / 10s` | Data acuan offline untuk sync engine PWA |
| `GET` | `/lapangan/kode-etik` | `harga.input` / `tugas.lihat_sendiri` / `tugas.kelola` | `64 KB / 10s` | Status & teks kode etik pencacah |
| `POST` | `/lapangan/kode-etik/setuju` | `harga.input` / `tugas.lihat_sendiri` / `tugas.kelola` | `64 KB / 10s` | Catat persetujuan kode etik |
| `GET` | `/lapangan/kinerja` | `tugas.lihat_sendiri` / `tugas.kelola` / `dashboard.operasional` | `64 KB / 10s` | Metrik kinerja petugas |

---

## 2. Aturan Keamanan & Bisnis

- **Keamanan upload foto:**
  - Validasi *magic bytes* MIME (JPEG/PNG/WebP — jangan percaya header `Content-Type` atau ekstensi semata).
  - Simpan di `LAPANGAN_UPLOAD_DIR` dengan nama acak/UUID (cegah *path traversal*), dan batasi ukuran file di L3 `BodyLimit`.
  - Pastikan endpoint `GET .../foto` mengirim `X-Content-Type-Options: nosniff` dan `Content-Disposition` aman.
- **Port penyimpanan siap object storage:** Abstraksikan `PhotoStorage` trait (saat ini adapter filesystem lokal, siap diganti S3/MinIO tanpa ubah use case).
- **Idempotency sync PWA:** Kiriman `POST /lapangan/harga` dari koneksi tidak stabil sebaiknya aman diulang (cek client submission ID / `Idempotency-Key` jika tersedia).
- **Status kode etik:** Gunakan versi migrasi `000126` (`kode_etik`, persetujuan per pengguna).

---

## 3. Daftar Task (Alur 6 Langkah)

- [x] **07.1 — Domain & Use Case (`crates/contexts/lapangan`)** *(kepemilikan tugas, magic bytes JPEG/PNG/WebP, anti path traversal, `PhotoStorage` trait)*
  - Entity: `TugasLapangan`, `StatusEfektifTugas`, `FotoBukti`, `DataAcuan`, `KodeEtik`, `KinerjaPetugas`.
  - Port outbound: `LapanganRepo`, `PhotoStorage`, `AuditWriter`, `Clock`.
  - Use case list/get/bulk tugas (cek kepemilikan vs `tugas.kelola`), upload/get foto, acuan offline, kode etik, kinerja.
- [x] **07.2 — Adapter Data & Storage** *(live PG + `PhotoStorage` dual-backend `Local` & `S3`/R2 via `object-store-adapter` otomatis bila `S3_*` terkonfigurasi: magic bytes JPEG/PNG/WebP, UUID key, anti-traversal, `nosniff`, `s3_enabled: true` terverifikasi di `garda-apiv2`)*
  - `postgres-primary`: repository tugas, foto metadata, acuan offline, persetujuan kode etik, query kinerja.
  - Filesystem adapter `PhotoStorage` aman (cek canonical path di dalam `LAPANGAN_UPLOAD_DIR`, magic bytes sniff).
- [x] **07.3 — DTO & Error Mapping (`http-api/src/lapangan/`)**
  - DTO untuk seluruh endpoint + reuse handler `harga::kirim_lapangan`.
  - Error mapping: file terlalu besar (`413`), format gambar tidak valid (`415`/`400`), bukan pemilik tugas (`403`).
- [x] **07.4 — Route & Handler** *(seluruh 10 route `/v1/lapangan/*` **LIVE**, limit foto `5 MB`, spoofed SVG → `415 Unsupported Media Type`, reuse `harga::kirim_lapangan`)*
  - Registrasi 10 endpoint di `RoutePolicy` (khusus `POST /lapangan/harga/:id/foto` gunakan kebijakan body limit upload foto tersendiri).
- [x] **07.5 — OpenAPI & Wiring**
  - Daftarkan ke `openapi.rs` dan `apps/apiv2/src/modules.rs`.
- [x] **07.6 — Test & Parity Verification** *(magic bytes, traversal, limit 2MB/6MB, roundtrip JPEG/PNG lokal, & **`lapangan_photo_live_s3_r2_roundtrip` lulus live** upload→download byte-for-byte→hapus di Cloudflare R2; E2E PWA offline sync belum)*
  - Unit & integration test: path traversal ditolak, file bukan gambar (spoofed extension) ditolak, akses tugas petugas lain tanpa `tugas.kelola` ditolak (`403`).
  - Test upload → download foto mengembalikan byte & header keamanan yang sesuai.

---

## 4. Acceptance Criteria

- [ ] Seluruh 10 endpoint `/v1/lapangan` paritas dengan Go `apps/api`. *(10/10 route PG live + `PhotoStorage::{Local,S3}` roundtrip JPEG/PNG byte-for-byte; E2E upload live ke R2 & PWA sync offline belum)*
- [x] Upload foto memvalidasi magic bytes, ukuran (`5 MB`), dan mencegah path traversal (`sniff_image_magic_bytes`, `validate_storage_key`, `new_safe_photo_key`, serta limit L3 `5 MB` lulus test).
- [x] `POST /lapangan/harga` memakai handler/use case bersama `harga` (`http_api::harga::pending_kirim_lapangan`) tanpa duplikasi logika.

---

## 5. Progress Implementasi (2026-12-20)

- **Selesai & terverifikasi:**
  - `crates/contexts/lapangan` (domain murni bebas I/O): `TugasLapangan::ensure_can_access` (kepemilikan vs `tugas.kelola`), `sniff_image_magic_bytes` (JPEG/PNG/WebP asli — menolak SVG/script palsu), `validate_storage_key` (blokir `..`, `\`, path absolut, null byte), `new_safe_photo_key` (UUIDv4), `KodeEtikStatus`, dan port `PhotoStorage` (siap filesystem lokal maupun S3/MinIO).
  - `crates/adapters/http-api/src/lapangan.rs`: seluruh 10 route `/v1/lapangan/*` (`tugas/bulk` = `256 KB / 15s`, `POST /v1/lapangan/harga/{id}/foto` = `5 MB / 30s`, reuse handler `harga` untuk `POST /v1/lapangan/harga`) + OpenAPI.
  - Test batas upload foto: `2 MB` melewati L3 (sampai `503`), `6 MB` ditolak L3 (`413`).
- **Pembaruan 2026-12-20 (batch live 05–10):**
  - `ProblemCode::UnsupportedMediaType` (`415`) ditambahkan di `http-core` untuk menolak berkas gambar palsu (magic-byte mismatch).
  - Live verified: `GET /v1/lapangan/tugas/saya`, `/{id}` (`200`), ownership guard user lain tanpa `tugas.kelola` (**`403`**), `/acuan` (`200`, 7.303 B), `/kode-etik` (`200`), `/kinerja` (`200`), dan spoofed SVG `POST .../foto` (**`415`**).
  - `POST/GET /v1/lapangan/harga/{id}/foto` live dengan `LAPANGAN_UPLOAD_DIR`, UUID key, `validate_storage_key`, `nosniff`, dan `Content-Disposition`.
- **Pembaruan 2026-12-21 (`PhotoStorage` S3/R2 + roundtrip JPEG/PNG):**
  - Ditambahkan `put_bytes`, `get_bytes`, `delete_object` di `crates/adapters/object-store/src/lib.rs` dan enum `PhotoStorage::{Local, S3}` di `http-api/src/lapangan.rs` (prefix `lapangan/foto/{key}`).
  - Startup `garda-apiv2` melaporkan **`s3_enabled: true`** (terhubung ke Cloudflare R2 dari `.env`).
  - Test integrasi `apps/apiv2/tests/secondary_mutations_scope.rs` lulus roundtrip **byte-for-byte** JPEG & PNG asli + penolakan path traversal (`../etc/passwd`).
- **Belum selesai / menyusul:**
  - E2E upload foto live ke bucket R2/S3 & E2E PWA sync offline.

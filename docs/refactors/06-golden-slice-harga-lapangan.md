# 06 — Golden Slice: `harga` (#06) & `lapangan` (#07)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 1 (Fondasi & Golden Slice) |
| **Requirement ID** | `CTX-06`, `CTX-07` |
| **Jenis PR** | Refactor Vertical Slice (Template Resmi untuk Fase 2–3) |
| **Prasyarat** | `05` |
| **Dapat Paralel Dengan** | Tidak *(menjadi pola rujukan semua task `07`–`15`)* |
| **ADR Terkait** | **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04** (tanpa trait `*UseCase`), **ADR-06** (atomic `audit_tx`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3, §2.4, §5.3 (`CTX-06`, `CTX-07`), §6 (`NFR-01`–`NFR-03`), §7, §9.3 |
| **Status** | `[~]` Selesai fondasi domain/pg-app & perbaikan fail-closed/epoch; cutover penuh route dari `G1LiveDeps` dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/06-golden-slice-harga-lapangan.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-06, CTX-07).

Ini adalah **Golden Slice** yang menjadi template arsitektur resmi untuk seluruh refactor domain di Fase 2 dan Fase 3 (`07`–`15`).

Prasyarat: Task `05` (`domain` skeleton, `infra-clients`, `http-api/src/core`, `AppState` + `FromRef`) sudah selesai.

Sumber existing yang dirapikan:
- Domain lama: `crates/contexts/harga`, `crates/contexts/lapangan`
- SQL lama: `crates/adapters/postgres-primary/src/ops_05_10.rs`, `ops_secondary.rs`
- Route lama: `crates/adapters/http-api/src/harga.rs` (2× `if let Ok`), `crates/adapters/http-api/src/lapangan.rs` (1× `if let Ok`, enum duplikat `PhotoStorage`)
- Trait lama yang dihapus/disatukan: `DashboardRefreshTrigger` (pakai `kernel::cache::CacheEpochPort`), enum duplikat `PhotoStorage` (pakai `ObjectStorePort`).

Tujuan PR ini (Refactor vertikal penuh tanpa mengubah kontrak API publik `/v1/harga*` & `/v1/lapangan*`):
1. Implementasikan `crates/domain/src/harga.rs` + `harga/{domain,ports,service}.rs` (self-named, tanpa `mod.rs`, 0 `axum`/`sqlx`/`redis`):
   - `domain.rs`: `HargaNominal` (integer/uang aman, **bukan `f64`**), `BulkHargaAction`, aturan **3-role SoD tunggal** (pencatat ≠ validator ≠ penerbit; migrasi `000128`) sebagai satu-satunya sumber kebenaran aplikasi.
   - `ports.rs`: output port aktif saja (`HargaRepository`, `HargaScopeRepository`, `LapanganRepository`, `ObjectStorePort`) — **tanpa** trait `*UseCase` dan **tanpa** `DashboardRefreshTrigger` duplikat (pakai `kernel::cache::CacheEpochPort`).
   - `service.rs`: `HargaService` konkret yang menangani input harga, bulk SoD, pencatatan audit `DITOLAK` saat pelanggaran SoD (HTTP `403`), **error handling eksplisit untuk `incr_epoch`** (hapus `let _ =` — log `warn` terstruktur atau tangani via `CacheEpochPort` tanpa menelan error diam-diam!), dan upload foto lapangan via `ObjectStorePort`.
   - Tambahkan `#[tracing::instrument]` pada method service utama (`NFR-06`).
2. Implementasikan `crates/pg-app/src/repos/harga.rs`:
   - Pindahkan seluruh query tulis/baca `harga` & `lapangan` dari `ops_05_10.rs` / `ops_secondary.rs`.
   - Gunakan `CakupanPeran` **non-optional fail-closed** dari DB pada seluruh query baca/tulis (`404` anti-enumerasi di luar cakupan).
   - Hilangkan N+1 pada endpoint `riwayat`, `versi`, dan `lineage` memakai query batch `WHERE id = ANY($1)`.
   - Pastikan constraint DB SoD `000128` dipetakan ke error domain yang tepat (`403`), bukan `500`.
   - Atomic `audit_tx` (termasuk `DITOLAK` saat SoD gagal) dalam transaksi DB yang sama lewat `pg-shared::tx`.
3. Migrasikan route HTTP ke `State<S>` + `FromRef` (hapus `Extension<G1LiveDeps>`!):
   - Tambahkan `#![deny(deprecated)]` (atau `#[deny(deprecated)]` di modul `harga` & `lapangan`).
   - Hilangkan semua `if let Ok(...)` di `harga.rs` (2 tempat) dan `lapangan.rs` (1 tempat) — konversi ke penanganan error eksplisit.
   - Pastikan `POST /v1/harga` dan `POST /v1/lapangan/harga` tetap memakai ulang `HargaService::kirim_lapangan`.
   - Pertahankan batas body (`POST /v1/harga/bulk` `256 KB / 15s`), validasi magic-byte upload foto (`415`), dan invalidasi Redis `apiv2:dash:epoch` pada `VALIDASI`/`PUBLIKASI`.
4. Wire `HargaService` ke `apps/apiv2/src/state.rs` (`AppState` + `FromRef`).
5. Tulis:
   - Unit test murni di `crates/domain/tests/harga_service.rs` (in-memory stub, tanpa PG/Redis/Axum) yang menguji seluruh skenario SoD 3 peran, audit `DITOLAK`, cakupan wilayah fail-closed, dan `HargaService` bulk behavior.
   - Integration wiring test di `apps/apiv2/tests/` yang memverifikasi seluruh 10 route `/v1/harga*` & 10 route `/v1/lapangan*` tidak bergantung pada `G1LiveDeps`.
   - Verifikasi parity Go ↔ Rust untuk endpoint `/v1/harga*` (termasuk default limit `100` dan shape JSON).

Guardrails:
- Jangan ubah skema JSON response, status code, atau aturan permission `harga.*` / `lapangan.*`.
- Jangan hapus crate lama `crates/contexts/{harga,lapangan}` sebelum Task `16` (tandai re-export/deprecated bila perlu agar build tetap bersih).
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual

### Cakupan Endpoint (20 Route)
- **`/v1/harga` (10 route):** `GET /harga`, `GET /harga/ringkasan`, `GET /harga/tren`, `GET /harga/saya`, `GET /harga/:id`, `GET /harga/:id/riwayat`, `GET /harga/:id/versi`, `GET /harga/:id/lineage`, `POST /harga`, `POST /harga/bulk`.
- **`/v1/lapangan` (10 route):** seluruh route aplikasi lapangan PWA eksisting (berbagi `kirim_lapangan`, upload foto S3/lokal magic-byte `415`, ownership `403`).

### Target File Baru
```text
crates/domain/src/harga.rs
crates/domain/src/harga/{domain,ports,service}.rs
crates/domain/tests/harga_service.rs
crates/pg-app/src/repos/harga.rs
crates/http-api/src/routes/{harga,lapangan}.rs   # (atau lokasi route baru sesuai 05)
```

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah dashboard operasional (`08` → `12`) selain memanggil `CacheEpochPort`.
- Tidak menghapus `crates/contexts/{harga,lapangan}` atau seluruh isi `ops_05_10.rs` (sisa `ingestion` & `ews` dipindah di `09` & `11`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo test -p domain --test harga_service
cargo test -p pg-app -p apiv2
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] Bounded context `crates/domain/src/harga.rs` + `harga/{domain,ports,service}.rs` (3-role SoD, `Rupiah`, output ports aktif saja, `HargaService` konkret dengan `tracing::warn!` pada `incr_epoch`) selesai.
- [ ] Route `harga` & `lapangan` bebas `G1LiveDeps` dan lulus dengan `#[deny(deprecated)]` *(perbaikan fail-closed `if let Ok` & `incr_epoch` selesai; route lama masih dijembatani `G1LiveDeps` hingga cutover `AppState` penuh & Task `16`)*.
- [x] Unit test `domain::harga` (`crates/domain/tests/harga_service.rs`) hijau tanpa DB/Redis/Axum (3-role SoD, `DITOLAK`, fail-closed scope — termasuk perbaikan bug `allows_owner` via exhaustive `match`).
- [x] Helper batch anti-N+1 `fetch_versi_batch` / `fetch_riwayat_batch` (`WHERE entri_id = ANY($1)`) tersedia di `crates/pg-app/src/repos/harga.rs`; invalidasi `apiv2:dash:epoch` tidak menelan error diam-diam.
- [ ] Pemindahan penuh SQL `harga` & `lapangan` dari `ops_05_10.rs`/`ops_secondary.rs` ke `pg-app` & cutover route HTTP *(dijadwalkan bersama Task `16`; `cargo xtask check-arch` lulus dengan `[WARN-LEGACY]`)*.

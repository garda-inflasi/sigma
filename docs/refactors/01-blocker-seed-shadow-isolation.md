# 01 — Blocker: Isolasi Data Sintetis (`--seed-shadow`)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 0 (Blocker Pra-Refactor) |
| **Requirement ID** | `BLK-01` |
| **Jenis PR** | Blocker / Perbaikan Keamanan Data |
| **Prasyarat** | — |
| **Dapat Paralel Dengan** | `02`, `03` |
| **ADR Terkait** | **ADR-07** *(konfirmasi Opsi A kolom `is_synthetic`/`run_origin` + View `app.v_prediksi_live` vs Opsi B skema `ml_shadow`)* |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §1.1, §2.1, §3 (ADR-07), §5.1, §7 |
| **Status** | `[x]` Selesai (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/01-blocker-seed-shadow-isolation.md berdasarkan docs/prd-refactor-rust-architecture.md (BLK-01, ADR-07).

Konteks aktual repo:
- docker/compose.yaml:326 saat ini menjalankan container `ml-worker` dengan flag `--seed-shadow --shadow-prefix _shadow/mlv2`, sehingga menulis langsung ke tabel `ml_training_cycles` dan `ml_predictions` tanpa penanda data sintetis.
- Migrasi tabel serving ML terbaru berada di `db/migrations/000135_mlv2_serving_and_locks.sql` (belum ada kolom `is_synthetic`/`run_origin`).
- Query daftar siklus/prediksi di `apps/apiv2` (`crates/adapters/postgres-primary`) belum menyaring data sintetis.

Tujuan PR ini (HANYA BLK-01, jangan refactor struktur crate):
1. Ubah CLI `apps/mlv2/src/main.rs` agar menerima flag eksplisit `--mode=live|shadow` (wajib/default `live` atau fail-fast bila tidak valid — bukan default diam-diam ke shadow) dan perbarui `docker/compose.yaml` (profil `live` vs `shadow` terpisah).
2. Terapkan isolasi data sintetis sesuai ADR-07:
   - Default (Opsi A): tambah migrasi SQL baru di `db/migrations/` (urutan setelah `000135`) yang menambahkan `is_synthetic BOOLEAN NOT NULL DEFAULT false` dan `run_origin TEXT NOT NULL DEFAULT 'live' CHECK (run_origin IN ('live', 'shadow'))` pada `ml_training_cycles` dan `ml_predictions`, backfill/tandai baris shadow lama secara aman bila teridentifikasi dari metadata/prefix `_shadow/mlv2`, serta buat View `app.v_prediksi_live` (dan pastikan schema `app` dibuat bila belum ada) yang menyaring `WHERE NOT is_synthetic`.
   - Jika user memilih Opsi B (`ml_shadow`), arahkan semua penulisan `--mode=shadow` ke skema `ml_shadow` dengan tabel identik tanpa menyentuh tabel produksi.
3. Perbarui jalur tulis `apps/mlv2` / `crates/ml/ml-data/serving_writer.rs` agar selalu mengisi `is_synthetic` & `run_origin` secara eksplisit sesuai mode (`shadow` → `true, 'shadow'`; `live` → `false, 'live'`).
4. Perbarui query baca siklus/prediksi aktif di `apiv2` (`crates/adapters/postgres-primary`) agar default membaca baris live (`WHERE NOT is_synthetic` atau View `app.v_prediksi_live`), sambil tetap mengizinkan parameter eksplisit khusus audit/diagnostik bila dibutuhkan.
5. Tambahkan subcommand `cleanup-synthetic --dry-run` (default wajib dry-run; butuh `--apply` eksplisit untuk menghapus) di `apps/mlv2` atau `apps/worker` yang melaporkan jumlah baris shadow yang akan dihapus tanpa pernah menyentuh `audit_log` atau data `run_origin = 'live'`.
6. Tambahkan unit/integration test untuk:
   - parsing `--mode=live|shadow` (reject kombinasi tidak valid),
   - query default prediksi/siklus menyembunyikan baris `is_synthetic = true`,
   - `cleanup-synthetic --dry-run` tidak menghapus baris apa pun.

Guardrails:
- Jangan hapus baris produksi maupun `audit_log`.
- Jangan ubah atau tampilkan isi `.env`.
- Jangan lakukan split crate (`pg-app`/`pg-ml`) di PR ini (itu tugas `04`).
- Jalankan `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p mlv2 -p apiv2`, dan validasi `docker compose --project-directory . -f docker/compose.yaml config --quiet`.
```

---

## Scope & Konteks Teknis Aktual

### File Existing yang Disentuh
- `docker/compose.yaml` (service `ml-worker`, sekitar baris `326`)
- `apps/mlv2/src/main.rs` (parsing argumen CLI `--seed-shadow` → `--mode=live|shadow`, subcommand `cleanup-synthetic`)
- `apps/mlv2/src/worker.rs` (penerusan `run_origin` / `is_synthetic`)
- `crates/ml/ml-data/src/serving_writer.rs` *(dan/atau file writer `ml_training_cycles`/`ml_predictions`)* — `[UNVERIFIED — cek nama path persis di crates/ml/ml-data/src/]`
- `db/migrations/000136_*.sql` *(migrasi baru berurutan setelah `000135_mlv2_serving_and_locks.sql`)*
- Query baca prediksi/siklus di `crates/adapters/postgres-primary/src/{domain,ops_11_16,ops_17_21}.rs`

### Target Kontrak Data (Opsi A — Default)
- Kolom pada `ml_training_cycles` & `ml_predictions`:
  - `is_synthetic BOOLEAN NOT NULL DEFAULT false`
  - `run_origin TEXT NOT NULL DEFAULT 'live' CHECK (run_origin IN ('live', 'shadow'))`
  - Index parsial untuk jalur baca panas: `WHERE NOT is_synthetic` (bila belum tercover index eksisting).
- View lintas batas:
  - `app.v_prediksi_live`: proyeksi baris `ml_predictions` dengan `WHERE NOT is_synthetic` (siap dikonsumsi `pg-app` pada task `04` dan `12`).
- CLI `cleanup-synthetic`:
  - Default hanya membaca & mencetak ringkasan (`--dry-run`).
  - Penghapusan hanya berjalan bila flag `--apply` diberikan secara eksplisit dan hanya menyasar `is_synthetic = true AND run_origin = 'shadow'`.

---

## Di Luar Lingkup & Guardrails
- Tidak memindahkan `db/migrations/` ke `crates/pg-shared/migrations/` (dilakukan di `04`).
- Tidak mengubah logika model/training/XAI `mlv2` (dilakukan di `17`–`19`).
- Tidak menghapus container `garda-api`, `garda-worker`, atau `garda-mongodb`.
- Jangan menjalankan `cleanup-synthetic --apply` pada DB dev/prod tanpa meninjau output `--dry-run` terlebih dahulu.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p mlv2 -p apiv2
docker compose --project-directory . -f docker/compose.yaml config --quiet
# Uji dry-run (pastikan 0 baris terhapus dan hanya menarget is_synthetic = true)
cargo run -p mlv2 -- cleanup-synthetic --dry-run
```

---

## Definition of Done (DoD)
- [x] `docker/compose.yaml` tidak lagi menjalankan `ml-worker` dengan `--seed-shadow` tanpa profil/mode eksplisit.
- [x] Migrasi baru (`is_synthetic` + `run_origin` + `app.v_prediksi_live` — atau skema `ml_shadow` bila ADR-07 Opsi B) lulus `up` di DB lokal & idempoten.
- [x] Query baca default `apiv2` untuk `ml_training_cycles` & `ml_predictions` tidak menampilkan baris sintetis.
- [x] `cleanup-synthetic --dry-run` teruji dan tidak menyentuh `audit_log` maupun data live.
- [x] `fmt`, `clippy -D warnings`, dan `test` hijau.

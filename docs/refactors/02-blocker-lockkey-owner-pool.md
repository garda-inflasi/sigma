# 02 — Blocker: `LockKey` Kanonis, `JOB_*_OWNER` & Budget `max_connections`

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 0 (Blocker Pra-Refactor) |
| **Requirement ID** | `BLK-02` |
| **Jenis PR** | Blocker / Perbaikan Koeksistensi Go ↔ Rust |
| **Prasyarat** | — |
| **Dapat Paralel Dengan** | `01`, `03` |
| **ADR Terkait** | **ADR-06** *(konfirmasi formula `LockKey` Go↔Rust & penggunaan PgBouncer / session lock)* |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §1.1, §3 (ADR-06), §5.1, §7, §10 |
| **Status** | `[x]` Selesai (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/02-blocker-lockkey-owner-pool.md berdasarkan docs/prd-refactor-rust-architecture.md (BLK-02, ADR-06).

Temuan aktual repo (terverifikasi):
1. Advisory lock Go dan Rust TIDAK SAMA sehingga job berisiko double-run:
   - Go (`apps/api/internal/platform/jobs/jobs.go:205,237`): `pg_try_advisory_xact_lock(hashtextextended("garda.job." + name, 0))`.
   - Rust (`apps/worker/src/lib.rs:44`): `SHA-256("garda-worker-lock-v1:" + name)` (8 byte pertama).
   - Selain itu `crates/adapters/postgres-primary/src/worker_ops.rs:143` (`migrate`) dan `:442` (`dashboard_refresh`) masih memakai session lock `pg_try_advisory_lock`.
2. Budget koneksi PostgreSQL terlampaui saat koeksistensi:
   - `SHOW max_connections;` = `100` (tanpa PgBouncer).
   - Go `api` = `100`, Go `worker` = `100`, Rust `apiv2` = `10`, Rust `worker-rs` = `10`, `mlv2` = `4` → total `224 > 100`.
3. Daftar 11 job di `apps/worker/src/lib.rs`: `outbox_relay`, `dashboard_refresh`, `kpi_hitung`, `siklus_evaluasi`, `auth_pembersihan`, `audit_partisi`, `audit_verifikasi`, `ews`, `ingestion`, `ml`, `prediksi`.

Tujuan PR ini (HANYA BLK-02, jangan split crate postgres-primary dulu):
1. Definisikan tipe `LockKey` kanonis tunggal di `crates/kernel/src/lock.rs` (mis. `LockKey { namespace: i32, id: i32 }` atau kunci `i64` deterministik yang **identik bit-per-bit** dengan Go `hashtextextended('garda.job.' || name, 0)` — ikuti keputusan ADR-06). Dokumentasikan tabel mapping namespace/id untuk seluruh 11 job + `migrate`.
2. Perbarui `apps/api/internal/platform/jobs/jobs.go` dan `apps/worker/src/lib.rs` (serta `worker_ops.rs`) agar memakai formula advisory lock yang SAMA PERSIS (`pg_try_advisory_xact_lock`). Ganti session lock `pg_try_advisory_lock` pada `dashboard_refresh` (`worker_ops.rs:442`) menjadi `pg_try_advisory_xact_lock`. Untuk `migrate` (`worker_ops.rs:143`), gunakan direct connection bila memakai PgBouncer atau catat eksplisit requirement tersebut sesuai ADR-06.
3. Tambahkan dukungan env kepemilikan job `JOB_<NAMA>_OWNER=go|rust` (default aman agar tidak ada job yang dimiliki ganda) pada `apps/api` (Go worker) dan `apps/worker` (Rust worker), lalu cantumkan konfigurasi eksplisitnya di `docker/compose.yaml` sehingga setiap job hanya memiliki 1 pemilik aktif saat koeksistensi.
4. Tetapkan env & default budget `max_connections` eksplisit di `docker/compose.yaml` dan kode bootstrap pool Go/Rust sehingga jumlah total seluruh binary saat koeksistensi ≤ 80% dari PG `max_connections` (contoh untuk `max_connections=100`: `apiv2=20`, `worker-rs=8`, `mlv2=4`, Go `api=20`, Go `worker=10` → total `62 ≤ 80`).
5. Tulis test yang membuktikan:
   - Go dan Rust menghasilkan kunci advisory lock PostgreSQL yang **identik** untuk setiap job name (atau integration test dua transaksi konkuren: Go mengambil lock → Rust wajib skip, dan sebaliknya),
   - `JOB_<NAMA>_OWNER` mem-filter eksekusi job secara benar (job milik `go` di-skip oleh Rust worker, dan sebaliknya),
   - test config gagal/memberi peringatan jelas bila nilai pool invalid (`0` atau melebihi batas).

Guardrails:
- Jangan ubah logika bisnis di dalam isi masing-masing job (siklus, EWS, ingestion, dll.).
- Jangan ubah atau tampilkan isi `.env`.
- Jangan hapus container legacy Go `garda-api`/`garda-worker`.
```

---

## Scope & Konteks Teknis Aktual

### File Existing yang Disentuh
- `crates/kernel/src/lib.rs` & `crates/kernel/src/lock.rs` *(baru)*
- `apps/worker/src/lib.rs` (ganti `advisory_lock_key` baris `44`, tambah cek `JOB_<NAMA>_OWNER`)
- `crates/adapters/postgres-primary/src/worker_ops.rs` (baris `143` `migrate` & `442` `dashboard_refresh`)
- `apps/api/internal/platform/jobs/jobs.go` (baris `205`, `237` — samakan kunci & cek `JOB_<NAMA>_OWNER`)
- Config pool koneksi DB di `apps/api`, `apps/apiv2`, `apps/worker`, `apps/mlv2` — `[UNVERIFIED — cek nama env pool existing di apps/api dan crates/runtime]`
- `docker/compose.yaml` (set `JOB_*_OWNER` dan env batas pool DB)

### Rincian Budget Koneksi Target (Baseline PG `max_connections = 100`)

| Service | Lama | Target Koeksistensi | Keterangan |
|---|---:|---:|---|
| Go `api` | `100` | `20` | Dipertahankan selama transisi/rollback Caddy |
| Go `worker` | `100` | `10` | Hanya menjalankan job dengan `JOB_*_OWNER=go` |
| Rust `apiv2` | `10` | `20` | Melayani 100% `/api/v1/*` + BFF |
| Rust `worker-rs` | `10` | `8` | Job dengan `JOB_*_OWNER=rust` |
| Rust `mlv2` (`ml` + `ml-worker`) | `4` | `4` (per proses: cek total) | Pastikan `ml` + `ml-worker` dihitung terpisah! |
| **Total** | **`224`** | **`≤ 70` (≤ 80%)** | Sisakan headroom ≥ 20% untuk `garda-migrate`, ops, & psql |

---

## Di Luar Lingkup & Guardrails
- Tidak memindahkan `worker_ops.rs` ke `pg-shared`/`pg-app` (dilakukan di `04`).
- Tidak mengubah aturan bisnis `siklus_evaluasi` atau `ews` (dilakukan di `08` & `09`).
- Tidak memasang PgBouncer di PR ini (hanya dokumentasikan/pastikan kompatibilitas `xact_lock`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p kernel -p worker
(cd apps/api && go test ./internal/platform/jobs/...)
docker compose --project-directory . -f docker/compose.yaml config --quiet
# Verifikasi formula lock identik (jika memakai hashtextextended) & cek SHOW max_connections
```

---

## Definition of Done (DoD)
- [x] `LockKey` tunggal di `crates/kernel/src/lock.rs` terdokumentasi dan **identik** antara Go & Rust (terbukti lewat unit/integration test saling eksklusi).
- [x] `dashboard_refresh` memakai `pg_try_advisory_xact_lock` (bukan session lock); penanganan `migrate` sesuai ADR-06 terdokumentasi.
- [x] Semua 11 job memiliki kepemilikan tunggal lewat `JOB_<NAMA>_OWNER=go|rust` di `docker/compose.yaml` dan kode kedua worker.
- [x] Budget `max_connections` gabungan (termasuk `ml` + `ml-worker` terpisah) ≤ 80% kapasitas PG.
- [x] Seluruh test Go & Rust hijau.

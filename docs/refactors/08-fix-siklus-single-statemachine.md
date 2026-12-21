# 08 — Fix Fungsional: Satu State Machine `siklus` (#17) & Sinkronisasi Nyata `ml_sync` (#18)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 2 (Core Domain & Jobs) |
| **Requirement ID** | `CTX-17` *(fungsi)*, `CTX-18` *(fungsi)* |
| **Jenis PR** | **Fix Fungsional / Perubahan Logika Bisnis** |
| **Prasyarat** | `07` *(Refactor struktur `siklus` & `ml_sync`)* |
| **Dapat Paralel Dengan** | Tidak *(bergantung pada `07`)* |
| **ADR Terkait** | **ADR-04**, **ADR-06** (`LockKey` & `JOB_*_OWNER`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §1.1, §2.4, §5.3 (`CTX-17`, `CTX-18`), §7 |
| **Status** | `[~]` State machine tunggal (`ALERT_EWS` + `INFLASI_MTM` + `data_tersedia`) selesai & hardcode dihapus di `ops_17_21.rs`/`worker_ops.rs`; verifikasi parity integrasi DB/ML live tersisa (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/08-fix-siklus-single-statemachine.md berdasarkan docs/prd-refactor-rust-architecture.md (CTX-17 fungsi, CTX-18 fungsi).

Prasyarat: Task `07` (`domain::siklus`, `pg-app/repos/siklus.rs`, `worker/jobs/{siklus,ml_sync}.rs`) sudah selesai.

Bug / divergensi aktual repo yang wajib diperbaiki di PR ini (terverifikasi dari Tahap 0):
1. `siklus` saat ini punya **3 aturan berbeda**:
   - `crates/contexts/siklus/src/lib.rs:42` (aturan context),
   - `crates/adapters/postgres-primary/src/worker_ops.rs:589` (hanya memeriksa `ALERT_EWS`, mengabaikan `INFLASI_MTM`),
   - `crates/adapters/postgres-primary/src/ops_17_21.rs:32` (hardcode `critical_alerts > 0 || active_alerts >= 5`).
2. Job `ml` & `prediksi` saat ini hanya melakukan `COUNT(*)` / membaca timestamp terbaru tanpa sinkronisasi status/freshness gate nyata atau trigger pipeline.

Tujuan PR ini (HANYA penyatuan state machine `siklus` & job `ml_sync`/`prediksi` nyata):
1. Satukan 3 aturan siklus menjadi **SATU state machine murni** di `crates/domain/src/siklus/domain.rs`:
   - Evaluasi wajib membaca tabel/konfigurasi `aturan_siklus` (termasuk jenis aturan `ALERT_EWS` DAN `INFLASI_MTM` beserta `ambang`-nya — cek skema kolom aktual `aturan_siklus` di migrasi PG terlebih dahulu sebelum menulis kode).
   - Validasi transisi status siklus yang legal (optimistic status guard saat commit di DB agar tidak race antara manual trigger & worker).
   - Hapus logika hardcoded `critical_alerts > 0 || active_alerts >= 5` dan logika parsial worker.
2. Pastikan **ketiga jalur** (endpoint manual `POST /v1/siklus/evaluasi`, job periodik `apps/worker/src/jobs/siklus.rs`, dan callback/event ML) memanggil fungsi yang **sama persis**: `SiklusService::evaluasi(...)`.
3. Perbarui `apps/worker/src/jobs/ml_sync.rs` (dan job `prediksi` bila berada di sana):
   - Lakukan sinkronisasi status & freshness gate nyata dari `mlv2` / `ml_training_cycles` (`WHERE NOT is_synthetic`), deteksi stale model/cycle (> ambang SLA), catat metrik/health per job, dan kirim event/notifikasi status (atau trigger rekonsiliasi) bila terjadi drift atau cycle baru selesai.
   - Hormati `RequestDeadline` / circuit breaker sehingga `mlv2` down hanya menandai status degraded, tidak mematahkan worker loop.
4. Tambahkan unit test komprehensif di `crates/domain/tests/` (tanpa DB/Redis):
   - Semua kasus aturan `ALERT_EWS` dan `INFLASI_MTM` (di bawah ambang, tepat di ambang, di atas ambang, aturan nonaktif),
   - Transisi status valid & invalid (idempotent bila tidak berubah),
   - Bukti jalur manual == jalur worker (input identik → keputusan & alasan identik 100%).
5. Tambahkan integration test di `apps/worker/tests/` & `apps/apiv2/tests/` yang membuktikan:
   - `POST /v1/siklus/evaluasi` == `worker run siklus_evaluasi`,
   - `ml_sync` menangani kondisi `mlv2` down secara graceful & mengabaikan baris `is_synthetic = true`.

Guardrails:
- Jangan mengubah skema tabel `aturan_siklus` tanpa alasan kuat (selaraskan dengan kolom produksi & parity Go `garda-api`).
- Jika aturan `INFLASI_MTM` belum memiliki data input pada salah satu skenario, laporkan eksplisit sebagai warning/field `data_tersedia: false` — JANGAN meng-hardcode `0.0` diam-diam.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual
- `crates/domain/src/siklus/domain.rs` (single state machine murni: `ALERT_EWS` + `INFLASI_MTM` + `ambang`)
- `crates/domain/src/siklus/service.rs` (`SiklusService::evaluasi`)
- `crates/pg-app/src/repos/siklus.rs` (optimistic status guard, baca `aturan_siklus` & metrik `INFLASI_MTM` aktual)
- `apps/worker/src/jobs/siklus.rs` (panggil `SiklusService::evaluasi`)
- `apps/worker/src/jobs/ml_sync.rs` (sinkronisasi freshness/status nyata dari `mlv2` / `ml_training_cycles`)

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah implementasi training/DAG internal `apps/mlv2` (`17`–`19`).
- Tidak mengubah endpoint atau modul `ews` (`09`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p domain -p pg-app -p apiv2 -p worker
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] **1** state machine murni (`crates/domain/src/siklus/domain.rs`) dipakai sebagai acuan tunggal `ALERT_EWS` & `INFLASI_MTM`.
- [x] Aturan `ALERT_EWS` dan `INFLASI_MTM` terevaluasi dan teruji unit test (`crates/domain/tests/siklus_statemachine.rs`), dengan `data_tersedia: false` eksplisit saat data MTM tidak ada.
- [x] Hardcoded rule lama (`critical_alerts > 0 || active_alerts >= 5`) di `ops_17_21.rs::evaluate_and_save_siklus_tx` dihapus dan `INFLASI_MTM` ditambahkan di `ops_17_21.rs` serta `worker_ops.rs::evaluate_siklus_tx`.
- [~] Job `apps/worker/src/jobs/ml_sync.rs` tersedia dan repo `latest_live_ml_cycle` menyaring `WHERE NOT is_synthetic`; sinkronisasi HTTP live ke `mlv2` & integration test DB/mock tersisa.
- [ ] Integration test parity live `POST /v1/siklus/evaluasi` == `worker run siklus_evaluasi` *(unit test murni hijau)*.

# 13 — Fix Fungsional: Persist `KANDIDAT` `model_registry` pada `POST /v1/prediksi/latih`

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 3 (Read Models, Master/CS & IAM) |
| **Requirement ID** | `RM-03` *(fungsi)* |
| **Jenis PR** | **Fix Fungsional / Perbaikan Kontrak E2E** |
| **Prasyarat** | `12` *(Read Models CQRS-lite)* |
| **Dapat Paralel Dengan** | Tidak *(bergantung pada `12`)* |
| **ADR Terkait** | **ADR-04**, **ADR-06** (atomic `audit_tx`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §5.3 (`RM-03`), §7 |
| **Status** | `[~]` Fix persistensi `model_registry` `'KANDIDAT'` + atomic `audit_tx` selesai (panggilan `mlv2` di luar transaksi DB); uji live `prediksi-kpi.spec.ts` & rebuild image tersisa (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/13-fix-prediksi-latih-registry.md berdasarkan docs/prd-refactor-rust-architecture.md (RM-03 fungsi).

Prasyarat: Task `12` (`domain::read_models::prediksi`, `pg-app/queries/prediksi.rs`, route `prediksi` di `http-api`) sudah selesai.

Masalah aktual yang terdeteksi Playwright E2E:
- `apps/web` (`prediksi-kpi.spec.ts`) mengharapkan `POST /v1/prediksi/latih` mencatat entri kandidat baru di tabel `model_registry` dengan status `KANDIDAT` sehingga alur registrasi/promosi model di UI bekerja end-to-end. Saat ini endpoint tersebut meneruskan panggilan ke `mlv2` (`POST /train`), namun belum mem-persist baris `KANDIDAT` di `model_registry`.

Tujuan PR ini (HANYA perbaikan persistensi `model_registry` `KANDIDAT` pada `POST /v1/prediksi/latih`):
1. Inspeksi skema tabel `model_registry` di migrasi SQL + perilaku Go `apps/api/internal/prediksi/` + ekspektasi `apps/web/e2e/prediksi-kpi.spec.ts` terlebih dahulu agar seluruh kolom wajib, constraint unik, dan format response JSON **identik 1:1**.
2. Tambahkan method tulis terfokus (mis. pada `pg-app/src/repos/siklus.rs` atau repository `prediksi` write-side sesuai pemisahan CQRS-lite — pastikan tidak mencampur mutasi write ke read query murni!) untuk menyimpan baris `model_registry` dengan status `KANDIDAT`, metadata hyperparameter/komoditas/versi/run_id, dan **atomic `audit_tx`** dalam transaksi DB yang sama.
3. Pastikan urutan eksekusi aman:
   - Panggilan HTTP `MlTriggerPort` ke `mlv2` (`POST /train`) tetap berada **di LUAR transaksi DB** dengan `RequestDeadline` propagation & circuit breaker (`503` terisolasi saat `mlv2` down).
   - Validasi kegagalan `mlv2` (jangan menulis baris `KANDIDAT` yatim bila `mlv2` menolak `4xx`/`5xx`, kecuali kontrak Go secara eksplisit mencatat status `GAGAL`).
4. Tambahkan unit test (mapping status & validasi payload) dan integration test di `apps/apiv2/tests/` memakai mock server `mlv2`:
   - `mlv2` sukses → baris `model_registry` `KANDIDAT` tersimpan + `audit_log` tercatat + response sesuai kontrak.
   - `mlv2` down/`503` → `503` terisolasi, tidak ada baris `KANDIDAT` korup/yatim.
5. Jalankan `prediksi-kpi.spec.ts` terhadap stack dev (`garda-apiv2` + `garda-web`) bila tersedia.

Guardrails:
- Jangan ubah logika model training di `apps/mlv2` (dikerjakan di `17`–`19`).
- Jangan campurkan perubahan route non-prediksi.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual
- `apps/api/internal/prediksi/` *(referensi parity Go)*
- `apps/web/e2e/prediksi-kpi.spec.ts` *(referensi kontrak E2E UI)*
- `crates/http-api/src/routes/prediksi.rs`
- `crates/domain/src/siklus.rs` / `crates/domain/src/read_models/prediksi.rs`
- `crates/pg-app/src/repos/siklus.rs` (atau write helper terpisah agar `queries/prediksi.rs` tetap read-only!)

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah endpoint `/v1/prediksi` read lainnya yang sudah parity di `12`.
- Tidak mengubah `apps/mlv2`.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p domain -p pg-app -p apiv2
cargo xtask check-arch
# Opsional bila stack dev berjalan:
# (cd apps/web && E2E_BASE_URL=http://localhost pnpm e2e prediksi-kpi.spec.ts)
```

---

## Definition of Done (DoD)
- [x] `POST /v1/prediksi/latih` (`http-api/src/prediksi.rs`) memanggil `mlv2` (`POST /train`) di luar transaksi DB dan hanya pada HTTP 2xx mem-persist baris `model_registry` status `'KANDIDAT'` + `audit_log` atomik (`ops_11_16.rs::insert_model_registry_candidate_tx`, selaras skema `000114`; helper CQRS-lite juga tersedia di `pg-app/src/repos/siklus.rs`).
- [~] Unit test validasi `ModelRegistryCandidate` lulus (`crates/domain/tests/read_models.rs`); mock server integration test `mlv2` sukses & `503` down menunggu test DB.
- [ ] Rebuild `garda-apiv2` & verifikasi live Playwright `prediksi-kpi.spec.ts`.
- [x] `cargo xtask check-arch` lulus.

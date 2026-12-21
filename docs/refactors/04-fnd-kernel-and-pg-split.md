# 04 — Fondasi: `crates/kernel` Ramping & Split `pg-shared` / `pg-app` / `pg-ml`

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 1 (Fondasi & Golden Slice) |
| **Requirement ID** | `FND-01`, `FND-02` |
| **Jenis PR** | Refactor Arsitektur |
| **Prasyarat** | `02`, `03` |
| **Dapat Paralel Dengan** | Tidak *(fondasi wajib untuk `05` dan `17`)* |
| **ADR Terkait** | **ADR-01**, **ADR-02** (split 3 crate, bukan feature flags), **ADR-06** (`audit_tx` & `LockKey`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.2, §2.4, §4.2, §4.3, §5.2, §6 (`NFR-04`, `NFR-05`), §7 |
| **Status** | `[x]` Selesai (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/04-fnd-kernel-and-pg-split.md berdasarkan docs/prd-refactor-rust-architecture.md (FND-01, FND-02, ADR-02).

Prasyarat: Task `02` (LockKey kanonis) dan `03` (deny.toml + xtask check-arch) sudah selesai.

Tujuan PR ini (HANYA fondasi kernel + struktur 3 crate postgres + single migrations/views; JANGAN refactor route HTTP dulu):
1. Rampingkan `crates/kernel` (0 `axum`, 0 `sqlx`, 0 `redis`, 0 `object_store`):
   - Pastikan seluruh kontrak inti tersedia dan terdokumentasi di self-named modules (tanpa `mod.rs`):
     * `error.rs` (`KernelError`)
     * `identity.rs` (`ActorContext`, `Principal`, `CakupanPeran` — fail-closed)
     * `pagination.rs` (`Pagination`, `Page<T>`)
     * `audit.rs` (`AuditEvent`, trait `AuditAppender`)
     * `cache.rs` (trait `CacheEpochPort`, `NoopCacheEpoch`)
     * `lock.rs` (`LockKey` kanonis dari Task `02`)
     * `clock.rs` (trait `Clock`)
   - Aktifkan lint ketat crate baru: `unreachable_pub = "warn"`, `unwrap_used = "deny"`, `expect_used = "deny"`, `mod_module_files = "deny"`.
   - Pertahankan tipe eksisting (mis. `money.rs` / `Rupiah` jika masih dipakai `contexts/*`) lewat re-export kompatibel sementara sampai `16-decommission`.
2. Buat 3 member crate PostgreSQL terpisah (BUKAN feature flags di 1 crate, sesuai ADR-02):
   - `crates/pg-shared/` (deps: `kernel`, `sqlx`):
     * `src/lib.rs`, `src/pool.rs` (`build_pool()`, healthcheck), `src/tx.rs` (`UnitOfWork`/tx helper, `record_audit_tx` atomic, `try_lock_xact(LockKey)`, `begin_repeatable_read_ro`), `src/migrate.rs` (wrapper migrasi).
     * **Single source of truth migrasi:** `crates/pg-shared/migrations/` berisi/mereferensikan migrasi SQL tunggal (pastikan tidak ada drift dengan `db/migrations/` — sinkronkan atau symlink/salin sesuai keputusan migrator tunggal `goose` vs `sqlx::migrate!`).
     * Tambahkan migrasi SQL untuk 2 kontrak PostgreSQL View lintas skema:
       - `ml.v_raw_harga` (dibaca `pg-ml`, sumber harga tervalidasi/raw dari skema web tanpa `pg-ml` query langsung ke tabel write `pg-app`),
       - `app.v_prediksi_live` (dibaca `pg-app`, proyeksi `ml_predictions WHERE NOT is_synthetic`; sinkronkan jika sudah dibuat di Task `01`).
   - `crates/pg-app/` (deps: `kernel`, `pg-shared`, `sqlx` — tambah `domain` setelah crate `domain` dibuat di `05`/`06` atau siapkan scaffold `crates/domain` minimal):
     * `src/lib.rs`, `src/repos.rs` + `src/repos/{iam,audit,master,ingestion,harga,ews,intervensi,siklus,cold_storage}.rs`
     * `src/queries.rs` + `src/queries/{dashboard,eksekutif,prediksi,spasial,kpi}.rs`
     * Untuk PR fondasi ini, buat struktur modul + pindahkan helper bersama/query non-breaking awal (`pool`, `audit_tx` wrapper, `verify_audit_chain_live`), dan beri re-export kompatibilitas bila diperlukan agar `apiv2` & `worker` tetap compile hijau sebelum pemindahan penuh di Task `06`–`15`.
     * Dilarang keras mengimpor `axum`, `ml-core`, atau `pg-ml`!
   - `crates/pg-ml/` (deps: `kernel`, `pg-shared`, `sqlx`):
     * `src/lib.rs`, `src/medallion.rs`, `src/feature_store.rs`, `src/cycles.rs`.
     * Pindahkan bagian ML murni dari `postgres-primary/src/ops_ingestion_medallion.rs` ke `pg-ml/src/medallion.rs` (JANGAN ikut pindahkan `gangguan_jalan`/`optimasi_rute` — itu milik `pg-app/src/queries/spasial.rs`!).
     * Dilarang keras mengimpor `axum`, `domain`, atau `pg-app`!
3. Daftarkan `crates/pg-shared`, `crates/pg-app`, `crates/pg-ml` ke root `Cargo.toml` dan aktifkan validasi mereka di `xtask/src/layer_boundaries.rs`.
4. Siapkan `cargo sqlx prepare --workspace` (jika ada macro query `sqlx::query!`) atau dokumentasikan status `SQLX_OFFLINE` untuk CI (`NFR-05`).
5. Tulis unit/integration test dasar untuk:
   - `pg-shared::tx::try_lock_xact(LockKey)` + `record_audit_tx` rollback behavior,
   - View `ml.v_raw_harga` dan `app.v_prediksi_live` dapat di-query dari PG dev/test.

Guardrails:
- JANGAN hapus `crates/adapters/postgres-primary` di PR ini (masih dipakai `apps/apiv2` & `apps/worker` sampai Task `16`).
- JANGAN ubah route HTTP atau `G1LiveDeps` di PR ini (itu tugas `05`–`15`).
- JANGAN buat dua riwayat migrasi SQL yang divergen (tetap 1 sumber kebenaran).
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual

### Peta Pemecahan `postgres-primary` (11.336 Baris — Referensi PRD §2.4)
- **`pg-shared`:** `lib.rs` (114 baris) + inti `audit_tx.rs` (168 baris) + bagian `migrate`/lock `worker_ops.rs` + migrasi SQL tunggal + DB Views `ml.v_raw_harga` & `app.v_prediksi_live`.
- **`pg-app`:** scaffold `repos/*` & `queries/*` untuk menampung `auth_ops.rs`, `iam_master_ops.rs`, `domain.rs`, `g1.rs`, `ops_05_10.rs`, `ops_11_16.rs`, `ops_17_21.rs`, `ops_secondary.rs`, sisa `worker_ops.rs`, serta `gangguan_jalan`/`optimasi_rute` dari `ops_ingestion_medallion.rs` *(pemindahan isi dilakukan bertahap di Task `06`–`15`)*.
- **`pg-ml`:** bagian medallion ML murni dari `ops_ingestion_medallion.rs` (445 baris) + slot `feature_store.rs` & `cycles.rs` *(terintegrasi penuh di Task `17`–`19`)*.

### File Target Baru
```text
crates/kernel/src/{lib,error,identity,pagination,audit,cache,lock,clock}.rs
crates/pg-shared/{Cargo.toml,migrations/,src/{lib,pool,tx,migrate}.rs}
crates/pg-app/{Cargo.toml,src/{lib,repos,queries}.rs}
  + src/repos/{iam,audit,master,ingestion,harga,ews,intervensi,siklus,cold_storage}.rs
  + src/queries/{dashboard,eksekutif,prediksi,spasial,kpi}.rs
crates/pg-ml/{Cargo.toml,src/{lib,medallion,feature_store,cycles}.rs}
```

---

## Di Luar Lingkup & Guardrails
- Tidak membuat `crates/domain` penuh (dibangun bertahap mulai Golden Slice `06`, atau scaffold kosong bila `pg-app` perlu).
- Tidak menyentuh `crates/ml/*` (mulai di jalur paralel Task `17`).
- Tidak memakai `#[cfg(feature = "...")]` untuk menggabungkan `pg-app` dan `pg-ml` dalam 1 crate (dilarang ADR-02).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace
cargo check -p mlv2 --no-default-features
cargo test -p kernel -p pg-shared -p pg-app -p pg-ml
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] `crates/kernel` memiliki kontrak inti (`error`, `identity`, `pagination`, `audit`, `cache`, `lock`, `clock`) tanpa `axum`/`sqlx`/`redis`.
- [x] `pg-shared`, `pg-app`, dan `pg-ml` berdiri sebagai 3 crate terpisah dengan `pg-app ↔ pg-ml` **0 dependency silang** (diverifikasi `cargo xtask check-arch`).
- [x] Lint `mod_module_files = "deny"`, `unreachable_pub = "warn"`, `unwrap_used = "deny"`, `expect_used = "deny"` aktif di crate baru.
- [x] Single source of truth migrasi SQL + View `ml.v_raw_harga` & `app.v_prediksi_live` terverifikasi di PostgreSQL.
- [x] Workspace tetap compile & semua test existing hijau.

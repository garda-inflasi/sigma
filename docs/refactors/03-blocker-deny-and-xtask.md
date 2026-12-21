# 03 — Blocker: Governance Otomatis (`Cargo.toml`, `deny.toml` & `xtask`)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 0 (Blocker Pra-Refactor) |
| **Requirement ID** | `BLK-03` |
| **Jenis PR** | Blocker / Tooling & CI Governance |
| **Prasyarat** | — |
| **Dapat Paralel Dengan** | `01`, `02` |
| **ADR Terkait** | **ADR-05** (`cargo-deny` + `xtask` berbasis `cargo metadata`, tanpa AST/regex `orphan_ports`) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.1, §3 (ADR-05), §4.1, §4.3, §5.1, §7, §8 |
| **Status** | `[x]` Selesai (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/03-blocker-deny-and-xtask.md berdasarkan docs/prd-refactor-rust-architecture.md (BLK-03, ADR-05).

Temuan aktual repo (terverifikasi):
- Root `Cargo.toml` baris 17-30 menduplikasi 7 member (`spasial`, `cold-storage`, `intervensi`, `policy-brief`, `kpi`, `siklus`, `ml-api`) → tertulis 53 baris, unik 46 crate.
- Compiler aktif `rustc 1.100.1` / `cargo 1.100.1`, `edition = "2024"`, `rust-version = "1.90"`, `cargo-deny 0.22.3` sudah terinstal di lokal.
- `rust-toolchain.toml`, `deny.toml`, dan `xtask/` belum ada.
- `scripts/check_apiv2_boundaries.sh` & `scripts/check_ml_boundaries.sh` memakai `cargo tree | grep` sehingga tidak mendeteksi isolasi `mlv2 → domain/pg-app/http-api`, `pg-app ↔ pg-ml`, atau `worker → http-api`.

Tujuan PR ini (HANYA BLK-03, jangan pindahkan crate domain/pg dulu):
1. Bersihkan 7 duplikasi member di root `Cargo.toml` (sehingga hanya 46 crate unik + `xtask`), dan tambahkan lint Fase 0 `[workspace.lints.clippy] mod_module_files = "deny"` (bila ada `mod.rs` lama yang langsung gagal, laporkan dan pilih: bersihkan `mod.rs` ringan di PR ini atau aktifkan `warn` sementara dan catat daftar file untuk Fase 1–4; jangan matikan lint tanpa catatan).
2. Buat `rust-toolchain.toml` yang mem-pin channel patch spesifik sesuai compiler aktif/baseline repo (`"1.100.1"` atau `"1.90.0"` — cek apakah toolchain tersebut terinstal lokal via `rustup toolchain list`).
3. Buat `deny.toml` yang kompatibel dengan `cargo-deny 0.22.3` untuk aturan global:
   - advisories (CVE/yanked),
   - licenses (allowlist permisif + `UNLICENSED` internal workspace),
   - bans: `multiple-versions = "warn"`, banned global legacy crates (`mongodb`, `pgvector`, `lance` jika ada di crates.io),
   - sources (hanya crates.io resmi + registry internal bila perlu).
4. Buat member crate baru `xtask/` (self-named style, tanpa `mod.rs`):
   - `xtask/Cargo.toml` (minimal deps: `serde`, `serde_json`, `clap` atau manual args)
   - `xtask/src/main.rs` — runner CLI: `check-arch` dan placeholder/scaffold `parity-check` (akan diisi pembandingan HTTP Go↔Rust)
   - `xtask/src/layer_boundaries.rs` — menjalankan `cargo metadata --format-version 1`, membangun graf dependency transitif (normal deps, pisahkan dev-deps bila perlu agar tidak false positive pada test), dan memvalidasi Matriks Isolasi PRD §4.1:
     * `kernel`: dilarang `axum`, `sqlx`, `redis`, `object_store`, `mongodb`, `pgvector`
     * `domain`, `ml-core`, `crates/contexts/*`, `crates/ml/ml-domain`: dilarang `axum`, `sqlx`, `redis`, `object_store`, `mongodb`, `pgvector`
     * `http-api`: dilarang `sqlx`, `redis`, `pg-app`, `pg-ml`
     * `pg-app`: dilarang `axum`, `ml-core`, `pg-ml`
     * `pg-ml`: dilarang `axum`, `domain`, `pg-app`
     * `apps/mlv2` (`mlv2`): dilarang `domain`, `http-api`, `pg-app`
     * `apps/worker` (`worker`): dilarang `http-api`, `ml-core`, `pg-ml`
     * `apps/apiv2` (`apiv2`): dilarang `ml-core`, `pg-ml`
     *(Buat rule table yang melewatkan crate target yang belum ada secara informatif `[SKIP: crate belum dibuat]`, namun WAJIB fail bila crate sudah ada dan melanggar! Juga cek crate legacy `http-api` ↔ `http-admin` yang saat ini aktif.)*
   - `xtask/src/parity_check.rs` — skeleton CLI yang siap membandingkan response JSON Go vs Rust pada host/path terkonfigurasi.
5. Tambahkan alias `.cargo/config.toml` `[alias] xtask = "run --package xtask --"` agar perintah `cargo xtask check-arch` bekerja langsung.
6. Tambahkan unit test di `xtask/src/layer_boundaries.rs` memakai JSON `cargo metadata` tiruan untuk membuktikan checker **GAGAL** saat:
   - `mlv2` menarik `domain` secara transitif (simulasi *feature unification leak*),
   - `pg-app` menarik `pg-ml`,
   - `kernel` menarik `axum`/`mongodb`.
7. Integrasikan `cargo deny check` dan `cargo xtask check-arch` di konfigurasi CI (jika ada `.github/workflows/*.yml`). Perbarui status `scripts/check_*.sh` menjadi deprecated (hapus baru setelah CI hijau, sesuai PRD §8).

Guardrails:
- Jangan pakai regex/AST parser kustom atau `orphan_ports.rs`.
- Jangan ubah logika aplikasi `apiv2`/`worker`/`mlv2`.
- Jangan ubah atau tampilkan isi `.env`.
```

---

## Scope & Konteks Teknis Aktual

### File Existing & Baru
- Root `Cargo.toml` (hapus 7 baris duplikat baris `24–30`, tambah `"xtask"`, aktifkan `mod_module_files` lint)
- `rust-toolchain.toml` *(baru)*
- `deny.toml` *(baru — syntax `cargo-deny 0.22.3`)*
- `.cargo/config.toml` *(baru / update alias `xtask`)*
- `xtask/Cargo.toml`, `xtask/src/main.rs`, `xtask/src/layer_boundaries.rs`, `xtask/src/parity_check.rs` *(baru)*
- `scripts/check_apiv2_boundaries.sh`, `scripts/check_ml_boundaries.sh` *(tandai deprecated setelah `xtask` lulus; hapus di `16` atau setelah CI hijau)*

---

## Di Luar Lingkup & Guardrails
- Tidak memindahkan crate existing atau membuat `pg-shared`/`pg-app`/`pg-ml`/`domain`/`ml-core` (dilakukan di `04`, `05`, `17`).
- Jangan menonaktifkan rule `cargo-deny` CVE secara luas — jika ada advisory transitif pada dependency existing, laporkan/allowlist per-ID dengan alasan tertulis.

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p xtask
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD)
- [x] Root `Cargo.toml` bebas dari 7 duplikasi member.
- [x] `rust-toolchain.toml` ter-pin ke versi patch valid yang terinstal.
- [x] `deny.toml` lulus `cargo deny check` (0 error; setiap pengecualian terdokumentasi per ID).
- [x] `cargo xtask check-arch` lulus via JSON `cargo metadata --format-version 1` + unit test membuktikan deteksi pelanggaran transitif (termasuk *feature unification leak* `mlv2 → domain`).
- [x] Alias `cargo xtask check-arch` berfungsi dan siap dipakai di CI maupun semua task berikutnya (`04`–`19`).

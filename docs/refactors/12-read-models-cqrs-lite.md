# 12 — Read Models CQRS-lite (`RM-01`..`RM-05`)

| Atribut | Nilai |
|---|---|
| **Fase** | Fase 3 (Read Models, Master/CS & IAM) |
| **Requirement ID** | `RM-01`, `RM-02`, `RM-03` *(refactor)*, `RM-04`, `RM-05` |
| **Jenis PR** | Refactor Arsitektur *(Read Side CQRS-lite — fix `POST /v1/prediksi/latih` di Task `13`)* |
| **Prasyarat** | `04`, `05` |
| **Dapat Paralel Dengan** | `07`–`11`, `14` |
| **ADR Terkait** | **ADR-02** (baca `app.v_prediksi_live`), **ADR-03** (`FromRef` + `#![deny(deprecated)]`), **ADR-04** (CQRS-lite) |
| **Referensi PRD** | [prd-refactor-rust-architecture.md](../prd-refactor-rust-architecture.md) §2.3, §2.4, §5.3 (`RM-01`..`RM-05`), §6 (`NFR-01`, `NFR-03`), §7, §9.3 |
| **Status** | `[~]` Selesai `domain::read_models` (5 port CQRS-lite + sanitizer CSV + Haversine), `pg-app/queries/*`, & hapus `if let Ok` di `ops_11_16.rs`; cutover route dari `G1LiveDeps` dilanjutkan sebelum Task `16` (2026-12-21) |

---

## Prompt Eksekusi (Siap Salin)

```text
Kerjakan task docs/refactors/12-read-models-cqrs-lite.md berdasarkan docs/prd-refactor-rust-architecture.md (RM-01..RM-05).

Prasyarat: Task `04` (`pg-shared`, `pg-app`, View `app.v_prediksi_live`) dan `05` (`domain`, `infra-clients`, `http-api/src/core`, `AppState`) sudah selesai.

Cakupan 5 modul proyeksi baca (CQRS-lite):
- `RM-01` #08 Dashboard Operasional (9 route) — `ops_05_10.rs` → `pg-app/src/queries/dashboard.rs`
- `RM-02` #09 Dashboard Eksekutif (1 route) — `g1.rs` → `pg-app/src/queries/eksekutif.rs`
- `RM-03` #11 Prediksi & XAI (11 route) — `ops_11_16.rs`, `domain.rs` → `pg-app/src/queries/prediksi.rs`
- `RM-04` #12 Peta Spasial (14 route) — `ops_11_16.rs`, `ops_ingestion_medallion.rs` (`gangguan_jalan`, `optimasi_rute`) → `pg-app/src/queries/spasial.rs`
- `RM-05` #16 KPI (3 route) — `g1.rs` → `pg-app/src/queries/kpi.rs`

Tujuan PR ini (Refactor read-side tanpa mengubah shape JSON/status code):
1. Implementasikan `crates/domain/src/read_models.rs` + `read_models/{dashboard,eksekutif,prediksi,spasial,kpi}.rs` (self-named, 0 `axum`/`sqlx`/`redis`):
   - Hapus trait duplikat `DashboardCache` & `RefresherPort` (pakai `kernel::cache::CacheEpochPort`).
   - Definisikan query trait murni per read model (`DashboardReadPort`, `EksekutifReadPort`, `PrediksiReadPort`, `SpasialReadPort`, `KpiReadPort`) + helper filter data demo `X-Garda-Data-Env: prod` (dari pemecahan `ml_enrich.rs` Task `05`).
   - Pastikan aturan `CakupanPeran` fail-closed berlaku pada proyeksi dashboard operasional/spasial (termasuk dua ujung wilayah untuk stok/logistik).
2. Implementasikan 5 file query di `crates/pg-app/src/queries/`:
   - `dashboard.rs`: satukan invalidasi/pembacaan epoch Redis `apiv2:dash:epoch` via `CacheEpochPort`; gunakan `REPEATABLE READ READ ONLY`; pastikan shape parity 1:1 dengan Go (`kpi`: `list(4)`, `stok`: object `{ambang_*,...}`, `logistik`: object `{dari,komoditas,ringkasan,rute}`).
   - `eksekutif.rs`: hapus seluruh penamaan berbasis gelombang (`g1`).
   - `prediksi.rs`: wajib baca proyeksi prediksi via View **`app.v_prediksi_live`** (`WHERE NOT is_synthetic`) dan saring `ml_training_cycles` sintetis! Pertahankan reader arsip Parquet S3 > 90 hari lewat `ObjectStorePort` (`infra-clients[object-storage]`).
   - `spasial.rs`: **pindahkan `gangguan_jalan` & `optimasi_rute` keluar dari `ops_ingestion_medallion.rs`**; perbaiki seluruh `if let Ok(...)` di `ops_11_16.rs` (2 tempat); wire `RoutingClient` via `infra-clients[valhalla]` (tetap fallback Haversine + `exclude_polygons` + invalidasi cache Redis `apiv2:spasial:epoch`).
   - `kpi.rs`: query murni KPI; pindahkan formatter CSV murni ke `http-api/src/routes/kpi.rs` (layer HTTP, bukan SQL/domain!).
   - Pastikan **zero N+1** di seluruh endpoint daftar/detail (`WHERE id = ANY($1)`).
3. Migrasikan seluruh 38 route (`dashboard`, `eksekutif`, `prediksi`, `spasial`, `kpi`) di `http-api` ke `State<AppState>` + `FromRef` dengan `#[deny(deprecated)]` (nol `G1LiveDeps`).
4. Pertahankan dukungan `atomic audit_tx` dual-actor impersonasi pada mutasi spasial (`gangguan-jalan`, `optimasi-rute`).
5. Tulis unit test domain/formatter CSV dan parity test Go ↔ Rust untuk seluruh endpoint G1–G3 di atas (termasuk verifikasi `peta.spec.ts` 10/10 bila stack dev aktif).

Guardrails:
- JANGAN ubah perilaku `POST /v1/prediksi/latih` (`KANDIDAT` `model_registry`) di PR ini — itu dipisahkan ke Task `13`!
- JANGAN hapus `crates/contexts/{dashboard,prediksi,spasial,kpi,ml-api}` sebelum Task `16`.
- Jangan ubah atau tampilkan isi `.env` (khususnya `VALHALLA_URL`).
```

---

## Scope & Konteks Teknis Aktual
- **Target File Baru:**
  ```text
  crates/domain/src/read_models.rs
  crates/domain/src/read_models/{dashboard,eksekutif,prediksi,spasial,kpi}.rs
  crates/pg-app/src/queries/{dashboard,eksekutif,prediksi,spasial,kpi}.rs
  crates/infra-clients/src/valhalla.rs         # feature = "valhalla"
  ```
- **Trait dihapus dari jalur baru:** `DashboardCache`, `RefresherPort`.
- **File sumber yang diringankan:** `g1.rs` (sisa hampir kosong), `ops_ingestion_medallion.rs` (`gangguan_jalan`/`optimasi_rute` pindah ke `spasial.rs`), `ops_11_16.rs` (perbaiki 2× `if let Ok`).

---

## Di Luar Lingkup & Guardrails
- Tidak mengubah persistensi `KANDIDAT` `model_registry` pada `POST /v1/prediksi/latih` (Task `13`).
- Tidak memodifikasi pipeline training `apps/mlv2` (`17`–`19`).

---

## Perintah Verifikasi

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check -p mlv2 --no-default-features
cargo test -p domain -p pg-app -p infra-clients -p apiv2
cargo deny check
cargo xtask check-arch
```

---

## Definition of Done (DoD 5 Poin PRD §9.3)
- [x] Kontrak port murni kelima read model (`DashboardReadPort`, `EksekutifReadPort`, `PrediksiReadPort`, `SpasialReadPort`, `KpiReadPort`) tersedia di `crates/domain/src/read_models/` tanpa `DashboardCache`/`RefresherPort`.
- [ ] Seluruh 38 route bebas `G1LiveDeps` dengan `#[deny(deprecated)]` *(menunggu cutover penuh `AppState` & Task `16`)*.
- [x] `pg-app/queries/prediksi.rs` membaca `app.v_prediksi_live`; `pg-app/queries/spasial.rs` menampung `gangguan_jalan`; `pg-app/queries/dashboard.rs` memakai `REPEATABLE READ READ ONLY`; sanitizer CSV formula-injection tersedia & teruji (`crates/domain/tests/read_models.rs`).
- [~] `if let Ok` di `ops_11_16.rs` (`resolve_intervensi_id`/`resolve_cold_storage_id`) diganti `match`; verifikasi parity penuh pasca cutover `AppState` & `peta.spec.ts` tersisa.
- [x] `cargo xtask check-arch` lulus (`[WARN-LEGACY]` tercatat hingga Task `16`).

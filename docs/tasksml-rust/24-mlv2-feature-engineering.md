# 24 — `mlv2` Feature Engineering & Anti-Leakage

**Gelombang:** M2 (✅ Selesai — 20 Des 2026)
**Sumber Python:** `apps/ml/src/garda_ml/features/{alignment,builder,calendar_features,cluster_features,graph_builder,macro_features,price_features,weather_features}.py`
**Crate Rust:** `crates/ml/ml-features`

---

## 1. Kelompok Fitur yang Wajib Identik

| Modul Python | Tanggung Jawab | Aturan Anti-Leakage & Detail |
| ------------ | -------------- | ---------------------------- |
| `price_features.py` | Lag (`1, 3, 7, 14, 30`), rolling statistics, return, volatilitas, umur data | Urutan sumber resmi `PIHPS → SP2KP → BAPANAS`; tipe `KONSUMEN`; bobot lapangan `DIPUBLIKASI=1.0`, `DIVALIDASI=0.8`, `DIAJUKAN=0.3`; lag/rolling hanya memakai data `< cutoff` |
| `weather_features.py` | Agregat iklim/cuaca harian | **Cutoff `t - 2`** (`WEATHER_AVAILABILITY_LAG_DAYS=2`) untuk paritas train/inference; saring prakiraan masa depan |
| `calendar_features.py` | Fitur kalender & musiman keagamaan | Konversi Hijriah → Masehi (`hijri_to_gregorian`), tabel resmi `eid_fitr_date`, `days_until` / `days_since` hari besar, libur nasional tahunan |
| `macro_features.py` | Indikator makro BPS/ekonomi | **`asof_release`** berdasarkan tanggal rilis; bila tanggal rilis kosong pakai lag konservatif: `HARIAN +1d`, `BULANAN +35d`, `TRIWULANAN +60d`, `TAHUNAN +120d` |
| `cluster_features.py` | Profil kabupaten & injeksi cluster | `summarize_regency_profiles` & `inject_cluster_features` dari hasil KMeans |
| `graph_builder.py` | Graf spasial antar kabupaten/kota | `_haversine_km` & Gaussian kernel `bandwidth_km=120.0` → `SpatialGraph` (untuk `pytorch_gnn`) |
| `alignment.py` & `builder.py` | Penyelarasan indeks waktu & perakitan `FeaturePanel` | Hormati staleness max (`TRAIN_ROW=7d`, `LABEL=3d`, `INFERENCE=14d`, `FORECAST=45d`) |

---

## 2. Daftar Task

- [x] **24.1 — `price_features.rs`**
  - Causal lags `1/3/7/14/30`, rolling `ma_7`/`ma_30`, `vol_7`/`vol_30`, `umur_data`, forward labels `target_h{7,14,30}` & `bobot_h{7,14,30}` dengan `MAX_LABEL_STALE_DAYS=3`.
- [x] **24.2 — `weather_features.rs`**
  - Port `build_weather_features` dengan enforcement ketat `t - 2` dan filter `is_forecast == false` (`PRAKIRAAN`).
- [x] **24.3 — `calendar_features.rs`**
  - Port penuh `hijri_to_gregorian`, tabel resmi `IDULFITRI`/`IDULADHA`/`AWAL_RAMADAN` (2018–2030), `eid_fitr_date`, `days_until`, `days_since`, dan seluruh 8 kolom fitur kalender.
- [x] **24.4 — `macro_features.rs`**
  - Port `asof_release` (binary search tanggal rilis terurut + lag konservatif `1/35/60/120`) dan `slugify`.
- [x] **24.5 — `cluster_features.rs` & `graph_builder.rs`**
  - Port `summarize_regency_profiles`, `inject_cluster_features`, koordinat kanonik 23 kabupaten/kota Aceh, `haversine_km`, dan `build_regency_graph(bandwidth_km=120.0)` (row-stochastic).
- [x] **24.6 — `builder.rs` (`FeaturePanel`)**
  - Perakitan `FeaturePanel` kausal hingga `cutoff`.
- [x] **24.7 — Leakage & Unit Tests**
  - Future-mutation anti-leakage test, `t - 2` weather test, `asof_release` monthly lag test, `IDULFITRI` 2025/2026 test, row-stochastic spatial graph test (**5/5 unit test `ml-features` lulus**).

---

## 3. Acceptance Criteria

- [x] Seluruh 6 kelompok fitur dengan nama kolom kanonik identik dengan Python `apps/ml`.
- [x] Test mutasi masa depan (anti-leakage) lulus 100%.
- [x] Tidak ada fitur cuaca lebih baru dari `t - 2` atau data makro sebelum tanggal rilis.

---

## 4. Progress Log (20 Des 2026)

- **Crate `crates/ml/ml-features`:** `price_features.rs`, `weather_features.rs`, `calendar_features.rs`, `macro_features.rs`, `cluster_features.rs`, `graph_builder.rs`, `builder.rs`.
- **Verifikasi:** `cargo clippy --workspace --all-targets -- -D warnings` (0 warning), `cargo test -p ml-features` (**5/5 lulus**), `./scripts/check_ml_boundaries.sh` OK.

# 22 — Kalender Aceh

Satu sumber data untuk hari libur, tradisi, bencana, dan pemulihan di Aceh, yang dipakai model saat melatih dan meramal. Permintaan lengkap: [prompt-kalender-aceh.md](../arch/prompt-kalender-aceh.md).

## Kondisi awal (2026-12-23, DB dev)

**Siklus `C20261223T12Z`**: 248 deret, 242 terbit. Pemenang: `naive` 215, `seasonal_naive` 16, `spatial_sar` 8, `hgb_quantile` 3 (95,5% baseline). MAPE median 0,739%, RMSE median Rp355. Siklus 12,3 detik, tahap model 5,2 detik.

**Riwayat**: 250 deret, 36–696 hari harga per deret (median 690), sejak 1 Februari 2024. Dev kini sama dengan staging, jadi evaluasi tidak perlu membaca staging.

**Sepanjang riwayat** (`ml evaluasi`, titik asal harian 2024-12-01 s.d. 2026-12-22, model dilatih ulang tiap minggu, pemenang dipilih dengan aturan produksi):

| Ukuran                          | Sistem sekarang | Baseline terpilih |
| ------------------------------- | --------------: | ----------------: |
| MAPE semua hari                 |          5,659% |            5,393% |
| MAPE 7 / 14 / 30 hari           | 3,27/5,26/8,45% |   3,19/5,08/7,91% |
| MAPE jendela peristiwa (H±7)    |          5,435% |            4,989% |
| Cakupan interval 80%            |           79,8% |             80,7% |
| Deret yang mengalahkan baseline |     9 dari 247 |                 – |

Artinya:

- MAPE 0,7% pada layar adalah median atas 58 hari terakhir. Rata-rata sepanjang dua tahun jauh lebih besar.
- Model non-baseline terpilih 8% dari waktu, tetapi justru **merugikan**: sistem kalah 0,27 poin dari baseline.
- Hari di sekitar hari besar tidak lebih sulit daripada hari biasa untuk model naif. Ruang perbaikan dari kalender karena itu terbatas; harus dibuktikan, bukan diasumsikan.

Hari besar pada jendela peristiwa: 1 Ramadan, Idulfitri, Iduladha.

## Rencana

| Fase | Isi                                                                                  | Status |
| ---- | ------------------------------------------------------------------------------------ | :----: |
| 0    | `ml evaluasi`, baseline, rencana ini                                                 |   ✅   |
| 1    | Migrasi `000152`, seed referensi kalender, `gangguan_jalan` ↔ bencana               |   ⬜   |
| 2    | `crates/contexts/kalender`, API `/v1/kalender*`, izin `kalender.*`                   |   ⬜   |
| 3    | Halaman `/data/kalender`, penanda di `/prediksi`                                     |   ⬜   |
| 4    | Kalender dari PostgreSQL ke fitur model, riwayat panjang, perbandingan (a)–(d), EWS  |   ⬜   |
| 5    | `docs/arch/kritik-dan-prioritas.md`                                                  |   ⬜   |

Aturan menerima perubahan model: jendela peristiwa membaik **dan** MAPE keseluruhan tidak memburuk lebih dari 0,1 poin. Yang tidak lolos tetap nonaktif di balik konfigurasi.

## Menjalankan evaluasi

```sh
cargo build --release -p ml
# DATABASE_URL dan S3_* sama dengan ml-worker; hanya membaca.
target/release/ml evaluasi --riwayat-hari 1100 --mulai 2024-12-01
```

Sekitar 50 detik di laptop pengembang.

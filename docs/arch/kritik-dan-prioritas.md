# Kritik fitur dan prioritas

Ditulis 2026-12-23 dari DB dev (riwayat harga sama dengan staging) dan `ml evaluasi`. Temuan di bawah **belum dikerjakan**, kecuali yang disebut selesai. Ukuran: K = kurang dari sehari, S = beberapa hari, B = lebih dari seminggu.

## 1. Baseline menang hampir selalu: karena harganya jarang bergerak

**Benar gejalanya, penyebabnya sebagian besar bukan riwayat pendek.** Pada siklus `C20261223T12Z`, 95,5% deret dimenangkan `naive` atau `seasonal_naive`.

- Pada 130.582 pasangan harga SP2KP berjarak 7 hari, **69,6% sama persis** dan hanya 19,4% berubah 5% atau lebih. Untuk daging sapi 93,9% sama persis, gula 90,9%, beras medium 81,1%. Cabai merah keriting paling bergerak: 28,1% sama, 64,0% berubah ≥5%.
- Memperpanjang riwayat latih dari 150 ke 900 hari menurunkan MAPE model boosting dari 6,57% ke 6,16%, dan `ridge_ets_ensemble` dari 7,24% ke 5,81%. Keduanya tetap kalah dari `naive` (5,35%).

**Dampak:** model yang rumit hampir tidak menambah nilai untuk beras, daging, dan gula. Ruang perbaikan ada di cabai dan bawang.
**Usulan:** pakai baseline saja untuk komoditas yang harganya diam, dan pusatkan pengembangan pada CBM-KRT, CBR-RWT, dan BWM. **Ukuran:** S. **Prioritas:** tinggi.

## 2. MAPE rendah menyesatkan

**Benar.** Median MAPE di layar 0,739%, dihitung dari 58 hari terakhir tiap deret. Rata-rata sepanjang dua tahun 5,4–5,7%, dan 7,9–8,2% untuk 30 hari. Model naif otomatis tampak hebat bila harga diam, padahal model itu tidak pernah meramalkan lonjakan.

**Usulan:** tambahkan dua ukuran di `apps/ml/src/evaluasi.rs` dan di layar: (a) ketepatan arah, dihitung hanya pada target yang berubah ≥1%; (b) presisi dan recall lonjakan ≥10% dalam 7 hari, yang terjadi pada 5,8% pasangan. **Ukuran:** S. **Prioritas:** tertinggi, karena tanpa ini perbaikan model tidak terlihat.

## 3. Riwayat berbeda per lingkungan

**Tidak berlaku lagi.** Dev kini berisi 143.738 baris SP2KP dari 23 kabupaten/kota sejak 2024-02-01, disamakan dengan staging. Yang tersisa: harga BI (`SRC-BI`) baru ada sejak 2026-08-24.

## 4. Data bencana dan logistik kosong, tetapi tampil sebagai 0

**Benar.** `gangguan_jalan`, `neraca_wilayah`, `stok_cold_storage`, dan `entri_harga` masing-masing 0 baris di dev. Kartu `LOGISTIK` tetap muncul di 242 dari 242 deret dengan kontribusi 0 dan kalimat "Tidak ada gangguan jalan aktif" (`apps/ml/src/cards.rs`, cabang `FactorGroup::Logistics`). Pembaca mengira jalan sudah diperiksa.

**Usulan:** bila tabelnya tidak pernah terisi atau sudah lama tidak diperbarui, tulis "Belum ada data gangguan jalan" dengan kontribusi kosong, bukan 0. **Ukuran:** K. **Prioritas:** tinggi.
**Terkait:** bencana November 2025 sudah ada di Kalender Aceh, tetapi masih DRAF sampai SK-nya diperiksa manusia.

## 5. Prakiraan BMKG belum bisa diuji

**Belum cukup data.** `crawl_runs` baru mencatat 6 run `prakiraan_cuaca_adm4` pada 2026-12-22 dan 2026-12-23. `crates/ml/ml-data/src/raw_discovery.rs` sengaja mengecualikan prakiraan dari fitur latih, dan itu tepat: memakai cuaca yang sudah terjadi sebagai pengganti prakiraan adalah kebocoran.

**Usulan:** simpan setiap prakiraan beserta waktu terbitnya mulai sekarang. Uji setelah kira-kira enam bulan, dengan prakiraan yang benar-benar terbit pada titik asal. **Ukuran:** K untuk memastikan penyimpanan, S untuk pengujian. **Prioritas:** rendah.

## 6. Kode ganda dan dokumen usang

**Benar.**

- `crates/ml-core` (1.290 baris) anggota workspace, tetapi tidak ada crate lain yang bergantung padanya; isinya diganti `crates/ml/*`. Usulan: hapus dalam PR terpisah. **Ukuran:** K.
- `make openapi/sync` dan `openapi/check` menyalin ke `apps/api/pkg/swagger/openapi.yaml`, jalur layanan Go yang sudah dihapus, jadi keduanya gagal. `packages/contracts/openapi.yaml` terakhir berubah 2026-11-24 dan tidak memuat rute baru. Usulan: hasilkan dari spesifikasi rute Rust atau hapus. **Ukuran:** S.
- `PIPELINE-DATA-ML.md`, `ARCHITECTURE.md`, `SKEMA-DATABASE.md`, dan `README.md` masih menyebut MongoDB, Python, atau repositori Go. Bagian yang menyangkut kalender sudah diperbarui; sisanya belum. **Ukuran:** S.
- Selesai di pekerjaan ini: `ml-features::builder` (tidak dipakai siapa pun) dan tabel tanggal di `calendar_features.rs` dihapus.

**Prioritas:** sedang.

## 7. Dari ramalan ke tindakan

**Dua celah.**

- **Waktunya terlambat.** Aturan `LONJAKAN_HARGA` membandingkan harga hari ini dengan rata-rata beberapa hari terakhir, jadi menyala **setelah** harga naik. EWS kini menambahkan konteks "menjelang meugang", tetapi belum ada peringatan yang berangkat dari proyeksi atau dari kalender itu sendiri. Operasi pasar perlu disiapkan sebelumnya. Usulan: pengingat persiapan H-14 dan H-7 meugang per kabupaten dari Kalender Aceh, terpisah dari EWS. **Ukuran:** S.
- **Hasil tidak pernah diukur.** Ada 34 intervensi, tetapi tabel `intervensi` tidak punya kolom harga sebelum atau sesudah, dan tidak ada kode yang membandingkannya. Usulan: untuk setiap intervensi selesai, bandingkan perubahan harga 14 hari dengan kabupaten tetangga yang tidak diintervensi. **Ukuran:** S.

**Prioritas:** tinggi.

## Tiga hal paling dibutuhkan

1. **Ukur lonjakan, bukan hanya MAPE** (temuan 2). Ini yang menentukan apakah perubahan model berikutnya berguna.
2. **Peringatan persiapan sebelum meugang dan evaluasi hasil intervensi** (temuan 7). Kalendernya sudah ada; ini menghubungkannya ke tindakan.
3. **Isi data yang kosong dan berhenti menampilkan 0 untuk data yang tidak ada** (temuan 4), dimulai dari verifikasi SK bencana November 2025 dan pencatatan gangguan jalan.

# Prompt: Kalender Aceh (hari libur, peristiwa, bencana & pemulihan) yang ikut melatih model

> Salin mulai dari "Tujuan" ke sesi Claude Code baru, atau tulis: `Kerjakan docs/arch/prompt-kalender-aceh.md, mulai Fase 0`.
> Fakta kode dan data di bawah diperiksa pada 2026-12-23 (commit `11b094d`). Nomor baris bisa bergeser.

## Tujuan

Bangun fitur **Kalender Aceh**: satu sumber data untuk hari libur, tradisi/peristiwa, bencana, dan masa pemulihan di Aceh. Data dikelola lewat menu sendiri (CRUD + persetujuan), punya dasar hukum, bertambah setiap tahun, dan **dipakai model ML saat melatih maupun meramal**.

Fitur berhasil bila:

1. Petugas dapat menambah kalender tahun baru tanpa mengubah kode.
2. Perubahan yang disetujui terbaca oleh siklus ML berikutnya, dan siklus itu mencatat versi kalender yang dipakainya.
3. Dampaknya pada akurasi **diukur dan dilaporkan apa adanya**, termasuk bila tidak membaik.

## Aturan kerja

- Baca dulu: `docs/todos/00-cara-kerja.md` (MIG → SEED → API → FE → TES → DoD), `docs/arch/PIPELINE-DATA-ML.md`, `docs/design.md`, `apps/web/AGENTS.md`. Sebagian dokumen masih menyebut Go, Python, dan MongoDB; bila berbeda, **kode Rust yang berlaku**.
- Kerjakan per fase, satu commit per fase, di branch `feat/kalender-aceh`. Jangan sentuh perubahan lokal yang belum di-commit (`docker/compose.*`, `scripts/deploy/*`, `docs/accounts.md`).
- Jangan deploy, dan jangan menulis ke DB staging atau produksi.
- Jangan menjalankan seed demo ke DB dev. Tes integrasi memakai DB uji terpisah, bukan DB dev.
- Tidak ada data rekaan. Tanggal, nomor peraturan, atau wilayah yang belum terverifikasi disimpan sebagai `DRAF` dengan catatan, bukan ditebak.
- UI, pesan galat, dan dokumentasi berbahasa Indonesia. Pakai komponen dan token yang sudah ada.

## Kondisi sekarang

Verifikasi ulang secara singkat sebelum mengubah.

**Kalender tertanam di kode, di tiga tempat yang tidak sama:**

| Lokasi                                                     | Isi                                                            | Masalah                                                                                                                   |
| ---------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| `crates/ml/ml-features/src/calendar_features.rs`           | Idulfitri, Iduladha, awal Ramadan 2018–2030, Natal, Tahun Baru | Tanggal berubah = ubah kode. Tidak ada meugang, Maulid, libur daerah, atau dimensi wilayah                                |
| `crates/contexts/prediksi/src/pelatihan.rs` (`hari_libur`) | Minggu + 5 tanggal tetap                                       | Idulfitri dan Iduladha tidak dianggap libur                                                                               |
| `crates/ml-core/src/features/calendar.rs`                  | Idulfitri 2025–2028                                            | Mencatat Idulfitri 2026 pada 20 Maret, sedangkan tabel pertama 21 Maret. Crate ini tampaknya hanya dipakai tesnya sendiri |

**Model belum bisa belajar dari kalender:**

- `POOLED_WINDOW_DAYS = 150` (`apps/ml/src/backtest.rs`): GBDT, ridge, dan SAR hanya melihat sekitar 5 bulan, jadi paling banyak satu kejadian dari setiap hari besar tahunan.
- Riwayat dipotong 400 hari di dua tempat (`HISTORY_DAYS` di `apps/ml/src/fusion.rs` dan `crates/ml/ml-data/src/raw_discovery.rs`), ditambah `MAX_RUNS_PER_DATASET = 600`. `ML_HISTORY_DAYS` (bawaan 1100) dibaca di `config.rs` tetapi tampaknya tidak dipakai.
- Fitur diambil pada **hari asal** `t`, bukan **hari target** `t + h`. Untuk h=30, model tidak diberi tahu langsung bahwa hari targetnya meugang.
- Backtest hanya mencakup sekitar 58 hari terakhir, sehingga akurasi di sekitar hari besar biasanya tidak pernah diuji.
- SARIMAX meramal dengan `predict_sarimax(&p, MAX_HORIZON, None)`: tanpa variabel eksogen masa depan.
- Jalur `/predict` (`crates/ml/ml-http/src/inference.rs`) menambahkan `efek_libur * 0.5` rata ke 7 hari pertama, tanpa melihat apakah hari itu libur.
- `kal_hari_sejak_idulfitri`, `kal_hari_ke_iduladha`, dan `kal_bulan` dihitung tetapi tidak masuk `FEATURE_NAMES` di `panel.rs`.

**Bencana hampir tidak terlihat oleh model:**

- Satu-satunya masukan adalah `gangguan_jalan`, dan di DB dev isinya 0 baris.
- `create_gangguan_tx` selalu mengisi `mulai = NOW()` dan PATCH tidak dapat mengubahnya, jadi bencana lampau tidak bisa dicatat dengan tanggal yang benar.
- Tidak ada konsep fase tanggap darurat, transisi, atau pemulihan.

**Kondisi awal model** (DB dev, siklus `C20261223T01Z`, 241 deret): `naive` menang di 212 deret dan `seasonal_naive` di 16. Hanya 13 deret (5,4%) yang dimenangkan model non-baseline. Kebanyakan deret dev punya sekitar 268 sampel. Staging punya riwayat SP2KP sejak Februari 2024, dev belum.

## Fase 0: Ukur dulu, lalu rencana

1. Catat baseline: jumlah pemenang per model, MAPE per horizon, dan panjang riwayat per deret.
2. Tambahkan evaluasi **jendela peristiwa**: MAPE khusus untuk hari target H-7 sampai H+7 hari besar, dipisah dari hari biasa. Tanpa ini manfaat fitur tidak bisa dibuktikan.
3. Tulis rencana singkat di `docs/todos/22-kalender-aceh.md`, lalu lanjutkan. Berhenti untuk bertanya hanya bila ada keputusan yang mengubah skema atau hak akses di luar prompt ini.

## Fase 1: Skema dan data

Migrasi goose dengan nomor berikutnya (terakhir saat ini `000151`), lengkap dengan `Up`, `Down`, dan GRANT untuk `garda_aplikasi`. Rancangan awal; sesuaikan nama dengan konvensi repo:

**`kalender_regulasi`** (dasar hukum): jenis (`SKB_MENTERI`, `QANUN`, `PERGUB`, `KEPGUB`, `SE_GUBERNUR`, `PERBUP_PERWAL`, `KEPBUP_KEPWAL`, `LAINNYA`), nomor, tahun, tentang, tanggal penetapan, tanggal berlaku, URL sumber, status (`BERLAKU`, `DIUBAH`, `DICABUT`), rujukan ke regulasi pengganti.

**`kalender_peristiwa`** (satu baris per kejadian per tahun):

- Identitas: kode unik, `seri_kode` (mis. `MEUGANG_RAMADAN`, penghubung kejadian lintas tahun), nama, deskripsi.
- `kategori`: `LIBUR_NASIONAL`, `CUTI_BERSAMA`, `LIBUR_DAERAH`, `KEAGAMAAN`, `TRADISI`, `PERINGATAN`, `EVENT`, `PANEN`, `BENCANA`.
- `hari_libur` (boolean) terpisah dari kategori: meugang atau peringatan tsunami bisa memengaruhi harga tanpa menjadi libur resmi.
- `tanggal_mulai`, `tanggal_selesai` (boleh kosong hanya untuk bencana yang masih berlangsung), tanggal Hijriah opsional.
- `kepastian`: `PERKIRAAN` atau `DITETAPKAN`. Tanggal Hijriah tahun depan adalah perkiraan sampai ada penetapan.
- `diketahui_pada`: kapan informasi ini tersedia bagi publik. **Wajib**, karena menentukan apa yang boleh dilihat model.
- `cakupan` (`PROVINSI` atau `KABUPATEN`) dengan tabel relasi wilayah, dan relasi opsional ke komoditas terdampak.
- `status`: `DRAF`, `DIAJUKAN`, `DISETUJUI`, `DITOLAK`, `DIARSIPKAN`; pengaju, penyetuju, waktu, alasan, versi.
- `regulasi_id`: wajib untuk `LIBUR_NASIONAL`, `CUTI_BERSAMA`, dan `LIBUR_DAERAH` sebelum disetujui.

**`kalender_bencana`** (rincian 1:1 untuk kategori `BENCANA`): jenis (banjir, banjir bandang, longsor, gempa, tsunami, kekeringan, karhutla, erupsi, lainnya), tingkat keparahan, ringkasan dampak pada pasokan, sumber data.

**`kalender_bencana_fase`**: fase (`SIAGA`, `TANGGAP_DARURAT`, `TRANSISI_PEMULIHAN`, `REHAB_REKON`, `SELESAI`), **per kabupaten**, mulai, selesai, `diketahui_pada`, regulasi. Perpanjangan adalah baris baru, bukan menimpa tanggal lama, supaya riwayat keputusan tetap utuh.

Batasan di basis data: tanggal selesai ≥ mulai, tidak ada duplikat `seri_kode` + tanggal mulai + cakupan yang aktif, dan fase satu kabupaten pada satu bencana tidak tumpang tindih.

Hubungkan `gangguan_jalan` ke bencana (FK opsional). Izinkan `mulai` diisi mundur saat membuat dan mengubah gangguan, dengan validasi dan audit.

### Data awal (`db/seeds/reference`, idempoten)

- Pindahkan tabel tanggal 2018–2030 dari `calendar_features.rs`. Tahun yang sudah ditetapkan diberi `DITETAPKAN` setelah dicek ke sumber resmi, sisanya `PERKIRAAN`.
- Libur nasional dan cuti bersama minimal 2024–2027 dari teks SKB resmi. Untuk 2027, media menyebut SKB Menag 1205/2026, Menaker 3/2026, dan PANRB 2/2026 (15 September 2026), dengan 18 libur nasional dan 8 cuti bersama. **Cocokkan dengan dokumen aslinya**, jangan mengandalkan ringkasan media.
- Peristiwa Aceh: meugang (menjelang Ramadan, Idulfitri, Iduladha), kenduri Maulid (musimnya panjang dan berbeda antarwilayah), Nuzulul Quran, tahun ajaran baru, dan masa panen bila ada sumbernya.
- 15 Agustus (Hari Damai Aceh) dan 26 Desember (peringatan tsunami) disimpan sebagai `PERINGATAN` dengan `hari_libur = false`. Pencarian 2026-12-23 hanya menemukan **usulan** DPRA untuk menjadikannya libur daerah, bukan aturan yang berlaku. Ubah hanya bila ada qanun atau keputusan resminya.
- Libur daerah bisa ditetapkan per tahun lewat Keputusan Gubernur (contoh: libur Iduladha 2024, Kepgub 100.3.3.1/845/2024). Jadi libur daerah tidak boleh otomatis berulang ke tahun berikutnya.
- Bencana hidrometeorologi November 2025, sebagai `DRAF` untuk diverifikasi ke JDIH Aceh dan BNPB/BPBA. Laporan media: tanggap darurat 27 Nov 2025 – 29 Jan 2026; transisi mulai 29 Jan 2026 (Kepgub 300.2/69/2026), diperpanjang sampai 30 Jul 2026; rehab-rekon mulai 1 Agu 2026. Tanggal berbeda di beberapa kabupaten, misalnya Pidie Jaya.

## Fase 2: API

Ikuti pola `crates/adapters/http-api/src/master.rs`, `crates/contexts/master`, dan `*_ops.rs`. Buat konteks baru `crates/contexts/kalender` untuk aturan domain murni.

- `GET /v1/kalender` (filter tahun, rentang, kategori, status, kabupaten, kata kunci; berhalaman), `GET /v1/kalender/{id}`, dan `GET /v1/kalender/{id}/riwayat`.
- `POST`, `PATCH`, `DELETE` untuk peristiwa. Data yang pernah disetujui **diarsipkan, bukan dihapus**, karena siklus ML lama merujuknya.
- `POST /{id}/ajukan`, `/setujui`, `/tolak`.
- CRUD regulasi dan fase bencana, termasuk aksi "perpanjang fase".
- `POST /v1/kalender/salin-tahun`: buat `DRAF` tahun berikutnya. Tanggal Masehi tetap disalin, tanggal Hijriah dihitung sebagai `PERKIRAAN`; libur daerah, cuti bersama, dan bencana tidak disalin.
- `POST /v1/kalender/impor`: CSV/XLSX dengan pratinjau dan laporan galat per baris. Pakai ulang pola `/data/impor`.
- `GET /v1/kalender/ekspor` (CSV) dan `GET /v1/kalender/kelengkapan?tahun=` (yang belum ada, masih perkiraan, atau tanpa dasar hukum).

Izin baru: `kalender.lihat`, `kalender.kelola`, `kalender.setujui`. Perbarui katalog izin di API, seed RBAC, `permissions.ts`, dan `routes.ts` bersamaan. Usulan: semua peran pembaca data mendapat `lihat`; `MANAJER_DATA` dan `MANAJER_PROGRAM` mendapat `kelola`; `STRATEGIS_BPS` dan `STRATEGIS_FMIPA` mendapat `setujui`. Pengaju tidak boleh menyetujui usulannya sendiri. Semua mutasi masuk audit dengan data sebelum dan sesudah. Pakai kontrol versi agar dua penyunting tidak saling menimpa. Perbarui OpenAPI.

## Fase 3: Menu dan halaman

Menu sendiri **"Kalender Aceh"** di grup Data (`apps/web/src/lib/nav.ts`), rute `/data/kalender`, dengan tab:

1. **Kalender**: tampilan bulan dan tahun, warna per kategori, penanda "perkiraan", filter wilayah.
2. **Daftar**: tabel dengan cari, saring, ekspor, tambah, ubah, dan arsipkan.
3. **Bencana & pemulihan**: linimasa fase per kabupaten, tombol perpanjang dan tutup fase, tautan ke gangguan jalan.
4. **Dasar hukum**: daftar regulasi dan peristiwa yang memakainya.
5. **Persetujuan**: antrean dengan perbandingan sebelum/sesudah.
6. **Dampak ke model**: versi kalender pada siklus terakhir, pergerakan harga historis di sekitar peristiwa per komoditas, dan akurasi hari peristiwa dibanding hari biasa. Tampilkan jumlah kejadian; bila kurang dari 3, tulis "data belum cukup".

Panel detail memuat dasar hukum, wilayah, komoditas, riwayat perubahan, dan siklus ML yang memakainya. Tampilkan peringatan kelengkapan tahun depan mulai Oktober. Sediakan keadaan kosong, memuat, dan galat; dukung ponsel, mode gelap, dan papan ketik.

Tampilkan juga peristiwa sebagai penanda di grafik `/prediksi`, dan perbarui kartu `KALENDER` di `apps/ml/src/cards.rs` agar menyebut peristiwa nyata (mis. "Meugang Ramadan 5 hari lagi").

## Fase 4: Integrasi ML

**Satu sumber kalender.** Muat peristiwa `DISETUJUI` dari PostgreSQL sekali per siklus dan teruskan ke pembuat fitur. Ganti ketiga kalender di atas dengan sumber ini. Bila DB tidak terbaca, pakai salinan kalender terakhir yang berhasil dan catat peringatan; jangan diam-diam menganggap "tidak ada libur". Pastikan `ml-core` memang tidak dipakai, lalu usulkan penghapusannya sebagai pekerjaan terpisah.

**Tanpa kebocoran waktu.** Pada hari asal `t`, model hanya boleh memakai baris dengan `diketahui_pada <= t`:

- Libur terjadwal pada `t + h` boleh dipakai karena memang sudah diketahui.
- Bencana tidak boleh terlihat sebelum terjadi. Tanggal akhir fase dan perpanjangannya tidak boleh terlihat sebelum diputuskan.
- Tulis tes khusus untuk ketiga kasus ini.

**Fitur berbasis hari target**, dihitung untuk `t + h` per kabupaten. Mulai dari sedikit:

- jarak ke dan sejak meugang/Idulfitri/Iduladha terdekat (dibatasi, dengan tanda arah);
- Ramadan, musim Maulid, dan jumlah hari libur antara `t` dan `t + h`;
- fase bencana aktif pada `t`, lama hari sejak mulai, dan porsi tetangga yang terdampak.

Gabungkan peristiwa sejenis; jangan membuat satu kolom per nama peristiwa, karena kejadiannya terlalu sedikit dan model akan menghafal. Matriks fitur menjadi bergantung pada horizon, jadi sesuaikan `panel.rs`, `fit_pooled`, jalur prediksi, dan SHAP bersama-sama.

**Riwayat lebih panjang.** Jadikan batas riwayat satu konfigurasi (`ML_HISTORY_DAYS`) yang benar-benar dipakai, dan naikkan jendela latih agar memuat minimal dua siklus tahunan bila datanya ada. Beri bobot lebih besar pada data baru supaya tetap mengikuti tren terkini. Ukur waktu siklus dan memori sebelum dan sesudahnya. Periksa juga batas jumlah run dan penipisan baris (`MAX_POOLED_ROWS = 2000`), agar hari peristiwa yang langka tidak terbuang.

**Periode bencana.** Jangan menghapus data bencana begitu saja. Bandingkan tiga cara: apa adanya, dengan fitur fase, dan dengan bobot lebih kecil. Pilih lewat backtest.

**SARIMAX dan `/predict`.** Isi variabel eksogen masa depan dari kalender. Di `/predict`, terapkan efek libur hanya pada tanggal yang memang libur; jaga kompatibilitas kontraknya.

**Pembaruan otomatis.** Persetujuan kalender menaikkan versi kalender. Siklus berikutnya memakainya dan menyimpan versi serta hash-nya di `ml_training_cycles`. Pemicu langsung ke `ml-worker:8092/run` boleh ditambahkan dengan jeda penggabungan, agar 30 persetujuan tidak menjadi 30 pelatihan. Periksa perilakunya bila siklus dijalankan ulang pada jam yang sama, karena `cycle_id` dibuat per jam.

**EWS.** Kenaikan harga menjelang meugang tetap dilaporkan, dengan konteks "menjelang meugang". Jangan menurunkan tingkat keparahan secara otomatis.

### Syarat menerima perubahan model

Jalankan perbandingan pada data dan titik asal yang sama: (a) model sekarang, (b) + riwayat panjang, (c) + kalender pada hari target, (d) + fase bencana. Uji pada titik asal yang tersebar sepanjang riwayat, termasuk minimal satu Ramadan–Idulfitri yang tidak ikut dilatih.

Laporkan MAPE keseluruhan, MAPE jendela peristiwa, cakupan interval 80%, dan jumlah deret yang mengalahkan baseline. Aktifkan sebuah komponen hanya bila memperbaiki jendela peristiwa **dan** tidak memperburuk MAPE keseluruhan lebih dari 0,1 poin persen. Bila tidak lolos, biarkan nonaktif di balik konfigurasi dan jelaskan sebabnya. Jangan melonggarkan aturan pemilihan pemenang supaya model baru menang.

DB dev kekurangan riwayat untuk uji ini. Siapkan perintahnya, lalu minta izin sebelum membaca data staging atau menjalankan backfill.

## Fase 5: Kritik fitur yang ada

Tulis `docs/arch/kritik-dan-prioritas.md`: temuan, bukti (berkas:baris atau hasil kueri), dampak, usulan, perkiraan ukuran pekerjaan, dan prioritas. Periksa minimal dugaan berikut, dan bantah bila ternyata salah:

1. **Akurasi**: 94,6% deret dimenangkan baseline. Apakah penyebabnya riwayat pendek, harga sumber yang jarang berubah, atau modelnya?
2. **MAPE rendah bisa menyesatkan**: harga yang diam membuat model naif tampak hebat. Usulkan metrik arah perubahan dan ketepatan mendeteksi lonjakan.
3. **Riwayat berbeda per lingkungan**: staging punya data sejak 2024, dev belum.
4. **Data bencana dan logistik kosong**: kartu `LOGISTIK` tampil di semua 241 deret dengan kontribusi 0. Lebih baik "belum ada data" daripada 0.
5. **Cuaca**: data prakiraan BMKG belum dipakai untuk hari ke depan. Apakah prakiraan yang tersimpan cukup untuk diuji tanpa kebocoran?
6. **Kode ganda dan dokumen usang**: `ml-core` dibanding `crates/ml/*`, serta dokumen yang masih menyebut Go, Python, dan MongoDB.
7. **Dari ramalan ke tindakan**: apakah peringatan menjelang meugang datang cukup awal untuk operasi pasar, dan apakah hasil intervensi pernah dibandingkan dengan harga sesudahnya?

Tutup dengan **tiga hal paling dibutuhkan saat ini**, berurutan. Jangan mengerjakan temuan di luar lingkup tanpa persetujuan.

## Tes dan selesai

- Migrasi naik–turun–naik pada DB kosong; seed referensi dijalankan dua kali tanpa menambah baris.
- Aturan domain: tanggal, tumpang tindih fase, wajib regulasi, pengaju ≠ penyetuju, salin tahun, konversi Hijriah.
- API: 200/400/401/403/404/409 dan catatan audit.
- ML: tidak ada kebocoran, kalender kosong, DB gagal, dimensi wilayah, dan kesamaan fitur saat latih dan ramal.
- Web: tes unit dan satu alur e2e (tambah → ajukan → setujui oleh akun lain → tampil di kalender).
- Satu siklus ML nyata di dev selesai dan mencatat versi kalender.
- `cargo fmt`, `clippy`, tes Rust, lint, dan tes web lulus. Cek ruang disk sebelum build; jangan menjalankan beberapa build cargo bersamaan.
- Perbarui `PIPELINE-DATA-ML.md`, `SKEMA-DATABASE.md`, dan `kontrak-dan-rute.md`.

Laporan akhir: apa yang selesai, tabel perbandingan akurasi, apa yang tidak membaik, data yang masih `DRAF` dan perlu diverifikasi manusia, serta tiga prioritas berikutnya.

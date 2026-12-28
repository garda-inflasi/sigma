# Catatan perubahan skema, kontrak API, dan rute multimoda

Desember 2026. Skema EWS dijelaskan terpisah di [skema-ews.md](skema-ews.md).

## Migrasi

| Migrasi  | Isi                                                                                                                                    |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `000140` | Nilai enum `jenis_ews` (`DEVIASI_PREDIKSI`, `GANGGUAN_LOGISTIK`) dan `status_sumber` (`NONAKTIF`). Berjalan di luar transaksi.         |
| `000141` | Tabel `pelabuhan` dan `rute_penyeberangan` untuk sembilan lintas resmi Aceh. `kolom_estimasi` mendaftar angka yang bukan angka terbit. |
| `000142` | `jarak_antar_wilayah.sumber` menerima `VALHALLA` dan `MULTIMODA`.                                                                      |
| `000143` | Tabel `ml_forecast_series`: harga awal, model, dan galat per seri dalam satu siklus ML.                                                |
| `000144` | Kolom, indeks, dan trigger EWS yang kurang; `ews_riwayat` menjadi append-only.                                                         |
| `000145` | `sumber_data.sumber_crawl` dan `keterangan`, `crawl_runs.rincian`. `SRC-OWM` menjadi `NONAKTIF`.                                       |
| `000148` | CHECK `sumber` `inflasi_bulanan`, `andil_inflasi`, `neraca_pangan`, `ruang_fiskal` menerima `DINAS` dan `BPKA` (impor data resmi). Down menolak bila masih ada baris `DINAS`/`BPKA`. |
| `000149` | Tabel `indikator_makro` (satu angka per `(sumber, kunci, wilayah_kode, periode)`, ditulis crawler `BPS`/`BPS_TABLES`) dan `katalog_indikator` (nama, kategori, satuan, frekuensi, domain/var/turvar BPS, judul & URL tabel per kunci; 17 kunci WebAPI BPS di-seed). CHECK menolak NaN/±Inf dan URL yang memuat `/key/`. Hak baca/tulis untuk `garda_aplikasi`; ML membaca sebagai pemilik. Down menghapus kedua tabel; crawl berikutnya mengisinya lagi. |
| `000150` | Indeks `idx_ml_macro_indicators_cycle (cycle_id, domain, periode DESC)` pada `ml_macro_indicators`, yang kini diisi ML-worker per siklus (indikator makro BPS per domain, maks. 600 baris); dipakai blok makro siklus, penggantian saat siklus diulang, dan hapus berantai. Down menghapus indeksnya. |
| `000151` | `crawl_data_keys` (kunci dan hash tiap nilai yang sudah tersimpan, untuk anti-duplikat), `crawl_backfill_checkpoint` (potongan backfill yang selesai), `harga_rata_wilayah` (harga harian provinsi dan nasional tertimbang/HNT dari SP2KP), kolom `crawl_runs.jumlah_dilewati_duplikat`; jadwal SRC-SP2KP dan SRC-DJPK menjadi `0 8 * * 1-6`. **Crawler baru gagal tanpa migrasi ini.** Down menghapus ketiga tabel dan kolomnya; isinya dapat dibangun ulang dengan crawl. |
| `000153` | Perkiraan neraca pangan: `produksi_pangan_wilayah` (produksi BPS 2023 per kab/kota), `konsumsi_pangan_kunci`, dan view `v_neraca_perkiraan` (produksi dikurangi konsumsi rumah tangga, ton per bulan). Tidak menulis `neraca_wilayah`, jadi siklus ML tidak membacanya. Tahun baru cukup ditambah barisnya; view memakai tahun terbaru. |
| `000157` | Kolom `inflasi_bulanan.turunan` (y-on-y atau y-to-d dihitung dari IHK BPS karena BPS belum mengisi tabelnya; diganti angka resmi begitu terbit) dan tabel `prediksi_inflasi` (satu prediksi per wilayah, bulan, dan tanggal pembuatan). Down menghapus keduanya. |
| `000163` | Nilai `KONFLIK` pada `status_entri`: harga petugas lapangan yang berbeda dari petugas lain, tersimpan sampai pemiliknya menyelesaikannya. Tidak ikut KPI, dashboard, EWS, HNT, acuan, atau data latih, dan tidak bisa diproses validator. Down tidak menghapusnya (enum PostgreSQL tidak bisa dikurangi). |
| `000164` | Kolom `entri_harga.akurasi_m`, `sumber_lokasi`, `perangkat_id`, `versi_app` (nullable, ber-`CHECK`); indeks `(petugas_id, dicatat_pada DESC, id DESC)` menggantikan `idx_entri_harga_petugas_dicatat`; `mv_kpi_operasional` dan `kinerja_petugas` mengecualikan `KONFLIK`. **API baru gagal tanpa `000163` dan `000164`.** |
| `000165` | Kolom `refresh_tokens.perangkat_id`, `perangkat_nama`, `platform`, `versi_app`, `kota` (nullable); tabel `perangkat_push` (satu baris per pengguna dan perangkat, terikat sesi) dan trigger yang menghapusnya begitu sesi dicabut dari mana pun |
| `000166` | Tabel `notifikasi_perangkat` (antrean push per HP: status, percobaan, unik per peristiwa dan perangkat) dan indeks tenggat `tugas_lapangan`. Down menghapus keduanya; notifikasi yang belum terkirim hilang. **`worker` baru gagal tanpa migrasi ini, dan harus menyala sebelum `api`/`api-mobile` baru:** `worker` lama memindahkan peristiwa push yang tidak dikenalnya ke dead letter. |
| `000167` | Superadmin (`ADMIN_SISTEM`) boleh memublikasikan entri harga yang ia validasi sendiri. Bagian "penerbit bukan validator" dari CHECK `chk_entri_harga_pemisahan_penerbit` pindah ke trigger `trg_entri_harga_penerbit`, yang membaca peran penerbit; peran lain tetap ditolak. Penerbit bukan pencatat tetap berlaku bagi semua. Tanpa migrasi ini publikasi oleh superadmin atas validasinya sendiri dijawab 403. |

Jalankan migrasi sebelum `api` yang baru: daftar proyeksi membaca `ml_forecast_series`. Skrip deploy sudah
melakukannya. Di laptop, `api` tidak menjalankan migrasi sendiri, jadi pakai `make db/migrate`.

Pelari migrasi kini berhenti bila tabel `goose_db_version` tidak bisa dibaca. Sebelumnya kegagalan itu dianggap basis
data kosong, sehingga semua migrasi diulang dari awal.

## Kontrak yang diselaraskan

| Rute                                           | Perubahan                                                                                                                                                                                                                                                                                                                                                                             |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `GET /v1/harga`                                | Semua kolom yang dibaca web, saringan `status`, `wilayah`, `komoditas`, `dari`, `sampai`, `urut=skor`, dan `limit` sampai 1.000. Total ada di `X-Total-Count`.                                                                                                                                                                                                                        |
| `GET /v1/harga/tren`                           | Saringan `wilayah` dan `hari` (bawaan 45), urut waktu naik. Bila agregat harian kosong, dihitung langsung dari `entri_harga`.                                                                                                                                                                                                                                                         |
| `GET /v1/master/satuan`, `/pedagang`           | `jumlah_komoditas`; `pasar_id`, `pasar_nama`, `jumlah_entri`; saringan dan halaman.                                                                                                                                                                                                                                                                                                   |
| `GET /v1/sumber-data`, `/pipeline`             | Dihitung dari `crawl_runs`: kesegaran, baris baru, duplikat yang dilewati, tanggal data terakhir, dan lapisan Bronze, Silver, Gold.                                                                                                                                                                                                                                                   |
| `GET /v1/ml/freshness`                         | Satu baris per `(sumber, dataset)`. `run_terakhir` adalah run jadwal atau manual terbaru apa pun statusnya, `run_segar_terakhir` adalah run terbaru yang membawa data baru. `last_available_date` hanya diambil dari run `FRESH` atau `SKIPPED_DUPLICATE`, jadi run gagal, dilewati, atau duplikat yang lebih baru tidak mengosongkannya. `umur_hari` dihitung terhadap hari ini WIB. |
| `POST /v1/ml/crawler/run`, crawler `POST /run` | `force: true` menyimpan ulang data yang identik sebagai `FRESH`, bukan `SKIPPED_DUPLICATE`. Run seperti itu ditandai "dipaksa ulang" dan tidak memicu pelatihan ML. Di CLI: `crawler run-all --force` atau `crawler run --source X --force`.                                                                                                                                          |
| `POST /v1/ml/crawler/run`, crawler `POST /run` | Baru: `mode` (`harian` bawaan, atau `full_backfill`), `from`, `to` (YYYY-MM-DD). `full_backfill` wajib menyebut `sumber` dan khusus peran `ADMIN_SISTEM` (selain itu 403); permintaan yang ditolak crawler (422) diteruskan sebagai 400 dengan alasannya. Backfill berjalan terpisah dari crawl harian dan statusnya ada di `crawler.backfill` pada `GET /v1/ml/jobs`. |
| `GET /v1/harga/hnt` | Baru, izin `harga.lihat`. Perkembangan Harga Nasional Tertimbang. Saringan `komoditas`, `wilayah` (2 digit provinsi atau 4 digit kab/kota, bawaan 11), `hari` (1–366, bawaan 30), `sampai`. Per komoditas daftar `seri` berbentuk sama: `jenis` `HNT` (0000) dan `RATA_PROVINSI` dari SP2KP, `SURVEI` (rata-rata kab/kota per sumber `SRC-BI`/`SRC-BAPANAS`/`SRC-SP2KP`), `LAPANGAN` (`entri_harga` tervalidasi), `PROYEKSI` (siklus ML live terbaru, dengan `bawah`/`atas`), masing-masing `perubahan_pct` dan `titik`. `inflasi.bps` = 13 bulan terakhir; `inflasi.sinyal_harga` = rata-rata sederhana perubahan harga per jenis, bukan inflasi resmi. `fiskal` = rasio APBD DJPK terbaru. Baris DEMO tidak pernah ikut. |
| `GET /v1/crawler/datasets`                     | Baru, izin `sumber.lihat`. Run `crawl_runs` yang menyimpan Parquet (terbaru dulu, saringan `sumber`, `dataset`, `tahun`, `page`, `limit` ≤ 200, total di `X-Total-Count`; `tahun` = tahun data, bukan tahun crawl, dan mengurutkan menurut periode data) plus `grup` per `(sumber, dataset)` berisi run terbaru dan jumlah run, serta `cakupan` per tahun data (`tahun`, `jumlah_run`, `jumlah_baris`) bila `sumber` dan `dataset` diisi. Tiap run membawa `periode_dari`/`periode_sampai` (rentang potongan backfill dari `run_id`). Lokasi arsip hanya relatif (`raw/…/`), tanpa nama bucket. `status_label` menyebut `STALE_CARRIED_FORWARD` sebagai `BASI`.                     |
| `GET /v1/crawler/datasets/{run_id}/preview`    | Baru, izin `sumber.lihat`. Satu halaman isi Parquet Zone 1 run itu: `meta` (waktu tarik WIB, `crawl_date`, `last_available_date`, ukuran, `payload_sha256`, `sha256_cocok`), `columns`, `rows`, `raw_json.{manifest,baris}`, `halaman`. Saringan `q`, `kabupaten`, `komoditas`, `indikator`, `periode_dari`, `periode_sampai`; `limit` ≤ 200. Kunci objek selalu dari `crawl_runs.s3_prefix`; arsip di luar `raw/` bucket aktif dijawab 409, berkas > 32 MiB ditolak 409, berkas hilang 404. Isi `atribut_json` yang mengenali orang disamarkan. |
| `GET /v1/impor-data/ringkasan`                 | Baru, izin `sumber.kelola`. Satu entri per jenis (`inflasi`, `andil`, `neraca-pangan`, `neraca-wilayah`, `ruang-fiskal`): `jumlah_baris` non-DEMO, `jumlah_demo`, `periode_terbaru` (ruang fiskal: `per_tanggal`), `diimpor_terakhir` (selalu null untuk `neraca-wilayah`), `sumber`. Dipakai halaman web `/data/impor` "Impor data resmi". |
| `POST /v1/impor-data/{jenis}/validasi`         | Baru, izin `sumber.kelola`, tidak menulis. Badan `{ sumber, nama_berkas, baris: [{kolom: teks/angka}] }` (≤ 5.000 baris, ≤ 2 MiB). Jawaban `valid`, `galat` [{baris berkas (data pertama = 2), kolom, pesan}] ≤ 200, `pratinjau` ≤ 50 baris ternormalisasi, `akan_ditambah`, `akan_diperbarui` (termasuk baris DEMO yang tertimpa). Jenis tak dikenal 404; sumber tak sah untuk jenis (selalu termasuk `DEMO`) 400. |
| `POST /v1/impor-data/{jenis}`                  | Baru, izin `sumber.kelola`, wajib `Idempotency-Key`. Memvalidasi ulang (ada galat → 400 "N baris tidak valid; …"), lalu satu transaksi UPSERT per kunci alami yang menimpa baris DEMO berkunci sama, `diimpor_pada = now()`, dan satu entri audit `IMPOR_DATA` (jenis, sumber, nama berkas, jumlah baris, sha256 badan). Kunci yang sama dengan badan sama dalam 24 jam menjawab hasil pertama tanpa menulis; dengan badan lain 409. Kunci ruang fiskal: `(tahun, instrumen, per_tanggal)`. |
| `GET /v1/indikator`                            | Baru, izin `sumber.lihat`. Katalog indikator (`katalog_indikator` + isi `indikator_makro`): `id` `SUMBER:kunci`, nama, kategori, satuan, frekuensi, `tabel_sumber` {domain, var_id, turvar, judul, url}, `cakupan_wilayah`, `jumlah_observasi`, `periode_awal`/`periode_terakhir`, `nilai_terakhir` (wilayah 11 bila ada, perubahan `POIN` untuk satuan persen, selain itu `PERSEN`) dan `jadwal`. Saringan `sumber`, `kategori`, `status`, `q` (nama/kunci/indikator); `ringkasan` dihitung sebelum saringan `status`. Status tak dikenal 400. |
| `GET /v1/indikator/{id}`                       | Baru, izin `sumber.lihat`. Field daftar plus `deskripsi`, `seri` per wilayah (11, 0000, lalu kab/kota menurut kode) dan `riwayat_tarik` (10 run dataset terbaru). `id` tidak sah atau tidak dikenal 404. |
| `GET /v1/jadwal-data`                          | Baru, izin `sumber.lihat`. Satu baris per `(sumber, dataset)` di `crawl_runs` (tanpa `mlv2-shadow-seed`): nama, frekuensi, `jumlah_indikator`, `jadwal`. Dataset yang indikatornya sudah terbit memakai jadwal indikator paling mendesak; selain itu dinilai dari run-nya. `jadwal`: `status` (`GAGAL`, `KEDALUWARSA`, `JATUH_TEMPO`, `BELUM_ADA_DATA`, `MENUNGGU_SUMBER`, `VALID`, `TIDAK_AKTIF`), `wajib_tarik`, periode terakhir/berikutnya, perkiraan rilis, `berlaku_sampai`, `tarik_ulang_pada`, `jadwal_rilis`, `rekomendasi`, `sla_hari`. Urut: wajib tarik dulu, lalu status, lalu sumber dan dataset. Baru di SP2KP: `sp2kp_harga_pasar_aceh`, `sp2kp_harga_variant_aceh`, dan `sp2kp_tabulasi_harga_aceh`. Ketiganya arsip Zona 1 saja (terlihat di sini, `/v1/ml/freshness`, dan `/v1/crawler/datasets`): tidak ditulis ke `harga_eksternal`, tidak memicu pelatihan, dan `nilai` NULL berarti tidak ada laporan. |
| `GET /v1/dashboard/eksekutif/makro`            | Baru, izin `dashboard.eksekutif`. Indikator WebAPI BPS yang ada datanya per `kategori` (judul kelompok, urutan kontrak): nilai wilayah utama dan sebelumnya, perubahan, `pembanding` nasional (0000) pada periode sama, `tren` ≤ 24 titik, `per_wilayah` kab/kota terbaru, `jadwal`. Bila BPS tidak menerbitkan baris provinsi: PDRB = jumlah kab/kota pada periode lengkap (`agregat: JUMLAH_KABKOTA`), pertumbuhan ekonomi = y-on-y jumlah PDRB ADHK (`DIHITUNG_DARI_ADHK`), dibulatkan dua desimal, dengan `catatan`. Data makro sama di mode Prod dan Staging. |
| `GET /v1/inflasi` | Baru, izin `dashboard.eksekutif`. Inflasi bulanan dan tahunan sejak 2019 untuk Aceh, lima kota inflasi, dan Indonesia. Setiap laju membawa `metode` (`RESMI`, `RASIO_IHK`, `RANTAI_BULANAN`). `prediksi` berisi bulan yang belum dirilis BPS (rentang 80%, faktor harga, akurasi uji mundur); setelah rilis, prediksinya pindah ke `riwayat_prediksi` dengan `aktual`. `rilis` menyebut bulan terakhir, bulan berikutnya, dan perkiraan terbitnya. |
| `GET /v1/prediksi`                             | Harga kini, proyeksi, rentang, dan MAPE per komoditas di `kabupaten` (bawaan 1171). Per komoditas dipilih proyeksi dengan data terbaru antara model registri PRODUKSI dan siklus ML terbaru (`sumber` `MODEL`/`SIKLUS_ML`); model demo hanya dipakai bila tidak ada yang lain (`DEMO`). Baru per baris: `cutoff_data`, `tanggal_data_terakhir`, `umur_data_hari` (WIB), `data_basi` (> 7 hari), `model_terpilih`, `kartu_kendala`, `peringatan` (`DATA_BASI`, `DATA_DEMO`, …), `kabupaten_tersedia`. |
| `GET /v1/prediksi/{kode}`                      | Aturan pilihan yang sama. Baru: field daftar di atas plus `seri_crawler` [{tanggal, nilai, sumber}], `seri_lapangan` [{tanggal, nilai, n}] (dari `ml_forecast_series.seri_sumber`, atau `harga_eksternal` dan `entri_harga` tervalidasi 90 hari) dan `jalur_proyeksi` yang selalu mulai sesudah `cutoff_data`, nilai positif, dan `bawah ≤ nilai ≤ atas`. `kode`, `kabupaten` (4 digit), dan `horizon` (1–365) divalidasi; salah dijawab 400. Blok `ml.forecast.item` membawa field yang sama. |
| `GET /v1/prediksi/registri`                    | Baru: `asal_model` (`SIKLUS_ML`, `PELATIHAN`, `DEMO`), `label_sumber`, `cycle_id`, `cutoff_data`. Kandidat yang ditulis siklus ML tetap `sumber: MODEL` dan dapat dipromosikan. |
| `POST` `/refresh` dan `/evaluate` di `ml`      | Menjawab `{ proyeksi: n }` dan `{ dievaluasi: n }`.                                                                                                                                                                                                                                                                                                                                   |
| `GET /v1/siklus/aktif`                         | `alasan.pemicu[]` dan `ditekan[]`: `siklus` huruf kecil dan `rincian` selalu ada. Sebelumnya hanya salah saat siklus dibuka otomatis.                                                                                                                                                                                                                                                 |
| `GET /v1/spasial/wilayah`                      | `status` baru `tanpa_data` untuk wilayah tanpa neraca pasokan. Sebelumnya disebut `normal` dengan perubahan 0%.                                                                                                                                                                                                                                                                       |
| `GET /v1/spasial/neraca` | Bila neraca tersimpan kosong dan `periode` tidak diisi: perkiraan dengan `sumber` = `PERKIRAAN`, `delta_harga_pct` null, `produksi_ton`, `konsumsi_ton`, `tahun_produksi`, `tahun_konsumsi`. Komoditas: BRS-MED, BWM, CBR-RWT, KTG, TMT. Cabai merah tidak ada karena tabel produksi BPS tidak memuat cabai keriting. |
| `GET /v1/spasial/rute` | Ditambah usulan otomatis (`perkiraan` true, tidak disimpan) untuk komoditas yang hanya punya perkiraan neraca. |
| `POST /v1/spasial/optimasi-rute` | Memakai perkiraan bila neraca tersimpan kosong; `sumber_neraca` = `RESMI`, `PERKIRAAN`, atau `DEMO`. |
| `GET /v1/spasial/pemerataan-inflasi`          | Baru, izin `spasial.lihat`, saringan `komoditas` dan `periode` (YYYY-MM-DD). Rambatan inflasi pangan antar 23 kab/kota: `moran_global` (I, z, `p_kira`), per `wilayah` tekanan harga (proyeksi ML h=30 bila segar dan ada model terpilih, lalu harga aktual 30 hari, lalu `delta_harga_pct` neraca), `inflasi_mtm_pct` (BPS resmi bila ada, selain itu proksi harga pangan, lihat `metode_inflasi`), LISA (`z`, `lag_z`, `moran_i_lokal`), `kategori` (`EPICENTER`/`TERDAMPAK_RAMBATAN`/`PENYANGGA_SURPLUS`/`NETRAL`), `penyebab`, `tetangga` dari `v_ketetanggaan_wilayah`. `aliran` surplus → defisit tercepat (aliran biaya-minimum atas jam tempuh, kapasitas = surplus, ruas bergangguan diperlambat), `paket` per kab/kota × komoditas (`REDISTRIBUSI`, `COLD_STORAGE`, `OPERASI_PASAR`, `SUBSIDI_ONGKOS`, `MITIGASI`) dan `dampak` kab/kota → provinsi (porsi penduduk SP2020) → nasional (bps). Bobot IHK per komoditas masih ASUMSI dan disebut di `asumsi`. |
| `POST /v1/spasial/pemerataan-inflasi/simulasi` | Baru, izin `spasial.lihat`, tidak menulis apa pun. Badan `{ komoditas_kode?, periode?, efektivitas? (0–1), maks_jam_tempuh? (0–240), penyesuaian?: [{kabupaten_kode, komoditas_kode?, ton}] (≤ 50), gangguan_tambahan?: [kabupaten_kode] }`; jawaban sama dengan GET ditambah `skenario`. Penyesuaian tanpa komoditas (di baris atau badan), wilayah tak dikenal, atau angka di luar rentang dijawab 400. |
| `GET /v1/dashboard/eksekutif`                  | `wilayah` kini divalidasi (kode BPS 2 atau 4 digit, salah dijawab 400). Tambahan: `prioritas` (≤ 10 paket pemerataan paling mendesak; dengan `wilayah` 4 digit hanya kab/kota itu), `daerah` (23 kab/kota: inflasi, `andil_provinsi_pct`, neraca, pemicu, penyebab, `skor_risiko`, `kategori_spasial`, `metode` `BPS_RESMI`/`PROKSI_HARGA_PANGAN`), `dampak_agregat`, `pemerataan_ringkas` (5 aliran terbesar, total volume dan biaya, `neraca_tersedia`; bila `false`, `status_neraca` tidak diketahui, bukan seimbang), `perkiraan` (selama `neraca`/`fiskal` kosong: beras BPS terhadap konsumsi rumah tangga, dan rasio APBD DJPK; bukan neraca resmi). Blok lama tidak berubah. |
| `GET /v1/dashboard/operasional`                | Angka per hari, selisih, tren, saringan, dan cakupan wilayah pengguna.                                                                                                                                                                                                                                                                                                                |
| `GET /v1/dashboard/operasional/{kpi,pembanding-harga,produsen,logistik}` | Selama petugas dan gudang belum mencatat apa pun: `kpi` memakai harga resmi per hari terbit dan `nilai` null untuk yang belum ada; `pembanding-harga` membandingkan SP2KP dengan PIHPS (`jenis` = `ANTAR_SUMBER`); `produsen` memuat harga konsumen resmi (`konsumen_resmi`) dan produksi `PERKIRAAN`; `logistik.rute` memuat usulan otomatis `PERKIRAAN`. |
| `/v1/intervensi/**`                            | Izin per langkah, persetujuan bertingkat, posisi kartu, dan aksi massal.                                                                                                                                                                                                                                                                                                              |
| `/v1/lapangan/**`                              | Aksi massal tugas, kode etik, kinerja, serta data acuan dengan `versi` dan `ETag` untuk pemakaian luring.                                                                                                                                                                                                                                                                             |
| `GET /v1/harga/{id}` (web)                     | `foto_url` mengikuti lampiran entri. Laci detail validator menampilkan `catatan` petugas di samping tanda bentrok. |
| `POST /v1/lapangan/tugas` (web)                | Baru, izin `tugas.kelola`: satu tugas per petugas untuk satu pasar di cakupan pemanggil, semua atau tidak sama sekali. Permintaan yang sama dijawab 200 tanpa menambah tugas. |
| `PATCH /v1/lapangan/tugas/{id}` (web)          | Baru, izin `tugas.kelola`: hanya field yang dikirim. 409 bila tugas selesai, atau bila isinya selain judul dan tenggat diubah setelah ada harga. |
| `GET /v1/lapangan/tugas/penerima` (web)        | Baru, izin `tugas.kelola`: petugas yang boleh diberi tugas oleh pemanggil. `GET /v1/lapangan/tugas*` di web juga memuat `petugas_id`. |
| `POST /v1/lapangan/kode-etik/setuju` (web)     | Versi yang tidak aktif dijawab 404, juga bila dulu pernah disetujui (sebelumnya 200). |
| `POST /v1/lapangan/harga/{id}/foto` (web)      | Mengganti foto entri yang sudah divalidasi atau dipublikasi dijawab 409. Hanya pemilik entri yang boleh mengunggah. |
| `GET /v1/lapangan/harga/{id}/foto` (web)       | `?ukuran=thumb` (JPEG, sisi terpanjang 160 px) atau `asli` (bawaan, seperti sebelumnya); nilai lain 400. `ETag` per ukuran dan `If-None-Match` → 304. `Cache-Control: private, no-cache`: browser menyimpan foto, tetapi izin diperiksa setiap kali. |
| api-mobile                                     | Kontraknya di `openapi/mobile.json`, bukan di sini. `GET /v1/harga/{id}` di sana juga terbuka untuk `harga.input` (hanya entri sendiri); di web tetap `harga.lihat`. |
| `POST /v1/auth/change-password`, `/reset-password` (web) | Kata sandi baru yang sama dengan yang lama dijawab 400. |
| Konfirmasi kata sandi di profil (web)          | Lebih dari 5 kali salah dijawab 429 (ganti kata sandi, 2FA). |
| `POST /v1/auth/mfa/verify` (web)               | 409 bila 2FA sudah aktif. Kode yang mengaktifkan 2FA tidak bisa dipakai lagi untuk masuk. `mfa/setup` tercatat di audit. |
| `/v1/auth/passkey/**` (web)                    | Baru: masuk dengan sidik jari, wajah, atau PIN perangkat (WebAuthn). `GET status`, `POST masuk/mulai`, `POST masuk/selesai` publik; `GET /`, `DELETE /{id}`, `POST daftar/mulai` (kata sandi), `POST daftar/selesai` butuh sesi. `masuk/selesai` menjawab seperti login, tanpa langkah OTP. |
| `GET /v1/auth/sso/google/callback` (web)       | Google yang tidak terjangkau dijawab 503, bukan 401. |
| `/v1/kpi`, `/{kode}/riwayat`                   | Status capaian dan indikator yang dihitung dari data. Empat di antaranya dari harga resmi SP2KP dan siklus latih ML (`sumber_query` berawalan `resmi_`) dan langsung diisi 36 bulan ke belakang; indikator lain menunggu entri petugas, transaksi stok, atau intervensi.                                                                                                                                                                                                                                                                                                                         |
| `/v1/audit/**`                                 | Saringan tanggal dan jejak, perbandingan sebelum dan sesudah, ekspor CSV, serta status verifikasi rantai.                                                                                                                                                                                                                                                                             |
| `/v1/policy-brief/**`                          | Lihat di bawah.                                                                                                                                                                                                                                                                                                                                                                       |
| `/v1/cold-storage/**`                          | Saringan dan halaman lot, stok masuk, keluar, dan pindah, aksi massal, status fasilitas, serta risiko akibat suhu.                                                                                                                                                                                                                                                                    |

Mode data Prod (bawaan, header `X-Garda-Data-Env` tidak dikirim atau `prod`) tidak lagi membaca baris `sumber = 'DEMO'`
di ringkasan eksekutif (inflasi, neraca, ruang fiskal, pemerataan), `GET /v1/spasial/*` (wilayah, neraca, rute, kandidat
cold storage, pemerataan, optimasi), logistik dashboard operasional, dan detail cold storage. Bagian tanpa data resmi
menjadi kosong, bukan angka demo. Mode Staging tetap menampilkannya dengan label demo. Konteks wilayah siklus ML selalu
mengabaikan neraca DEMO. Inflasi resmi BPS WebAPI dari crawler kini ditulis ke `inflasi_bulanan` (`sumber = 'BPS'`,
provinsi `11` dan kota IHK `11xx`). Bila BPS sudah menerbitkan IHK dan mtm tetapi belum yoy atau ytd, keduanya dihitung
dari IHK dengan rumus BPS dan barisnya ditandai `turunan`.

Di web, daftar yang gagal dimuat kini tampil sebagai galat dengan tombol coba lagi. Sebelumnya tampil sebagai daftar
kosong, termasuk "Semua alert sudah ditangani" di feed peringatan dini.

### Policy brief

Setiap angka berasal dari basis data dan dikutip di lampiran beserta sumbernya. Narasi hanya boleh menyebut angka lewat
penanda fakta. Narasi yang memuat angka sendiri ditolak, lalu brief memakai templat dan mengatakannya di `catatan`. Tanpa
`ANTHROPIC_API_KEY`, brief selalu memakai templat. Brief yang sudah diajukan atau disetujui tidak bisa ditimpa, dan
penyusun tidak bisa menyetujui brief-nya sendiri.

### Versi aplikasi mobile

`GET /v1/app/version` di `api-mobile` menjawab `store_url: null` selama aplikasi belum ada di toko. Aplikasi mendukung Android 9.0 (API 28)
dan iOS 15.0 ke atas. `min_version` memblokir (426) dan hanya naik untuk perubahan yang merusak; `latest_version` hanya menawarkan.

## Kalender Aceh

Semua jawaban memakai amplop `{ code, data }`; galat `{ code, message, detail }`. Tanggal `YYYY-MM-DD`, waktu RFC 3339.
Izin: `kalender.lihat` untuk semua GET, `kalender.kelola` untuk menyusun dan mengajukan, `kalender.setujui` untuk memutuskan.

| Rute                                              | Izin    | Isi                                                                                   |
| ------------------------------------------------- | ------- | ------------------------------------------------------------------------------------- |
| `GET /v1/kalender`                                | lihat   | Daftar `Peristiwa`; kueri di bawah; total di header `X-Total-Count`                   |
| `POST /v1/kalender`                               | kelola  | Buat DRAF → `201 Peristiwa`                                                           |
| `GET /v1/kalender/{id}`                           | lihat   | `PeristiwaDetail`                                                                     |
| `PATCH /v1/kalender/{id}`                         | kelola  | Isian sebagian + `versi` → `Peristiwa`. DISETUJUI tidak ditimpa: jawabannya **revisi** DRAF baru |
| `DELETE /v1/kalender/{id}?versi=&alasan=`         | kelola  | `{ id, hasil: "DIHAPUS" \| "DIARSIPKAN" }`; yang pernah disetujui atau berasal dari referensi diarsipkan (alasan wajib) |
| `GET /v1/kalender/{id}/riwayat`                   | lihat   | `[{ waktu, aksi, aktor_nama, aktor_peran, sebelum, sesudah, alasan }]`, terbaru dulu  |
| `POST /v1/kalender/{id}/ajukan`                   | kelola  | `{ versi }` → `Peristiwa`                                                             |
| `POST /v1/kalender/{id}/setujui`                  | setujui | `{ versi, alasan? }` → `Peristiwa`; pengaju tidak boleh (403)                         |
| `POST /v1/kalender/{id}/tolak`                    | setujui | `{ versi, alasan }` → `Peristiwa`                                                     |
| `GET /v1/kalender/regulasi`                       | lihat   | `Regulasi[]` (`q`, `jenis`, `tahun`)                                                  |
| `POST /v1/kalender/regulasi`                      | kelola  | → `201 Regulasi`                                                                      |
| `PATCH`, `DELETE /v1/kalender/regulasi/{id}`      | kelola  | PATCH dengan `versi`; DELETE 409 bila masih dirujuk                                   |
| `GET /v1/kalender/bencana`                        | lihat   | `[Peristiwa & { fase: Fase[], gangguan_jalan: Gangguan[] }]`                          |
| `POST /v1/kalender/{id}/fase`                     | kelola  | `{ kabupaten: ["1106"], fase, mulai, selesai?, diketahui_pada, regulasi_id?, catatan? }` → `201 Fase[]` |
| `PATCH /v1/kalender/fase/{id}`                    | kelola  | `{ versi, selesai?, regulasi_id?, catatan? }` (menutup atau melengkapi) → `Fase`      |
| `DELETE /v1/kalender/fase/{id}?versi=`            | kelola  | `{ id, hasil: "DIHAPUS" }`; hanya bila bencananya belum pernah disetujui              |
| `POST /v1/kalender/fase/{id}/perpanjang`          | kelola  | `{ selesai, diketahui_pada, regulasi_id?, catatan? }` → `201 Fase` (baris baru)       |
| `POST /v1/kalender/salin-tahun`                   | kelola  | `{ dari_tahun, pratinjau }` → `{ tahun, pratinjau, dibuat: PeristiwaRingkas[], dilewati: [{ kode, nama, alasan }] }` |
| `POST /v1/kalender/impor`                         | kelola  | `{ nama_berkas, baris: [{…}], pratinjau }` → `{ jumlah_baris, valid, galat: [{ baris, kolom, pesan }], pratinjau: PeristiwaRingkas[], ditambah }`; `Idempotency-Key` wajib bila `pratinjau: false` |
| `GET /v1/kalender/ekspor`                         | lihat   | CSV, kueri sama dengan daftar                                                         |
| `GET /v1/kalender/kelengkapan?tahun=`             | lihat   | `Kelengkapan`                                                                         |
| `GET /v1/kalender/dampak?seri=&komoditas=`        | lihat   | `Dampak`                                                                              |

Kueri daftar: `tahun`, `dari`, `sampai` (peristiwa yang beririsan), `kategori` dan `status` (dipisah koma; tanpa `status`
= semua kecuali DIARSIPKAN), `kabupaten` (termasuk peristiwa sewilayah provinsi), `regulasi_id`, `q`, `page`, `limit`
(bawaan 100, maks 500). Urut `tanggal_mulai`.

```ts
type Kategori = "LIBUR_NASIONAL" | "CUTI_BERSAMA" | "LIBUR_DAERAH" | "KEAGAMAAN" | "TRADISI" | "PERINGATAN" | "EVENT" | "PANEN" | "BENCANA";
type StatusKalender = "DRAF" | "DIAJUKAN" | "DISETUJUI" | "DITOLAK" | "DIARSIPKAN";
interface Peristiwa {
  id: string; kode: string; seri_kode: string; nama: string; deskripsi: string; kategori: Kategori;
  hari_libur: boolean; tanggal_mulai: string; tanggal_selesai: string | null; tanggal_hijriah: string | null;
  kepastian: "PERKIRAAN" | "DITETAPKAN"; diketahui_pada: string; cakupan: "PROVINSI" | "KABUPATEN";
  kabupaten: { kode: string; nama: string }[]; komoditas: { kode: string; nama: string }[];
  regulasi: { id: string; jenis: string; nomor: string; tahun: number; tentang: string; url_sumber: string | null; status: string } | null;
  url_sumber: string | null; catatan: string; status: StatusKalender; versi: number;
  asal: "MANUAL" | "REFERENSI" | "SALIN_TAHUN" | "IMPOR"; menggantikan_id: string | null; revisi_terbuka_id: string | null;
  diajukan_oleh: { id: string; nama: string } | null; diajukan_pada: string | null;
  diputuskan_oleh: { id: string; nama: string } | null; diputuskan_pada: string | null; alasan: string | null;
  dibuat_pada: string; diperbarui_pada: string;
  bencana: { jenis: string; keparahan: "RINGAN" | "SEDANG" | "BERAT" | "SANGAT_BERAT"; dampak_pasokan: string; sumber_data: string } | null;
}
interface PeristiwaDetail extends Peristiwa {
  sebelumnya: Peristiwa | null; // baris yang digantikan revisi ini
  fase: Fase[]; gangguan_jalan: Gangguan[];
  siklus_ml: { jumlah: number; terakhir: { cycle_id: string; pada: string } | null };
}
interface Fase {
  id: string; bencana_id: string; kabupaten: { kode: string; nama: string };
  fase: "SIAGA" | "TANGGAP_DARURAT" | "TRANSISI_PEMULIHAN" | "REHAB_REKON" | "SELESAI";
  mulai: string; selesai: string | null; diketahui_pada: string; regulasi: Peristiwa["regulasi"];
  perpanjangan_dari: string | null; catatan: string; versi: number;
}
interface Gangguan { id: string; kode: string; judul: string; jenis: string; tingkat: string; kabupaten_kode: string | null; aktif: boolean; mulai: string; perkiraan_selesai: string | null }
interface Regulasi {
  id: string; jenis: "SKB_MENTERI" | "QANUN" | "PERGUB" | "KEPGUB" | "SE_GUBERNUR" | "PERBUP_PERWAL" | "KEPBUP_KEPWAL" | "LAINNYA";
  nomor: string; tahun: number; tentang: string; tanggal_penetapan: string | null; tanggal_berlaku: string | null;
  url_sumber: string | null; status: "BERLAKU" | "DIUBAH" | "DICABUT"; pengganti_id: string | null; catatan: string;
  versi: number; jumlah_peristiwa: number;
}
interface PeristiwaRingkas { kode: string; seri_kode: string; nama: string; kategori: Kategori; tanggal_mulai: string; tanggal_selesai: string | null; kepastian: string; hari_libur: boolean }
interface Kelengkapan {
  tahun: number; perlu_perhatian: boolean; // true mulai Oktober tahun sebelumnya bila belum lengkap
  belum_ada: { seri_kode: string; nama: string }[];
  perkiraan: PeristiwaRingkas[]; tanpa_dasar_hukum: PeristiwaRingkas[]; belum_disetujui: PeristiwaRingkas[];
  jumlah: { disetujui: number; libur_nasional: number; cuti_bersama: number };
}
interface Dampak {
  versi: number;
  siklus_terakhir: { cycle_id: string; pada: string; kalender_versi: number | null; kalender_hash: string | null; sumber: string | null; peringatan: string | null; komponen: Record<string, unknown> | null } | null;
  akurasi: { peristiwa: { mape: number; n: number } | null; biasa: { mape: number; n: number } | null } | null;
  seri: { seri_kode: string; nama: string; jumlah_kejadian: number }[]; // kejadian lampau yang punya data harga
  pergerakan: { seri_kode: string; komoditas_kode: string; komoditas_nama: string; jumlah_kejadian: number; cukup: boolean; // >= 3 kejadian
    titik: { hari: number; perubahan_pct: number }[] }[]; // hari -14..14 terhadap harga rata-rata provinsi pada H-14
}
```

Isian `POST`/`PATCH` peristiwa: `seri_kode`, `nama`, `deskripsi?`, `kategori`, `hari_libur`, `tanggal_mulai`, `tanggal_selesai`,
`tanggal_hijriah?`, `kepastian`, `diketahui_pada`, `cakupan`, `kabupaten?` (kode), `komoditas?` (kode), `regulasi_id?`,
`url_sumber?`, `catatan?`, `bencana?` (`jenis`, `keparahan`, `dampak_pasokan?`, `sumber_data?`). `null` mengosongkan kolom.
Kolom impor sama, dengan `kabupaten`/`komoditas` dipisah `;` dan regulasi sebagai `regulasi_jenis`, `regulasi_nomor`,
`regulasi_tahun`.

Kode galat khusus: `KALENDER_VERSI_BASI` (409, muat ulang), `KALENDER_DUPLIKAT` (409), `KALENDER_FASE_TUMPANG_TINDIH`
(409), `KALENDER_DIRUJUK` (409), `KALENDER_STATUS` (409, aksi tidak berlaku pada status ini), `KALENDER_PENGAJU` (403,
pengaju memutuskan usulannya sendiri), `KALENDER_REGULASI_WAJIB` (400).

## Rute multimoda

`GET /v1/spasial/jarak` mengembalikan `rute_utama`, dan bila ruasnya terganggu juga `rute_terdampak` serta
`rute_alternatif` dengan `alasan_dampak`, `delta_km`, dan `delta_menit`. Gangguan jalan yang aktif diteruskan ke mesin
rute sebagai poligon yang harus dihindari. Pasangan beda pulau dihitung sebagai jalan ke pelabuhan, tunggu, pelayaran,
bongkar muat, lalu jalan ke tujuan.

- **Mesin**: Valhalla 3.6.0, profil truk, peta OpenStreetMap Aceh. Jalan bila `COMPOSE_PROFILES=routing`. Memori terukur
  sekitar 290 MB, dibatasi 448 MB.
- **Ubin**: dibuat di laptop dengan `bash scripts/routing/build-tiles.sh`, lalu `data/routing/` disalin ke server dan
  dicek dengan `sha256sum -c SHA256SUMS`. Server tidak pernah membangun ubin.
- **Tanpa mesin**: jarak menjadi perkiraan garis lurus dan ditandai begitu di `status_mesin` serta di panel.
- **Kapal**: jarak dari Pergub Aceh 08/2020. Waktu tunggu 60 menit dan bongkar muat 60 menit adalah asumsi perencanaan.
  Jeda sampai jadwal kapal berikutnya dan tarif kapal tidak dihitung.

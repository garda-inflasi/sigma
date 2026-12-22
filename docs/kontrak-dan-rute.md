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
| `GET /v1/prediksi`                             | Harga kini, proyeksi, rentang, dan MAPE. Komoditas tanpa model produksi diisi dari siklus ML terbaru, dengan nama modelnya.                                                                                                                                                                                                                                                           |
| `POST` `/refresh` dan `/evaluate` di `ml`      | Menjawab `{ proyeksi: n }` dan `{ dievaluasi: n }`.                                                                                                                                                                                                                                                                                                                                   |
| `GET /v1/siklus/aktif`                         | `alasan.pemicu[]` dan `ditekan[]`: `siklus` huruf kecil dan `rincian` selalu ada. Sebelumnya hanya salah saat siklus dibuka otomatis.                                                                                                                                                                                                                                                 |
| `GET /v1/spasial/wilayah`                      | `status` baru `tanpa_data` untuk wilayah tanpa neraca pasokan. Sebelumnya disebut `normal` dengan perubahan 0%.                                                                                                                                                                                                                                                                       |
| `GET /v1/dashboard/operasional`                | Angka per hari, selisih, tren, saringan, dan cakupan wilayah pengguna.                                                                                                                                                                                                                                                                                                                |
| `/v1/intervensi/**`                            | Izin per langkah, persetujuan bertingkat, posisi kartu, dan aksi massal.                                                                                                                                                                                                                                                                                                              |
| `/v1/lapangan/**`                              | Aksi massal tugas, kode etik, kinerja, serta data acuan dengan `versi` dan `ETag` untuk pemakaian luring.                                                                                                                                                                                                                                                                             |
| `/v1/kpi`, `/{kode}/riwayat`                   | Status capaian dan sebelas indikator yang dihitung dari data.                                                                                                                                                                                                                                                                                                                         |
| `/v1/audit/**`                                 | Saringan tanggal dan jejak, perbandingan sebelum dan sesudah, ekspor CSV, serta status verifikasi rantai.                                                                                                                                                                                                                                                                             |
| `/v1/policy-brief/**`                          | Lihat di bawah.                                                                                                                                                                                                                                                                                                                                                                       |
| `/v1/cold-storage/**`                          | Saringan dan halaman lot, stok masuk, keluar, dan pindah, aksi massal, status fasilitas, serta risiko akibat suhu.                                                                                                                                                                                                                                                                    |

Di web, daftar yang gagal dimuat kini tampil sebagai galat dengan tombol coba lagi. Sebelumnya tampil sebagai daftar
kosong, termasuk "Semua alert sudah ditangani" di feed peringatan dini.

### Policy brief

Setiap angka berasal dari basis data dan dikutip di lampiran beserta sumbernya. Narasi hanya boleh menyebut angka lewat
penanda fakta. Narasi yang memuat angka sendiri ditolak, lalu brief memakai templat dan mengatakannya di `catatan`. Tanpa
`ANTHROPIC_API_KEY`, brief selalu memakai templat. Brief yang sudah diajukan atau disetujui tidak bisa ditimpa, dan
penyusun tidak bisa menyetujui brief-nya sendiri.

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

# 06 — Foto bukti

**Tahap:** 2 · **Endpoint:** 32, 33 · **Bergantung pada:** 02

## Layar dan alur

| Layar             | Aksi                          | Endpoint                            | Saat luring                            |
| ----------------- | ----------------------------- | ----------------------------------- | -------------------------------------- |
| Input, sheet Foto | Ambil atau unggah, kompres    | lokal                               | Bisa                                   |
| Antrean           | Unggah setelah harga diterima | `POST /v1/lapangan/harga/{id}/foto` | Masuk antrean; bisa "foto hanya Wi-Fi" |
| Riwayat           | Ulangi upload foto            | sama                                | Masuk antrean                          |
| Riwayat           | Thumbnail dan pratinjau       | `GET /v1/lapangan/harga/{id}/foto`  | Berkas lokal                           |

Harga dan foto terpisah: foto yang gagal tidak pernah mengirim ulang harga.

## Keadaan sekarang

- Hanya pemilik entri yang bisa mengunggah, dan foto sama tidak tersimpan dua kali (diperbaiki di branch ini).
- Server membaca body mentah; spesifikasi meminta multipart, field `foto`.
- Format diperiksa dari isi berkas (JPEG, PNG, WebP), maksimal 5 MB, unduhan memakai `nosniff`.
- Tidak ada thumbnail, dan belum ada pustaka gambar di workspace.
- **Unggah foto mengisi `entri_harga.foto_url`, dan trigger versi mencatatnya sebagai versi baru.** Tanpa perbaikan, `PATCH` dengan
  `If-Match` (task 07) selalu gagal setelah foto terunggah.

## Kontrak

| Endpoint                         | Izin                                            | Balasan                                                                                                                       |
| -------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `POST /lapangan/harga/{id}/foto` | `harga.input`, pemilik                          | multipart `foto`; `Idempotency-Key: <local_id>:foto` → `{foto_url, foto_thumb_url, ukuran_byte, mime}`; 201 baru, 200 ulangan |
| `GET /lapangan/harga/{id}/foto`  | pemilik, atau `harga.validasi` dalam cakupannya | Biner; `Cache-Control: private, max-age=86400`, `ETag`, `nosniff`                                                             |

`GET …/foto?ukuran=thumb` mengembalikan thumbnail 160 px, jadi tidak perlu rute baru. `foto_url` dan `foto_thumb_url` adalah path API yang
membutuhkan token, bukan tautan penyimpanan. Galat: 413 `FOTO_TERLALU_BESAR`, 415 `FOTO_FORMAT`, 422 `FOTO_RUSAK`.

## Task

- [x] Port `PenyimpananFoto` di context `lapangan`, adapter di `object-store` (S3/R2 dan lokal). Enum `PhotoStorage` di `http-api`
      dihapus.
- [x] Use case `UnggahFoto` tiga fase: periksa pemilik → simpan objek di luar transaksi → catat lampiran dalam transaksi. Objek
      yang batal tercatat dihapus.
- [x] Batas 5 MB ditegakkan saat membaca multipart, bukan setelah seluruh body masuk memori. Hanya satu field `foto`.
- [x] Lampiran tidak lagi menulis `entri_harga.foto_url`. `foto_url` di balasan web diturunkan dari lampiran terbaru, sehingga web tidak
      berubah.
- [x] Thumbnail 160 px JPEG dibuat saat unggah. Batasi dimensi sebelum decode, batasi decode bersamaan, dan jalankan di luar thread
      async: foto 12 MP memakan sekitar 36 MB, sedangkan batas kontainer 256 MB.
- [x] Pilih pustaka gambar dengan fitur JPEG, PNG, WebP saja; periksa `cargo deny`.
- [x] Metadata EXIF, termasuk koordinat, tidak ikut ke thumbnail. Foto asli disimpan apa adanya sebagai bukti.
- [x] Foto lama tanpa thumbnail: dibuat saat pertama diminta.
- [x] Entri yang sudah `DIVALIDASI` atau `DIPUBLIKASI` menerima foto pertama yang menyusul, tetapi tidak menerima penggantian (409
      `ENTRI_TERKUNCI`).
- [x] `ada_foto` dan `foto_thumb_url` di Riwayat (task 02) diisi.
- [x] Web yang mengirim multipart ditolak 415 oleh `api` sekarang. Catat, dan perbaiki hanya bila `/lapangan` web dibuka lagi.

## Kriteria terima

| ID  | Perilaku                                                                        |
| --- | ------------------------------------------------------------------------------- |
| P1  | JPEG, PNG, dan WebP asli diterima; SVG atau teks berekstensi `.jpg` ditolak 415 |
| P2  | Lebih dari 5 MB: 413, tanpa berkas tersisa di penyimpanan                       |
| P3  | Foto yang sama dikirim dua kali: satu lampiran, ulangan 200                     |
| P4  | Entri milik orang lain: 404, sebelum apa pun ditulis ke penyimpanan             |
| P5  | Unggah foto tidak menaikkan `versi` entri                                       |
| P6  | Penyimpanan mati: 503, harga tetap tersimpan, unggahan bisa diulang             |
| P7  | Gambar kecil berdimensi raksasa ditolak 422 tanpa lonjakan memori               |
| P8  | Validator di luar cakupan wilayahnya tidak bisa mengunduh foto                  |
| P9  | Balasan foto di web tidak berubah                                               |

## Catatan

Foto disimpan di folder `lapangan/` (`S3_PREFIX_LAPANGAN`). Kode menolak folder di luar itu, untuk simpan, ambil, maupun hapus.

`api` (web) tetap menerima isi berkas mentah dan menjawab 415 untuk multipart; formulir web di `/lapangan` mengirim multipart, jadi
unggahannya belum bisa dipakai. Halaman itu sedang ditutup. Perbaiki bila dibuka lagi.

## Retensi

Foto tidak pernah dihapus otomatis (keputusan 26 Des 2026). Bila kelak perlu, `FOTO_RETENSI_HARI` di `worker` (minimal 30) menghapus
foto yang lebih tua dari itu sekali sehari dari S3, dengan audit `FOTO_RETENSI`. Harga dan riwayatnya tetap; fotonya tidak bisa
dikembalikan. Foto harga yang belum diputuskan (`DIAJUKAN`, `KONFLIK`) tidak ikut dihapus. Selama mati di produksi, `worker`
mencatat satu `WARN` saat mulai.

# 03 — Tugas lapangan

**Tahap:** 2 · **Endpoint:** 25, 26, 27 · **Bergantung pada:** 02 · **Keputusan:** D8, P3

## Layar dan alur

| Layar                | Aksi                            | Endpoint                       | Saat luring            |
| -------------------- | ------------------------------- | ------------------------------ | ---------------------- |
| Sinkron awal, Tugas  | Unduh, tarik untuk memuat ulang | `GET /v1/lapangan/tugas/saya`  | Cache dan toast luring |
| Tugas                | Filter status                   | lokal                          | Bisa                   |
| Detail tugas (sheet) | Checklist komoditas             | `GET /v1/lapangan/tugas/{id}`  | Cache                  |
| Detail tugas (sheet) | Tandai tugas selesai            | `POST /v1/lapangan/tugas/bulk` | Masuk antrean          |

## Keadaan sekarang

- Sebelum P3 dibangun, tidak ada kode yang membuat tugas selain seed demo dan tes. Tabel tugas di dev kosong.
- Daftar tidak memakai ETag dan tidak menerima `status`.
- `TERLAMBAT` dihitung saat dibaca dari tenggat, jadi isi daftar bisa berubah tanpa ada baris yang berubah.
- Detail tidak memuat satuan dan `harga_id` per komoditas.
- Aksi massal memakai `{ids, action}` dan hanya mengembalikan jumlah.

## Kontrak

| Endpoint                                          | Izin                                      | Balasan                                                                                                                    |
| ------------------------------------------------- | ----------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `GET /lapangan/tugas/saya?status=BELUM,TERLAMBAT` | `tugas.lihat_sendiri` atau `tugas.kelola` | `id`, `kode`, `judul`, `pasar {id, nama}`, `tipe_pencatatan`, `tenggat`, `status`, `jumlah_selesai`, `target`; `ETag`, 304 |
| `GET /lapangan/tugas/{id}`                        | sama                                      | Ditambah `rincian_komoditas[{komoditas_id, nama, satuan, terisi, harga_id, status_harga}]`                                 |
| `POST /lapangan/tugas/bulk`                       | sama                                      | `{tugas_ids[], status: "SELESAI"}` → `{diperbarui[], dilewati[{id, code}]}`                                                |

`/tugas/saya` di mobile hanya berisi tugas pemanggil, sesuai namanya. Koordinator di web tetap melihat tugas dalam cakupannya.

## Task

- [x] Context `lapangan`: domain status tugas (termasuk terlambat menurut `Clock`), use case `TugasSaya`, `DetailTugas`,
      `SelesaikanTugas`.
- [x] ETag dihitung dari isi balasan, sehingga perubahan ke `TERLAMBAT` ikut mengubahnya. 304 tidak memuat body.
- [x] `harga_id` pada checklist: entri terbaru milik tugas untuk komoditas itu; `terisi` benar juga untuk `KONFLIK`.
- [x] Entri yang ditolak: `terisi` tetap benar tetapi `status_harga: DITOLAK`, sehingga aplikasi bisa meminta pencatatan ulang.
- [x] Tandai selesai hanya bila jumlahnya terpenuhi; alasan yang dilewati: `BELUM_LENGKAP`, `TIDAK_DITEMUKAN`, `SUDAH_SELESAI`.
- [x] Maksimal 500 tugas per permintaan, seperti sekarang. Ulangan menjawab tanpa menulis audit kedua.
- [x] Aksi `unduh_data_acuan` tidak dibawa ke mobile; web tetap punya.
- [x] Handler web memakai use case yang sama; fungsi `lapangan_tugas*` di `postgres-primary` dihapus.

**P3, disetujui 26 Des 2026** — di `api` web. `api-mobile` menjawab 404 atau 405 untuk ketiga rute ini, jadi kontraknya tetap 45
endpoint

- [x] `POST /v1/lapangan/tugas` dan `PATCH /v1/lapangan/tugas/{id}` dengan izin `tugas.kelola`: judul, pasar, petugas, komoditas, tipe,
      tenggat. Pasar dan petugas harus berada dalam cakupan pembuat; penerima harus punya `harga.input`.
- [x] Pembuatan massal untuk satu pasar dan beberapa petugas, dengan audit. Maksimal 100 petugas; semua atau tidak sama sekali.
      Permintaan yang sama dua kali menjawab 200 tanpa tugas, notifikasi, atau audit kedua.
- [x] Layar koordinator di web: `/data/tugas` (izin `tugas.kelola`) berisi daftar, buat untuk beberapa petugas, dan ubah. Bentuknya
      usulan pertama dan belum ditinjau koordinator.
- [x] Peristiwa `TUGAS_BARU` (satu per petugas) ditulis dalam transaksi yang sama untuk task 14.

## Kriteria terima

| ID  | Perilaku                                                                                           |
| --- | -------------------------------------------------------------------------------------------------- |
| T1  | Daftar hanya memuat tugas pemanggil; tugas orang lain di detail dijawab 404                        |
| T2  | `If-None-Match` yang cocok: 304; setelah tenggat lewat atau entri masuk: 200 dengan ETag baru      |
| T3  | Filter menerima beberapa status; nilai asing 400                                                   |
| T4  | Checklist menunjukkan harga yang baru dikirim, termasuk yang `KONFLIK`                             |
| T5  | Tugas belum lengkap dilewati dengan alasan, dan yang lengkap di permintaan yang sama tetap selesai |
| T6  | Mengirim aksi yang sama dua kali tidak menambah audit                                              |
| T7  | Koordinator kabupaten lain tidak bisa membuat tugas di luar cakupannya          |

## Aturan P3

- Koordinator hanya memakai pasar dan petugas di kabupatennya. Pasar di luar cakupan: 403. Petugas yang tidak aktif, tanpa
  `harga.input`, atau di luar cakupan: 400 dengan satu pesan yang sama, supaya akun di kabupaten lain tidak terungkap. Tugas di
  luar cakupan: 404.
- `PATCH` memakai field yang dikirim saja; field yang tidak dikenal ditolak. Tugas yang sudah punya harga hanya bisa diganti judul
  dan tenggatnya, dan tugas selesai tidak bisa diubah: 409.
- Tugas yang dipindah mengirim `TUGAS_BARU` ke petugas baru. Notifikasi petugas lama yang belum terkirim dibatalkan.
- `GET /v1/lapangan/tugas/penerima` berisi petugas yang boleh diberi tugas oleh pemanggil.
- Audit: `TUGAS_BUAT` dan `TUGAS_UBAH`.

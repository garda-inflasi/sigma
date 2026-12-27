# 07 — Penyelesaian konflik harga

**Tahap:** 2 · **Endpoint:** 39, 40 (baru) · **Bergantung pada:** 02; `If-Match` andal setelah 06 · **Keputusan:** D2, D4, P4

## Layar dan alur

| Layar       | Aksi                                     | Endpoint                               | Saat luring   |
| ----------- | ---------------------------------------- | -------------------------------------- | ------------- |
| Konflik 409 | Kirim dengan catatan                     | `POST /v1/lapangan/harga/{id}/catatan` | Masuk antrean |
| Konflik 409 | Ubah harga saya                          | `PATCH /v1/lapangan/harga/{id}`        | Masuk antrean |
| Input       | Simpan ulang komoditas yang sudah terisi | `PATCH`                                | Masuk antrean |

```mermaid
stateDiagram-v2
  [*] --> DIAJUKAN: tidak bentrok
  [*] --> KONFLIK: bentrok
  KONFLIK --> DIAJUKAN: catatan
  KONFLIK --> DIAJUKAN: ubah harga
  DIAJUKAN --> DIAJUKAN: ubah harga
  DIAJUKAN --> DRAF: dikembalikan validator
  DRAF --> DIAJUKAN: ubah harga (P4)
  DIAJUKAN --> DIVALIDASI
  DIAJUKAN --> DITOLAK
  DIVALIDASI --> DIPUBLIKASI
```

## Keadaan sekarang

- Tidak ada rute untuk mengubah harga atau catatan setelah entri tersimpan.
- Trigger `trg_entri_harga_versi` otomatis mencatat setiap perubahan sebagai versi baru.
- Kolom `catatan` sudah ada.

## Kontrak

**`PATCH /v1/lapangan/harga/{id}`** · `harga.input`, pemilik · `If-Match: "<versi>"` wajib · body `{harga, alasan}`, `alasan` 3–500
karakter

- 200: entri terbaru dengan `versi` baru dan status `DIAJUKAN`.
- 409 `ENTRI_TERKUNCI` bila sudah divalidasi, dipublikasi, atau ditolak; 409 `VERSI_BERUBAH` dengan versi terkini bila `If-Match` tidak
  cocok; 400 bila `If-Match` tidak ada.

**`POST /v1/lapangan/harga/{id}/catatan`** · `harga.input`, pemilik · `Idempotency-Key` · body `{catatan}`, 1–500 karakter

- 200: entri `DIAJUKAN` dengan catatan. 409 `BUKAN_KONFLIK` bila statusnya lain.

## Task

- [x] Transisi di domain `harga` sebagai fungsi murni yang mengembalikan hasil bertipe.
- [x] Use case `UbahHarga`: kunci baris entri, periksa pemilik, status, dan versi, lalu tulis harga dan status dalam satu `UPDATE`
      supaya hanya lahir satu versi.
- [x] Setelah harga diubah, hitung ulang deviasi, skor, dan tanda bentrok. Bila masih berbeda dari petugas lain, entri tetap
      `DIAJUKAN` dengan tanda `bentrok` untuk validator, bukan kembali `KONFLIK`; kalau tidak, petugas bisa terjebak berulang.
- [x] Perubahan membersihkan jejak validator sebelumnya pada entri `DRAF`, dan `alasan` masuk riwayat status.
- [x] Use case `CatatanKonflik`: ulangan dengan catatan yang sama menjawab 200; catatan berbeda sesudah selesai 409.
- [x] Teks catatan dan alasan memakai pembersihan yang sama dengan web (tanpa markup dan karakter kontrol).
- [x] Pelaku diteruskan ke trigger versi (`garda.aktor_id`), dan audit `HARGA_UBAH` serta `HARGA_CATATAN` memuat nilai sebelum dan sesudah.
- [x] Antrean validator web menampilkan catatan dan tanda bentrok. Periksa apakah layar sekarang sudah menampilkannya; bila belum,
      tambahkan.
- [x] Ulangan `POST /lapangan/harga` dengan kunci lama setelah harga diubah tetap 200 dan tidak mengembalikan harga lama.

## Kriteria terima

| ID  | Perilaku                                                                    |
| --- | --------------------------------------------------------------------------- |
| C1  | Catatan mengubah `KONFLIK` menjadi `DIAJUKAN` dan terlihat oleh validator   |
| C2  | Ubah harga menambah tepat satu versi; versi lama tetap terbaca              |
| C3  | `If-Match` lama: 409 dan tidak ada yang berubah                             |
| C4  | Petugas mengubah tepat saat validator memvalidasi: hanya satu yang berhasil |
| C5  | Entri milik orang lain: 404 untuk kedua rute, juga bagi koordinator         |
| C6  | Entri `DIVALIDASI`, `DIPUBLIKASI`, `DITOLAK`: 409                           |
| C7  | Harga di luar 1–100.000.000: 400 dengan nama field                          |
| C8  | Aksi dari antrean yang terkirim dua kali tidak membuat dua versi            |

## Catatan

C8 untuk `PATCH`: kiriman kedua memakai `If-Match` lama. Bila harga dan alasannya sudah sama dengan versi terkini milik petugas,
jawab 200 dengan entri terkini, bukan 409.

# 02 — Kirim harga dan daftar Riwayat

**Tahap:** 1, irisan pertama · **Endpoint:** 31, 34 · **Bergantung pada:** 01 · **Keputusan:** D2, D3, D8, D9, P1

Setelah file ini selesai, **berhenti untuk ditinjau**. Bentuknya menjadi contoh file 03–14.

## Layar dan alur

| Layar   | Aksi                              | Endpoint                  | Saat luring          |
| ------- | --------------------------------- | ------------------------- | -------------------- |
| Input   | Kirim harga / Simpan ke perangkat | `POST /v1/lapangan/harga` | Masuk antrean        |
| Riwayat | Tab Semua dan Di server           | `GET /v1/harga/saya`      | Data lokal dan cache |

```mermaid
sequenceDiagram
  participant A as Aplikasi
  participant M as api-mobile
  participant D as PostgreSQL
  A->>M: POST harga (Idempotency-Key = local_id)
  M->>D: cari kunci milik petugas
  alt kunci sudah ada, isi sama
    M-->>A: 200, entri yang sama
  else kunci sudah ada, isi beda
    M-->>A: 422 KUNCI_DIPAKAI_ULANG
  else baru
    M->>D: kunci pasar+komoditas+tipe, periksa bentrok, simpan, tautkan tugas, audit
    alt tidak bentrok
      M-->>A: 201 DIAJUKAN
    else bentrok
      M-->>A: 409 HARGA_KONFLIK + harga_id, entri tersimpan sebagai KONFLIK
    end
  end
```

## Keadaan sekarang

| Spesifikasi                                          | Kode                                                      |
| ---------------------------------------------------- | --------------------------------------------------------- |
| Entri bentrok tersimpan `KONFLIK`                    | Tidak disimpan; status itu tidak ada di `status_entri`    |
| `tipe` `ECERAN`/`GROSIR`/`PRODUSEN`                  | Enum `PRODUSEN`/`KONSUMEN`                                |
| `akurasi_m`, `sumber_lokasi`, `ada_foto`             | Tidak ada                                                 |
| `tugas_id` dari klien                                | Tugas dicari sendiri dari petugas, pasar, tipe, komoditas |
| Balasan `dalam_geofence`, `jarak_m`                  | Dihitung, tidak dikirim                                   |
| Bentrok dua kiriman bersamaan                        | Bisa sama-sama lolos                                      |
| `Idempotency-Key` wajib                              | Opsional                                                  |
| Riwayat memakai kursor, `local_id`, `foto_thumb_url` | Nomor halaman; keduanya tidak ada                         |

## Kontrak

**`POST /v1/lapangan/harga`** · izin `harga.input` · header `Idempotency-Key` wajib, UUID, sama dengan `local_id`

| Field                        | Aturan                                                                                          |
| ---------------------------- | ----------------------------------------------------------------------------------------------- |
| `local_id`                   | UUID, wajib                                                                                     |
| `tugas_id`                   | Opsional. Bila diisi harus tugas milik petugas, belum selesai, dan cocok pasar, tipe, komoditas |
| `pasar_id`, `komoditas_id`   | Wajib, kode yang ada dan aktif                                                                  |
| `tipe`                       | `ECERAN` atau `PRODUSEN` (P1)                                                                   |
| `harga`                      | Bilangan bulat 1 sampai 100.000.000                                                             |
| `dicatat_pada`               | RFC 3339 beroffset, paling jauh 5 menit di masa depan                                           |
| `lat`, `lng`                 | Berdua atau tidak sama sekali; di wilayah Aceh                                                  |
| `akurasi_m`, `sumber_lokasi` | Wajib bila ada koordinat; `gps`, `jaringan`, `simulasi`                                         |
| `ada_foto`                   | Boolean; menandai foto akan menyusul                                                            |

- 201 dan 200: `{ id, local_id, status, versi, dalam_geofence, jarak_m, diterima_pada }`. Ulangan diberi header
  `Idempotent-Replayed: true`.
- 409 `HARGA_KONFLIK`: `harga_id`, `versi`, `pembanding {harga, dicatat_pada}`, `median_7_hari`, `selisih_persen`. Nama petugas lain
  tidak dikirim. `selisih_persen` = (harga saya − pembanding) ÷ pembanding × 100, satu desimal.
- 422: `KODE_ETIK_BELUM`, `TUGAS_TIDAK_COCOK`, `ACUAN_TIDAK_AKTIF`, `WAKTU_MASA_DEPAN`, `KOORDINAT_DI_LUAR_ACEH`,
  `TIPE_BELUM_DIDUKUNG`, `KUNCI_DIPAKAI_ULANG`.

**`GET /v1/harga/saya`** · izin `harga.input` · `cursor`, `limit` (bawaan 20, maks 100), `status`, `tanggal` (WIB)

Item: `id`, `local_id`, `komoditas {id, nama}`, `pasar {id, nama}`, `tipe`, `harga`, `status`, `versi`, `dicatat_pada`, `lat`, `lng`,
`dalam_geofence`, `ada_foto`, `foto_thumb_url`, `alasan_penolakan`.

## Task

**Migrasi**, bernomor setelah `000162`

- [x] Tambah nilai `KONFLIK` ke `status_entri` di file migrasi sendiri. PostgreSQL menolak nilai enum baru dipakai di transaksi yang
      menambahkannya. Nilai enum tidak bisa dihapus, jadi Down hanya mencatat hal itu.
- [x] Kolom `entri_harga`: `akurasi_m`, `sumber_lokasi`, `perangkat_id`, `versi_app`, masing-masing nullable dengan `CHECK` bernama.
- [x] Indeks untuk Riwayat: `(petugas_id, dicatat_pada DESC, id DESC)`.

**Domain dan use case**

- [x] `HargaRupiah`, `Lokasi`, `SumberLokasi`, `TipeHarga`, dan keputusan bentrok sebagai fungsi murni. Pindahkan `validasi.rs` dan
      `transisi.rs` ke `domain/` tanpa mengubah rumusnya.
- [x] Transisi `KONFLIK → DIAJUKAN`. Validator tidak bisa memvalidasi, menolak, atau memublikasi entri `KONFLIK`.
- [x] `KirimHarga` menerima kebijakan pemanggil: mobile menyimpan konflik dan mewajibkan kode etik; web tetap menjawab 409 tanpa
      menyimpan dan menghormati `pertahankan`. Aturan hitungnya satu.
- [x] `HargaSaya` sebagai port query dengan kursor `(dicatat_pada, id)`.
- [x] Kunci bentrok: advisory lock transaksi per pasar, komoditas, tipe. Urutan kunci: bentrok, tugas, audit; tulis di dokumentasi
      modul.
- [x] Entri `DRAF`, `DITOLAK`, dan `KONFLIK` tidak menjadi pembanding.
- [x] Ulangan membandingkan isi dengan **versi 1** entri, karena harga bisa berubah kemudian. Ulangan untuk entri yang masih
      `KONFLIK` menjawab 409 yang sama.
- [x] Entri `KONFLIK` tetap ditautkan ke tugas dan menghitung kemajuannya.
- [x] `sumber_lokasi: simulasi` menambah tanda di `flag_validasi` untuk validator; kiriman tidak ditolak.

**Dampak ke bagian lain**

- [x] Daftar status di `http-api/src/harga.rs` dan label di web mengenal `KONFLIK` ("Perlu dicek"), supaya validator tidak melihat
      badge kosong.
- [x] Periksa semua kueri `entri_harga` di `postgres-primary` dan `crates/ml`: `KONFLIK` tidak boleh ikut dashboard, KPI, HNT, EWS,
      acuan, atau data latih.
- [x] `POST /v1/harga` dan `POST /v1/lapangan/harga` di web memanggil use case yang sama; `create_harga_tx` dihapus.

## Kriteria terima

| ID  | Perilaku                                                                                                                                       |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| H1  | Kiriman valid: 201 `DIAJUKAN`; entri, riwayat status, tautan tugas, dan audit tersimpan bersama atau tidak sama sekali                         |
| H2  | Kunci sama dikirim 3 kali, juga bersamaan: satu entri, ID sama                                                                                 |
| H3  | Kunci sama dengan isi berbeda: 422, entri pertama tidak berubah                                                                                |
| H4  | Tanpa `Idempotency-Key` atau berbeda dari `local_id`: 400                                                                                      |
| H5  | Bentrok: 409 dengan `harga_id`, dan entri terbaca sebagai `KONFLIK` di Riwayat                                                                 |
| H6  | Dua petugas mengirim harga berbeda bersamaan: satu `DIAJUKAN`, satu `KONFLIK`                                                                  |
| H7  | Jeda tepat 3 jam bentrok; lebih dari itu tidak. Harga sama tidak bentrok                                                                       |
| H8  | Kode etik belum disetujui: 422 dan tidak ada yang tersimpan                                                                                    |
| H9  | Di luar geofence tetap 201 dengan `dalam_geofence: false` dan jarak                                                                            |
| H10 | `tugas_id` milik orang lain: 422, tanpa membocorkan bahwa tugas itu ada                                                                        |
| H11 | Riwayat hanya memuat milik pemanggil, juga untuk peran bercakupan provinsi; kursor tidak melewatkan atau mengulang entri saat ada kiriman baru |
| H12 | Validator tidak bisa memproses entri `KONFLIK`                                                                                                 |
| H13 | Tes web untuk kedua fungsi lulus tanpa diubah                                                                                                  |
| H14 | Basis data mati: 503                                                                                                                           |

## Catatan

- `foto_thumb_url` bernilai `null` sampai task 06 selesai; `KODE_ETIK_BELUM` diperiksa di sini, layarnya di task 05.
- Contoh `selisih_persen` di spesifikasi (10,5) tidak cocok dengan angka di body contohnya, jadi rumusnya ditetapkan di atas.

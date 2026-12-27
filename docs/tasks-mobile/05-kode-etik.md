# 05 — Kode etik

**Tahap:** 2 · **Endpoint:** 29, 30 · **Bergantung pada:** 02 · **Keputusan:** D3

## Layar dan alur

| Layar                | Aksi                            | Endpoint                             | Saat luring   |
| -------------------- | ------------------------------- | ------------------------------------ | ------------- |
| Sinkron awal, Profil | Baca kode etik                  | `GET /v1/lapangan/kode-etik`         | Cache         |
| Input                | Gerbang sebelum kiriman pertama | `POST /v1/lapangan/kode-etik/setuju` | Masuk antrean |

Persetujuan dan harga bisa sama-sama menunggu di antrean. Persetujuan harus dikirim lebih dulu; bila tidak, setiap harga dijawab
422 `KODE_ETIK_BELUM`.

## Keadaan sekarang

- Kedua rute ada; persetujuan sudah idempoten per pengguna dan versi, serta diaudit.
- Isi berupa satu teks dengan baris bernomor `1. Judul: penjelasan`; spesifikasi meminta `poin[]`.
- Belum ada ETag. Persetujuan tidak pernah diperiksa saat harga dikirim.

## Kontrak

| Endpoint                          | Izin                                                      | Balasan                                                                                 |
| --------------------------------- | --------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| `GET /lapangan/kode-etik`         | `harga.input`, `tugas.lihat_sendiri`, atau `tugas.kelola` | `versi`, `judul`, `poin[{judul, isi}]`, `disetujui_pada` (null bila belum); `ETag`, 304 |
| `POST /lapangan/kode-etik/setuju` | sama                                                      | `{versi}` → `{versi, disetujui_pada}`                                                   |

Versi yang tidak aktif: 422 `KODE_ETIK_VERSI_LAMA` dengan `details.versi_aktif`.

## Task

- [x] Use case `KodeEtikAktif` dan `SetujuiKodeEtik` di context `lapangan`.
- [x] Pemecahan teks menjadi `poin` sebagai fungsi murni. Baris yang tidak bernomor menjadi poin tanpa judul, supaya tidak ada isi
      yang hilang. Tabel tidak perlu diubah.
- [x] ETag per pengguna, karena `disetujui_pada` ikut di dalamnya.
- [x] Pemeriksaan di `KirimHarga` memakai versi aktif saat server menerima, bukan saat harga dicatat.
- [x] `Idempotency-Key` diterima dan divalidasi; ulangan mengembalikan waktu persetujuan pertama.
- [x] Tulis di OpenAPI bahwa klien mengirim persetujuan sebelum harga, dan mengulang harga yang ditolak `KODE_ETIK_BELUM` setelah
      persetujuan berhasil. Ini pengecualian dari aturan "4xx tidak diulang otomatis".

## Kriteria terima

| ID  | Perilaku                                                                                  |
| --- | ----------------------------------------------------------------------------------------- |
| E1  | Sebelum setuju, harga ditolak 422; sesudahnya kiriman dengan kunci yang sama diterima 201 |
| E2  | Setuju dua kali: satu baris, satu audit, waktu tetap                                      |
| E3  | Versi baru diaktifkan: petugas harus setuju lagi sebelum harga berikutnya diterima        |
| E4  | Menyetujui versi lama: 422 beserta versi aktif                                            |
| E5  | Semua lima poin versi `v1.0` muncul utuh                                                  |
| E6  | Tidak ada kode etik aktif: `GET` 404, dan harga tetap diterima                            |
| E7  | Persetujuan satu petugas tidak berlaku untuk petugas lain                                 |

## Catatan

Mengaktifkan versi baru menghentikan kiriman semua petugas sampai mereka setuju. Lakukan bersama push `KODE_ETIK_BARU` (task 14).

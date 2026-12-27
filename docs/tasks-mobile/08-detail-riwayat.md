# 08 — Detail kiriman dan perjalanan data

**Tahap:** 2 · **Endpoint:** 35, 36, 37, 38 · **Bergantung pada:** 02, 06

## Layar dan alur

| Layar                 | Aksi                              | Endpoint                     | Saat luring |
| --------------------- | --------------------------------- | ---------------------------- | ----------- |
| Riwayat, sheet detail | Harga, lokasi, foto, alasan tolak | `GET /v1/harga/{id}`         | Data lokal  |
| Riwayat, sheet detail | Perjalanan data                   | `GET /v1/harga/{id}/riwayat` | Cache       |
| Riwayat, sheet detail | Versi harga                       | `GET /v1/harga/{id}/versi`   | Cache       |
| Riwayat, sheet detail | Asal data                         | `GET /v1/harga/{id}/lineage` | Cache       |

Alur harga ditolak: petugas membuka detail, membaca alasan, lalu mencatat ulang sebagai entri baru.

## Keadaan sekarang

- `GET /v1/harga/{id}` **sudah ada**, tetapi butuh `harga.lihat`. Petugas (`OPS_MAHASISWA`) hanya punya `harga.input`, jadi selalu
  dijawab 403. Yang kurang adalah akses untuk pemilik, bukan rutenya.
- Riwayat, versi, dan lineage sudah menerima `harga.input` dan membatasi ke entri dalam cakupan.
- Bentuk balasannya lebih rinci daripada spesifikasi; lineage memuat jejak audit beserta nama dan peran pelaku.

## Kontrak

Semua: izin `harga.input` atau `harga.lihat`. Tanpa `harga.lihat`, hanya entri milik sendiri; selain itu 404.

| Endpoint              | Balasan                                                                                                                                         |
| --------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `/harga/{id}`         | Item Riwayat ditambah `satuan`, `akurasi_m`, `sumber_lokasi`, `jarak_m`, `catatan`, `alasan_penolakan`, `foto_url`, `pembanding` bila `KONFLIK` |
| `/harga/{id}/riwayat` | `[{status, waktu, oleh, alasan}]`, terlama dulu                                                                                                 |
| `/harga/{id}/versi`   | `[{versi, harga, status, aksi, diubah_pada}]`                                                                                                   |
| `/harga/{id}/lineage` | `local_id`, `idempotency_key`, `perangkat`, `versi_app`, `dicatat_pada`, `diterima_pada`, `tugas_id`                                            |

`oleh` berisi label peran ("Validator"), bukan nama orang, bila pemanggil tidak punya `harga.lihat`.

## Task

- [x] Port query di context `harga` dengan satu aturan cakupan untuk keempatnya.
- [x] Izin `GET /v1/harga/{id}` diperluas **di mobile saja**. Kebijakan web tetap `harga.lihat`. Tes kesamaan kebijakan
      (`apps/api-mobile/tests/rute.rs`) mencatat perbedaan ini secara eksplisit.
- [x] `pembanding` dihitung dari entri pembanding saat dibaca; tanpa nama petugas lain.
- [x] Lineage mobile diambil dari kolom entri (task 02), tanpa jejak audit. Web tetap memakai bentuk lengkapnya.
- [x] Entri lama tanpa data perangkat menjawab `null`, bukan galat.

## Kriteria terima

| ID  | Perilaku                                                                                                   |
| --- | ---------------------------------------------------------------------------------------------------------- |
| R1  | Petugas membuka detail kirimannya sendiri: 200; kiriman orang lain: 404 di keempat rute                    |
| R2  | Entri ditolak memuat alasannya                                                                             |
| R3  | Perjalanan data lengkap dan berurutan untuk entri yang konflik, diselesaikan, divalidasi, lalu dipublikasi |
| R4  | Nama validator dan petugas lain tidak muncul bagi petugas                                                  |
| R5  | Koordinator tetap terbatas pada kabupatennya                                                               |
| R6  | Di API web, `GET /v1/harga/{id}` tanpa `harga.lihat` tetap 403                                             |

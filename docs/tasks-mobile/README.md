# Tasks `api-mobile` untuk Garda Lapangan

Task untuk 45 endpoint yang dipakai aplikasi Garda Lapangan, dibagi per fitur mengikuti alur layarnya. Aplikasi Flutter, SDK
Rust, dan PRD desain tidak termasuk.

**Acuan:** spesifikasi endpoint Garda Lapangan (26 Des 2026), [prd-api-mobile.md](../prd-api-mobile.md),
[arch/api-mobile.md](../arch/api-mobile.md), [arch/api-mobile-sketsa.md](../arch/api-mobile-sketsa.md).

## 1. Urutan dan daftar file

| Tahap | File                                    | Fitur                                                           | Endpoint (nomor spesifikasi) | Bergantung pada |
| ----- | --------------------------------------- | --------------------------------------------------------------- | ---------------------------- | --------------- |
| 0     | [00](00-fondasi-arsitektur.md)          | Guard, `pg-app`, SQL dicek saat kompilasi, perintah pemeriksaan | —                            | —               |
| 0     | [01](01-kontrak-http-dan-versi-app.md)  | Amplop, galat, header, 426, OpenAPI, versi app                  | 43                           | 00              |
| 1     | [02](02-kirim-harga-dan-riwayat.md)     | Kirim harga, konflik tersimpan, daftar Riwayat                  | 31, 34                       | 01              |
| —     | **Berhenti untuk ditinjau**             | Hasil 02 menjadi contoh semua file berikutnya                   |                              |                 |
| 2     | [03](03-tugas-lapangan.md)              | Tugas dan checklist                                             | 25, 26, 27                   | 02              |
| 2     | [04](04-acuan-dan-geofence.md)          | Data acuan luring, median, geofence                             | 28                           | 02              |
| 2     | [05](05-kode-etik.md)                   | Kode etik dan gerbang kiriman pertama                           | 29, 30                       | 02              |
| 2     | [06](06-foto-bukti.md)                  | Unggah, unduh, thumbnail                                        | 32, 33                       | 02              |
| 2     | [07](07-konflik-harga.md)               | Kirim dengan catatan, ubah harga saya                           | 39, 40                       | 02              |
| 2     | [08](08-detail-riwayat.md)              | Detail kiriman dan perjalanan data                              | 35, 36, 37, 38               | 02, 06          |
| 2     | [09](09-sinkronisasi.md)                | Kirim antrean sekaligus, cek setelah crash                      | 41, 42                       | 02, 05          |
| 3     | [10](10-masuk-dan-sesi.md)              | Login, Google, aktivasi, refresh, keluar                        | 1–11                         | 01              |
| 3     | [11](11-profil-dan-2fa.md)              | Profil, kata sandi, 2FA                                         | 12–18                        | 10              |
| 3     | [12](12-perangkat-dan-riwayat-login.md) | Perangkat, riwayat login, aktivitas                             | 19–23                        | 10              |
| 3     | [13](13-kinerja.md)                     | Kartu kinerja                                                   | 24                           | 03              |
| 4     | [14](14-notifikasi-push.md)             | Token perangkat dan pengirim push                               | 44, 45                       | 03, 10          |
| 5     | [15](15-uji-dan-rilis.md)               | Uji ujung ke ujung, beban, staging, rilis                       | semua                        | semua           |

Dalam satu tahap, file yang ketergantungannya sudah selesai boleh dikerjakan dalam urutan apa pun. Jangan menjalankan beberapa
build Rust penuh sekaligus; itu pernah memenuhi disk dan mematikan Docker.

## 2. Alur aplikasi ke file

```mermaid
flowchart LR
  A["Splash<br/>01, 10"] --> B["Masuk, 2FA<br/>10, 11"]
  B --> C["Sinkron awal<br/>03, 04, 05"]
  C --> D["Tugas<br/>03"] --> E["Input: harga, lokasi, foto<br/>02, 04, 05, 06"]
  E --> F["Pusat sinkronisasi<br/>09"]
  F --> G["Riwayat, detail<br/>02, 08"]
  F --> H["Konflik<br/>07"] --> G
  C --> P["Profil, keamanan<br/>11, 12, 13"]
  N["Notifikasi<br/>14"] -.-> D
  N -.-> G
```

## 3. Hal yang berbeda antar-dokumen

Spesifikasi, PRD, dan kode tidak selalu sama. Task ini memakai pilihan berikut.

**Mengikuti spesifikasi, menggantikan PRD**

| #   | Pilihan                                                                      | Menggantikan                                                           |
| --- | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| D1  | Sukses `{data, meta}`, galat `{error: {code, message, details, request_id}}` | PRD §7 dan K1 (tanpa amplop, problem+json). Hanya di mobile; web tetap |
| D2  | Bentrok menjawab 409 **dan menyimpan** entri berstatus `KONFLIK`             | PRD H4 dan H5 (`pertahankan: true`)                                    |
| D3  | Harga ditolak 422 `KODE_ETIK_BELUM` sebelum kode etik disetujui              | Menjawab K6                                                            |
| D4  | Petugas dapat mengubah harganya lewat `PATCH`                                | Menjawab sebagian K5, lihat P4                                         |
| D5  | Lima jenis push dari spesifikasi                                             | Menjawab K8                                                            |

**Mengikuti kode dan arsitektur yang sudah disetujui, berbeda dari spesifikasi**

| #   | Pilihan                                                                                                                     | Alasan                                                                                                 |
| --- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| D6  | Refresh token lama masih menjawab pengganti yang sama **selama penggantinya belum dipakai**; sesudah itu dianggap pencurian | Spesifikasi mematikannya seketika. Di sinyal lemah, satu balasan yang hilang akan mengeluarkan petugas |
| D7  | Google memakai `id_token` dari SDK di ponsel: `/auth/sso/google/mobile/mulai` dan `/auth/sso/google/mobile`                 | `authorize` dan `callback` di spesifikasi adalah alur web dan dijawab 404 di mobile. Lihat P2          |
| D8  | ID berupa string apa adanya: ID entri dan tugas `"42"`, pasar dan komoditas memakai `kode` yang ada                         | `hrg_8812`, `pny`, dan `cbm` di spesifikasi dianggap contoh. Klien tidak boleh mengurai isi ID         |
| D9  | Idempotensi dijaga data itu sendiri dan berlaku selamanya, bukan simpanan balasan 72 jam                                    | `UNIQUE (petugas_id, idempotency_key)` sudah ada dan lebih kuat                                        |

"Ada" di spesifikasi berarti rutenya ada, bukan bentuk balasannya sama. Selisih tiap endpoint ditulis di filenya.

## 4. Keputusan yang masih diperlukan

Bila belum dijawab saat filenya dikerjakan, kolom "Bawaan" yang dipakai. P3 sudah disetujui.

| #   | Pertanyaan                                                                                                                                                   | Bawaan                                                                                                           | File |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- | ---- |
| P1  | Tipe `GROSIR` tidak ada di basis data (hanya `PRODUSEN` dan `KONSUMEN`), sedangkan dashboard, KPI, dan ML memakai dua tipe itu. Tetap dibutuhkan di rilis 1? | Tidak. `ECERAN` = `KONSUMEN`; `GROSIR` ditolak 422 `TIPE_BELUM_DIDUKUNG`                                         | 02   |
| P2  | Setuju D7 untuk masuk dengan Google?                                                                                                                         | Ya, sudah dibangun dan diuji dengan kunci tiruan                                                                 | 10   |
| P3  | Tidak ada cara membuat tugas lapangan. Boleh menambah endpoint di `api` web untuk koordinator?                                                               | **Disetujui dan dibangun 26 Des 2026** (aturannya di 03) | 03   |
| P4  | Entri yang dikembalikan validator (`DRAF`) boleh diubah lewat `PATCH`? Spesifikasi hanya menyebut `DIAJUKAN` dan `KONFLIK`                                   | Ya; tanpa ini entri itu tidak bisa diperbaiki                                                                    | 07   |
| P5  | Median 7 hari per pasar sering kurang sampel                                                                                                                 | Pakai median kabupaten dan tandai cakupannya                                                                     | 04   |
| P6  | Push `HARGA_KONFLIK` dikirim ke siapa?                                                                                                                       | Pemilik entri yang berstatus `KONFLIK`                                                                           | 14   |

OS minimum aplikasi: **Android 9.0 (API 28)** dan **iOS 15.0**. `min_version` hanya dinaikkan untuk perubahan yang merusak; versi minor
cukup ditawarkan. Rinciannya di [01](01-kontrak-http-dan-versi-app.md).

## 5. Yang tidak dikerjakan di sini

Spesifikasi mencakup petugas lapangan. Fitur lain di PRD §5 (EWS, dashboard, prediksi, intervensi, brief, cold storage, peta,
kalender, master, sumber data) tetap dilayani seperti sekarang lewat handler `http-api`, dan belum dipecah menjadi task. Karena
itu pengecualian R4 `http-mobile → http-api` belum bisa dihapus di akhir tahap 5.

## 6. Pola satu fitur

Berlaku untuk 02–14; file fitur hanya menulis isi khususnya.

1. **Pagar.** Pastikan perilaku web yang tersentuh punya tes. Tambahkan yang kurang sebelum mengubah kode.
2. **Domain** di `crates/contexts/<nama>/src/domain/`: value object dan keputusan murni, tanpa I/O.
3. **Port dan use case** di `application/`: command berisi input mentah, `UnitOfWork` untuk tulis, `Queries` untuk baca.
4. **SQL** di `crates/pg-app/src/repos/<nama>.rs` dengan `query!`. Tidak ada I/O jaringan di dalam transaksi.
5. **Web** memanggil use case yang sama dengan balasan lama; SQL lama di `postgres-primary` dihapus di perubahan yang sama.
6. **Mobile** di `crates/adapters/http-mobile/src/<nama>/` (`dto.rs`, `errors.rs`, handler), lalu rute itu tidak lagi diambil
   dari `http-api`.
7. **Perakitan** di `apps/api-mobile/src/wiring.rs` dan padanannya di `apps/api`.
8. **Kontrak**: hasilkan ulang `openapi/mobile.json`.

## 7. Syarat selesai

- Setiap kriteria terima punya tes yang namanya menyebut perilakunya.
- Rute baru diuji: tanpa token 401, tanpa izin 403, milik orang lain 404, token web ditolak.
- Tulis, riwayat status, dan audit tersimpan dalam satu transaksi.
- `make mobile/periksa` (task 00) lulus dan tes API web lulus tanpa diubah.
- Laporan berisi berkas yang berubah, hasil nyata perintah, asumsi, dan sisanya.
- Kotak di file task dicentang dan status di bawah diperbarui.

## 8. Status

Semuanya ada di `feat/api-mobile`, sudah di-commit lokal, belum di-push. Staging sudah memakainya sejak 2026-12-27; dev belum. Migrasi `000162` sampai `000166` harus
jalan lebih dulu, lalu `worker`, baru `api` dan `api-mobile`; langkahnya di [15](15-uji-dan-rilis.md#pemasangan-di-staging).

Yang tersisa: aturan tantangan Cloudflare untuk `api-mobile.gardainflasi.id`, uji dari ponsel nyata, dan pengiriman push sungguhan (butuh proyek Firebase).

| File | Status             | File | Status  |
| ---- | ------------------ | ---- | ------- |
| 00   | Selesai            | 08   | Selesai |
| 01   | Selesai            | 09   | Selesai |
| 02   | Selesai            | 10   | Selesai |
| 03   | Selesai            | 11   | Selesai |
| 04   | Selesai            | 12   | Selesai |
| 05   | Selesai            | 13   | Selesai |
| 06   | Selesai            | 14   | Selesai |
| 07   | Selesai            | 15   | Terpasang di staging; menunggu uji ponsel |

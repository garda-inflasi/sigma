# Tasks aplikasi Garda Lapangan

Pekerjaan untuk [PRD aplikasi Flutter + SDK Rust](../prd-garda-lapangan-flutter.md), dibagi per fitur. Sisi server ada di
[tasks-mobile](../tasks-mobile/README.md).

## 1. Urutan

| Tahap | File | Isi | Bergantung pada |
| ----- | ---- | --- | --------------- |
| 0 | [00](00-kontrak-galat-server.md) | Daftar galat di server | — |
| 0 | [01](01-pembuktian.md) | Pembuktian di perangkat nyata | 00 |
| — | **Berhenti untuk ditinjau** | Hasil ukur menentukan lanjut atau tidak | |
| 1 | [02](02-fondasi-sdk.md) | Fondasi SDK Rust | 01 |
| 1 | [03](03-fondasi-app.md) | Fondasi Flutter, splash, versi | 02 |
| 1 | [03b](03b-desain-dan-komponen.md) | Token, gerak, pustaka komponen, golden | 03 |
| 1 | [04](04-masuk-dan-sesi.md) | Masuk, 2FA, sesi | 03b |
| 2 | [05](05-acuan-dan-kode-etik.md) | Acuan, geofence, kode etik | 04 |
| 2 | [06](06-catat-harga.md) | Input, lokasi, foto, simpan lokal | 05 |
| 2 | [07](07-antrean-dan-sinkronisasi.md) | Antrean dan sinkronisasi | 06 |
| 2 | [08](08-tugas.md) | Tugas, dan alur kembali setelah simpan | 07 |
| — | **Berhenti untuk ditinjau** | Alur utama utuh, dibandingkan dengan desain; menjadi contoh fitur lain | |
| 3 | [09](09-konflik.md) | Konflik | 07, 00 |
| 3 | [10](10-riwayat-dan-kinerja.md) | Riwayat dan kinerja | 07 |
| 4 | [11](11-profil-keamanan-perangkat.md) | Profil, 2FA, perangkat, kunci aplikasi | 04 |
| 4 | [12](12-push-tautan-dan-google.md) | Push, tautan, Google | 08–11 |
| 5 | [13](13-keamanan-dan-rilis.md) | Pengerasan, uji lapangan, rilis | semua |

09, 10, dan 11 tidak saling bergantung. 08 ada di tahap 2 karena alur desain dimulai dan berakhir di sheet Detail tugas.

## 2. Keputusan

K1–K8 di PRD §22 disetujui 27 Des 2026 sesuai usulan. Yang masih terbuka:

| #   | Yang ditunggu | Menghalangi |
| --- | ------------- | ----------- |
| K9  | Nama dan ID paket | 12, dan unggahan pertama ke toko. Yang lain memakai `id.gardainflasi.lapangan` |
| KD1, KD26 | Syarat sandi; desain layar kewajiban, splash, aktivasi | 04 |
| KD27 | Tombol "Catat ulang" | 10 |
| KD2, KD3, KD7, KD9, KD10 | Kunci aplikasi, kode cadangan, papan klip, pindah HP | 11 |
| —   | Ponsel Android kelas bawah dan iPhone, akun Apple Developer | 01 (B1–B3 dan B8 di iPhone) |
| —   | Firebase, kunci APNs, klien OAuth Google | 12 |
| —   | SMTP di staging | Uji email di 04 dan 12 |
| —   | Kebijakan privasi, akun Play Console | 13 |

Konflik desain (KD) dijelaskan di PRD §23. Selama belum dijawab, kolom Usulan yang dikerjakan.

## 3. Acuan desain

Hasil akhir aplikasi harus seperti [`Garda Lapangan — Mobile App.html`](<../mobile-design/Garda Lapangan — Mobile App.html>). Buka di peramban; papan terakhir adalah
prototipe yang bisa dipakai. Urutan yang berlaku bila berbeda: aturan bisnis dan KD di PRD, lalu prototipe, lalu layar statis.

| PRD | Layar | Layar statis di `mobile-design/` | State di [acuan/](acuan/) | Task |
| --- | ----- | -------------------------------- | ------------------------- | ---- |
| §7.1 | Masuk | 01 | `01-masuk-galat` | 04 |
| §7.2 | Verifikasi 2 langkah | — | `02-verifikasi` | 04 |
| §7.3 | Tugas | 02 | `03-tugas-offline` | 08 |
| §7.4 | Sheet Detail tugas | 03 | `04-detail-tugas` | 08 |
| §7.5 | Input | 04 (tata letak lama, **jangan diikuti**) | `05-input-kosong`, `-terisi`, `-keypad-ciut` | 06 |
| §7.6 | Sheet Lokasi | — | `06-lokasi` | 06 |
| §7.7 | Sheet Foto bukti | — | `07-foto`, `07-foto-siap` | 06 |
| §7.8 | Sheet Pilih komoditas | — | `08-komoditas` | 06 |
| §7.9 | Sheet kode etik | — | `09-kode-etik` | 05 |
| §7.10 | Sinkronisasi | 05 | `10-sinkronisasi`, `10-sinkron-berjalan`, `10-sinkron-selesai` | 07 |
| §7.11 | Riwayat | 06 (tanpa thumbnail, jangan diikuti) | `11-riwayat` | 10 |
| §7.12 | Sheet Detail kiriman | — | `12-kiriman-ditolak`, `12-kiriman-foto-gagal` | 10 |
| §7.13 | Perlu dicek | 07 | `13-perlu-dicek` | 09 |
| §7.14 | Profil | 08 | `14-profil` | 10, 11 |
| §7.15 | Sub-halaman Profil | 08a–08h | `15c-2fa`, `15c-2fa-nonaktifkan` | 05, 11 |
| §7.16 | Sheet Keluar | 08i | `16-keluar` | 07 |

Gambar acuan diambil dari prototipe pada 390×844, skala 2. Isinya data contoh.

**"Sama dengan desain" berarti**, untuk setiap layar pada 390×844 dengan data contoh yang sama:

1. Golden Flutter ditaruh berdampingan dengan gambar acuan dan dilampirkan di laporan task.
2. Urutan elemen, copy, warna, huruf, ikon, dan radius sama; letak dan ukuran berselisih paling banyak 2 px. Perbedaan perataan huruf antarmesin gambar tidak dihitung.
3. Gerak dibandingkan dengan prototipe lewat rekaman layar, menurut PRD §9.
4. Setiap perbedaan lain punya nomor KD atau tanda Usulan di PRD. Yang tidak punya adalah cacat.

Yang ada di prototipe tetapi sengaja **tidak** dibangun: panel "Mode demo", titik GPS contoh, koordinat pusat pasar saat GPS gagal, dan teks "(data contoh)".

## 4. Pola satu fitur

1. **Domain** di `garda-sdk/src/domain/`: tipe dan keputusan murni, beserta tesnya.
2. **Port dan use case** di `application/`. Satu use case satu tipe dengan `execute`; tes memakai port tiruan.
3. **Adapter** di `garda-sdk-adapters`, bila butuh permintaan atau tabel baru.
4. **FFI** di `garda-sdk-ffi`: satu fungsi per kasus pakai, tipe tampilan milik SDK.
5. **Repository** di `lib/data/repositories/`, lalu **view model** dan **view** di `lib/ui/<fitur>/`. Nama mengikuti PRD §14.2.
6. **Tes**: view model dengan repository tiruan, widget untuk semua state di PRD §7, golden, dan kontrak terhadap kontainer `api-mobile`.

**Penamaan.** Aturan lengkap dan padanan istilah kontrak ada di PRD §14.2. Tiap task punya bagian "Berkas dan nama"; pakai nama itu.

- `mobile/` hanya berisi `app` dan `sdk`. Percobaan dikerjakan di luar repo.
- Letak berkas di tabel: use case di `application/usecases/`, domain di `domain/`, repository di `lib/data/repositories/`, service di `lib/data/services/`.
- Kode berbahasa Inggris. Teks untuk petugas berbahasa Indonesia. Nama dari kontrak hanya di `contract/` dan JSON.
- Rute mengikuti PRD §14.5, token desain PRD §4, dan keadaan antrean PRD §14.9.

## 5. Syarat selesai

- Nama berkas, tipe, dan variabel sesuai PRD §14.2 dan tabel di task.
- Setiap kriteria terima punya tes yang namanya menyebut perilakunya. Yang hanya bisa diuji di ponsel punya catatan perangkat, versi OS,
  dan hasilnya.
- Layar lolos ukuran "sama dengan desain" di §3. Tidak ada warna, ukuran, atau durasi yang ditulis langsung di widget.
- `make app/check` lulus. `make mobile/periksa` juga, bila server disentuh.
- Tidak ada rahasia, token, atau data petugas di log, tes, dan tangkapan layar.
- Laporan berisi berkas yang berubah, hasil nyata perintah, asumsi, dan sisanya.
- Kotak di file task dicentang dan status di bawah diperbarui.

## 6. Cakupan endpoint

44 dari 45 endpoint dipakai layar. `POST /v1/lapangan/harga` tidak, karena satu harga pun dikirim lewat `sync/batch`
([07](07-antrean-dan-sinkronisasi.md)).

## 7. Status

| File | Status, 27 Des 2026 |
| ---- | ------------------- |
| 00 | Selesai, belum di-deploy |
| 01 | Sebagian: B5, B7, ukuran Android (B8), dan penjajaran (B9) lulus. Uji di ponsel fisik belum. **Menunggu tinjauan** |
| 02 | Selesai. `make app/check` lulus; bukti D1–D6 ada di filenya |
| 03 | Selesai. Yang belum: Keystore terhapus di ponsel fisik |
| 03b | Selesai kecuali V4 (ponsel terendah) dan V7 (persetujuan galeri) |
| 04 | Selesai. Yang belum: mematikan aplikasi dan pratinjau layar di ponsel fisik |
| 05 | Selesai |
| 06 | Kode selesai. Yang belum, di ponsel fisik: H1, H2, H5 (Android dan kamera), H6, dan H10 |
| 07 | Kode selesai. Dua task terbuka: tugas latar dan pengingat 12 jam belum dibuktikan di ponsel |
| 08 | Selesai; alur utama lulus di simulator iOS. **Menunggu tinjauan di ponsel** |
| 09 | Selesai |
| 10 | Selesai |
| 11 | Kode selesai. Dua task terbuka (papan klip, tiga kali gagal) dan P1–P12 menunggu ponsel |
| 12 | Kode selesai, diuji dengan tiruan. Menunggu K9, Firebase, APNs, klien Google, dan isian tautan di server |
| 13 | Belum dimulai. **Menunggu persetujuan** |

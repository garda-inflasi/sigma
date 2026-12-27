# 06 — Catat harga

**Tahap:** 2 · **Fitur:** F5 · **Bergantung pada:** 05 · **Desain:** PRD §7.5–§7.8, §11 · **Server:** [02](../tasks-mobile/02-kirim-harga-dan-riwayat.md), [06](../tasks-mobile/06-foto-bukti.md)

**Gambar:** [05-input-kosong](acuan/05-input-kosong.png), [05-input-terisi](acuan/05-input-terisi.png), [05-input-keypad-ciut](acuan/05-input-keypad-ciut.png), [06-lokasi](acuan/06-lokasi.png), [07-foto](acuan/07-foto.png), [07-foto-siap](acuan/07-foto-siap.png), [08-komoditas](acuan/08-komoditas.png). Layar statis 04 memakai tata letak lama.

Di sini harga dan foto sampai ke penyimpanan ponsel. Pengirimannya di [07](07-antrean-dan-sinkronisasi.md).

## Layar dan alur

| Layar | Aksi | Fungsi SDK |
| ----- | ---- | ---------- |
| Input | Isi harga dengan keypad, lihat selisih median | `reference_data`, `compare_with_median` |
| Sheet Pilih komoditas | Ganti pasar dan komoditas | `reference_data` |
| Sheet Lokasi | Ambil GPS, lihat jarak ke pasar | `evaluate_location` |
| Sheet Foto bukti | Ambil foto, unggah galeri, ambil ulang, hapus | — |
| Input | Simpan | `save_price` |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/price.rs`, `domain/location.rs` | `PriceAmount`, `PriceType`, `Location`, `LocationSource` |
| SDK: use case | `save_price.rs` | `SavePrice`; masukan `NewPriceEntry`, hasil `QueuedEntry` |
| App: repository | `price/price_repository.dart` | `PriceRepository` |
| App: service | `services/device/location_service.dart`, `photo_service.dart` | `LocationService`, `PhotoService` |
| App: layar | `ui/price_entry/widgets/price_entry_screen.dart`, `commodity_sheet.dart`, `location_sheet.dart`, `photo_sheet.dart`; `view_models/price_entry_viewmodel.dart` | `PriceEntryScreen`, `CommoditySheet`, `LocationSheet`, `PhotoSheet`, `PriceEntryViewModel` |

## Task

**SDK**

- [x] Tipe domain `PriceAmount` (1–100.000.000), `Location` (berpasangan, dengan akurasi dan sumber), `PriceType` (`Retail`, `Producer`; kontrak: `ECERAN`, `PRODUSEN`).
- [x] `save_price` membuat `local_id` (UUID) dan menulis entri beserta path foto dalam satu transaksi. Tidak menunggu jaringan.
- [x] `dicatat_pada` memakai jam ponsel dengan offset. Selisih terhadap header `Date` server disimpan; bila ponsel lebih cepat dari
      5 menit, `save_price` mengembalikan peringatan.
- [x] Foto pindah ke folder akun sebelum entri ditulis. Berkas tanpa entri dibersihkan saat aplikasi mulai.

**Aplikasi**

- [x] Input tanpa scroll: kartu harga, tombol Lokasi dan Foto bukti, keypad melayang yang bisa diciutkan. Mode ringkas untuk layar pendek (KD17).
- [x] Keypad ciut menjadi pil "Keypad" dan tombol simpan ikut turun. Isian, foto, dan lokasi tetap.
- [x] Garis tombol Lokasi dan Foto bukti mengikuti state: hijau, amber, merah.
- [x] Pemisah ribuan saat mengetik, paling banyak 9 digit, nada median berubah seketika, satu baris catatan.
- [x] Label "Kirim harga" saat daring dan "Simpan ke perangkat" saat luring atau sinkron otomatis mati.
- [x] Izin sesuai PRD §11.1. Lokasi ditolak atau GPS gagal: harga disimpan **tanpa** koordinat, bukan titik pusat pasar (KD12).
- [x] Peta mini digambar sendiri (petak, dua jalan, lingkaran putus-putus, titik pusat, titik berdenyut), dengan skala dari `radius_m` (KD11). "Buka di peta ↗" hanya atas ketukan.
- [x] Lokasi tiruan dikirim sebagai `simulasi`. Lokasi mana pun membawa akurasinya.
- [x] Foto: putar tegak, sisi terpanjang 1.280 px, JPEG 0,8 lalu turun sampai 0,4 selama > 900 KB, tanpa EXIF. Jalan di luar isolate UI.
- [x] Di luar radius: peringatan dengan jaraknya, bukan larangan.
- [x] Setelah Simpan: kembali ke Tugas, lalu sheet Detail tugas terbuka dengan "Isi berikutnya". Sheet itu dibuat di [08](08-tugas.md); sampai selesai, kembali ke Input dengan komoditas berikutnya.
- [x] Toast "Harga terkirim · menunggu validasi" hanya setelah server menjawab dalam 3 detik; selain itu "Tersimpan di HP · dikirim otomatis saat online" (KD6).
- [x] Komoditas sudah tercatat tetapi belum terkirim: entri lokal diganti. Yang sudah terkirim lewat `PATCH` di [09](09-konflik.md).

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| H1  | Mode pesawat: 20 harga dengan foto tersimpan, aplikasi dimatikan paksa, semuanya masih ada (L1) |
| H2  | Simpan sampai konfirmasi p95 ≤ 200 ms di ponsel Android uji terendah |
| H3  | Penyimpanan penuh: Simpan gagal jelas, tanpa entri atau foto setengah jadi (L12) |
| H4  | Ketuk Simpan dua kali cepat: satu entri |
| H5  | Foto 12 MP dari kamera ponsel uji menjadi tegak, di bawah 1 MB, dan tanpa EXIF |
| H6  | Lokasi tiruan aktif: entri tercatat `simulasi` |
| H7  | Nilai 0, negatif, atau di atas batas ditolak di layar dengan alasan |
| H8  | 360×740 dengan navigasi tiga tombol: tidak ada yang bergulir atau tertutup keypad (L13) |
| H9  | Teks 130%: Input tetap utuh; bila tidak muat, keypad mulai ciut |
| H10 | Lima petugas, sepuluh harga: median ≤ 20 detik per harga termasuk foto |

## Catatan

`GROSIR` tidak ditampilkan karena server menolaknya (`TIPE_BELUM_DIDUKUNG`).

## Hasil, 27 Des 2026

| ID | Status | Bukti |
| -- | ------ | ----- |
| H1 | Sebagian | `the_queue_survives_a_kill_and_stays_unreadable` memakai 20 foto. Mode pesawat dan mati paksa di ponsel **belum** |
| H2 | **Belum** | Harus diukur di ponsel Android terendah |
| H3 | Lulus | `a_full_phone_leaves_nothing_half_done`; di layar isian, foto, dan komoditas tetap |
| H4 | Lulus | `price_entry_screen_test.dart` dan `saving_twice_is_one_entry_and_orphan_photos_are_removed` |
| H5 | Sebagian | Di simulator iOS, foto 4032×3024 miring menjadi 960×1280, ≤ 900 KB, tanpa blok GPS (`integration_test/field_flow_test.dart`). Kamera ponsel sungguhan dan Android **belum** |
| H6 | Sebagian | Tanda `simulasi` sampai ke SDK (tes layar). Deteksi lokasi tiruan di ponsel **belum** |
| H7 | Lulus | `price_entry_screen_test.dart`, `only_prices_the_server_accepts_exist` |
| H8 | Lulus | Tes 360×740 dengan navigasi tiga tombol |
| H9 | Lulus | Tes 360×740 dengan teks 130% |
| H10 | **Belum** | Butuh lima petugas |

- Gambar pembanding dengan `acuan/`: `mobile/app/test/ui/field/goldens/`.
- Izin lokasi baru diminta dari sheet Lokasi, setelah penjelasannya terbaca. Kamera dan galeri memakai antarmuka sistem.
- `flutter_local_notifications` dipasang di 22.3.3: versi 23 meminta Android SDK 37 dan plugin Gradle 9.1, di atas yang dipakai Flutter 3.44.

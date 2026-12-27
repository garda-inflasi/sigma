# 03b — Desain dan pustaka komponen

**Tahap:** 1 · **Bergantung pada:** 03 · **Desain:** PRD §4, §8, §9, §13

Dikerjakan sebelum layar pertama, supaya tidak ada warna, ukuran, atau durasi yang ditulis langsung di widget.

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| App: tema | `ui/core/themes/app_colors.dart`, `app_tones.dart`, `app_text_styles.dart`, `app_dimens.dart`, `app_motion.dart`, `app_theme.dart` | `AppColors`, `AppTones`, `AppTextStyles`, `AppDimens`, `AppMotion`, `AppTheme` |
| App: komponen | `ui/core/ui/<komponen>.dart`, mis. `gl_button.dart`, `price_keypad.dart` | Nama di PRD §8: `GlButton`, `PriceKeypad`, … |
| App: galeri | `ui/gallery/widgets/gallery_screen.dart`, `lib/main_gallery.dart` | `GalleryScreen`, titik masuk sendiri: `make app/gallery` |
| Tes | `testing/models/sample_data.dart`, `test/ui/core/ui/<komponen>_test.dart`, `goldens/` | `SampleData` |

## Task

- [x] Token warna, nada pil, nada selisih median, tipografi, jarak, radius, dan bayangan sebagai `ThemeData` dan `ThemeExtension`. Nilainya dari
      PRD §4, termasuk koreksi kontras (KD18). `ThemeMode.light` dikunci; nama token menurut fungsi supaya mode gelap bisa ditambah.
- [x] Inter, Plus Jakarta Sans, IBM Plex Sans, dan JetBrains Mono dibundel beserta lisensi OFL. Hanya tebal yang dipakai. Tidak ada unduhan huruf
      saat berjalan.
- [x] `AppMotion`: empat kurva dan semua durasi PRD §9, dengan satu jalan untuk mematikan gerak.
- [x] Komponen PRD §8, tanpa pengetahuan tentang fitur. `PriceKeypad` dan `PriceCard` punya mode ringkas.
- [x] `FloatingNav`, transisi push, dan `GlBottomSheet` terpasang di router, termasuk tombol dan gestur kembali sistem.
- [x] Halaman galeri di rasa `dev`: semua komponen dan variannya di satu tempat, untuk dibandingkan dengan `Mobile App.html` sebelum layar pertama dibuat.
- [x] Data contoh prototipe (pasar, komoditas, harga, petugas) sebagai fixture bersama, supaya golden setiap layar bisa ditaruh berdampingan dengan [acuan/](acuan/).
- [x] Logo dan ikon Google disalin dari desain sebagai vektor. Ikon lain dari Lucide; yang garisnya berbeda dari prototipe dicatat.
- [x] Kerangka memuat, keadaan kosong, dan kartu galat (Usulan di PRD §7).
- [x] Golden untuk setiap varian. Hurufnya dimuat di tes dan golden dibuat di satu sistem operasi di CI, supaya hasilnya tidak berbeda antarmesin.
- [x] Pemeriksaan di `make app/check`: `Color(0x`, `Duration(`, dan `BorderRadius.circular(` dengan angka langsung ditolak di `ui/`, kecuali `ui/core/themes/`.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| V1  | Semua pasangan teks dan latar di PRD §4 ≥ 4,5:1, dihitung di tes dari token |
| V2  | Kurangi gerakan aktif: semua durasi 0, tidak ada denyut atau putaran (L16) |
| V3  | Tidak ada komponen dengan area sentuh di bawah 48 dp |
| V4  | Pil aktif nav dan segmen bergeser tanpa frame > 16,7 ms lebih dari 1% di ponsel uji terendah |
| V5  | Mode pesawat pada pemasangan baru: keempat huruf tampil benar |
| V6  | Lebar 600 px: isi, nav, sheet, dan keypad paling lebar 448 px di tengah |
| V7  | Galeri komponen disetujui pemilik proyek terhadap `Mobile App.html` sebelum 04 dimulai |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| V1 | `contrast_test.dart`: semua pasangan token ≥ 4,5:1 |
| V2 | `components_test.dart`: semua durasi 0 dan tidak ada yang berulang |
| V3 | Tes yang sama membaca pohon aksesibilitas seluruh galeri. Satu pengecualian: handle keypad **mode ringkas** setinggi 18 px, karena Lokasi dan Foto berada tepat di atasnya; keypad juga bisa ditutup dengan usapan |
| V4 | **Belum.** Butuh ponsel uji terendah, lihat di bawah |
| V5 | Huruf dibundel (0,69 MB, aksara Latin) dan dimuat dari `FontManifest` di setiap tes. Tidak ada kode pengunduh huruf |
| V6 | `components_test.dart` di lebar 600: nav, sheet, dan keypad 448 px di tengah |
| V7 | **Menunggu pemilik proyek**: `make app/gallery`, atau gambar di `mobile/app/test/ui/core/ui/goldens/` |

**Uji V4:** `cd mobile/app && flutter run --profile --flavor dev -t lib/main_gallery.dart` di ponsel terendah, buka DevTools → Performance, pindahkan nav dan segmen
bolak-balik 20 kali. Lulus bila frame merah (> 16,7 ms) tidak lebih dari 1%.

**Ikon Lucide yang garisnya berbeda dari prototipe:** sidik jari (lebih rapat), kisi keypad (9 titik, desain 10), perisai, dokumen, disket, kamera, dan
ponsel (sudut berbeda sedikit). Bentuk dan artinya sama. Logo dan ikon Google digambar dari vektor desain.

**Penyimpangan kecil:** pil jaringan menulis "Online · seluler", bukan "4G", karena sistem tidak memberi tahu generasinya tanpa izin tambahan. Animasi
masuk, guncang, dan pop ditulis sendiri di `motion.dart`, jadi `flutter_animate` tidak dipakai. Transisi push di iOS memakai transisi sistem supaya usapan kembali bekerja.

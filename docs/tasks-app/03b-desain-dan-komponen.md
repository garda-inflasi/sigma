# 03b — Desain dan pustaka komponen

**Tahap:** 1 · **Bergantung pada:** 03 · **Desain:** PRD §4, §8, §9, §13

Dikerjakan sebelum layar pertama, supaya tidak ada warna, ukuran, atau durasi yang ditulis langsung di widget.

## Task

- [ ] Token warna, nada pil, nada selisih median, tipografi, jarak, radius, dan bayangan sebagai `ThemeData` dan `ThemeExtension`. Nilainya dari
      PRD §4, termasuk koreksi kontras (KD18). `ThemeMode.light` dikunci; nama token menurut fungsi supaya mode gelap bisa ditambah.
- [ ] Inter, Plus Jakarta Sans, IBM Plex Sans, dan JetBrains Mono dibundel beserta lisensi OFL. Hanya tebal yang dipakai. Tidak ada unduhan huruf
      saat berjalan.
- [ ] `GardaGerak`: empat kurva dan semua durasi PRD §9, dengan satu jalan untuk mematikan gerak.
- [ ] Komponen PRD §8, tanpa pengetahuan tentang fitur. `PriceKeypad` dan `PriceCard` punya mode ringkas.
- [ ] `FloatingNav`, transisi push, dan `GlBottomSheet` terpasang di router, termasuk tombol dan gestur kembali sistem.
- [ ] Halaman galeri di rasa `dev`: semua komponen dan variannya di satu tempat, untuk dibandingkan dengan `Mobile App.html` sebelum layar pertama dibuat.
- [ ] Data contoh prototipe (pasar, komoditas, harga, petugas) sebagai fixture bersama, supaya golden setiap layar bisa ditaruh berdampingan dengan [acuan/](acuan/).
- [ ] Logo dan ikon Google disalin dari desain sebagai vektor. Ikon lain dari Lucide; yang garisnya berbeda dari prototipe dicatat.
- [ ] Kerangka memuat, keadaan kosong, dan kartu galat (Usulan di PRD §7).
- [ ] Golden untuk setiap varian. Hurufnya dimuat di tes dan golden dibuat di satu sistem operasi di CI, supaya hasilnya tidak berbeda antarmesin.
- [ ] Pemeriksaan di `make app/periksa`: `Color(0x`, `Duration(`, dan `BorderRadius.circular(` dengan angka langsung ditolak di `fitur/`.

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

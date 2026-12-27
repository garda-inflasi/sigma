# 01 — Pembuktian di perangkat nyata

**Tahap:** 0 · **Fitur:** potongan F2 dan F5 · **Bergantung pada:** 00

Kode ujinya sudah dihapus dari repo dan tersimpan di commit `1bfa5af`; aplikasi yang sebenarnya ada di `mobile/app`. Yang disimpan hanya hasil ukurnya. **Berhenti untuk ditinjau** setelah file ini selesai.

## Yang dibuktikan

| #   | Pertanyaan | Cara | Lulus bila |
| --- | ---------- | ---- | ---------- |
| B1  | SDK bisa dipanggil dari tugas latar | `workmanager` memanggil `sinkronkan()` di Android dan iOS | Satu harga terkirim tanpa aplikasi tampil |
| B2  | Callback `TokenVault` bekerja dari isolate latar | Sama, dengan refresh yang memang perlu | Token terbaca dan token baru tersimpan |
| B3  | Keychain terbaca saat iPhone terkunci | `first_unlock_this_device`, layar dikunci setelah pernah dibuka | Sama dengan B2 |
| B4  | Layar dan latar memakai satu SDK atau dua | Catat alamat SDK dan ID proses dari keduanya | Diketahui; dua refresh bersamaan tidak mengeluarkan pengguna |
| B5  | SQLCipher bisa dibangun silang | `rusqlite` untuk semua arsitektur di PRD §19 | Build lolos; berkas DB tidak terbaca tanpa kunci |
| B6  | Sertifikat buatan pengguna ditolak | Proxy dengan CA yang dipasang di ponsel | Tidak ada permintaan yang berhasil lewat proxy |
| B7  | `typify` menerima kontrak | Semua `components.schemas` | Semua tipe terbentuk; pengecualian ditulis |
| B8  | Ukuran dan waktu mulai | Build rilis dengan dan tanpa SDK | ≤ 8 MB per arsitektur; cold start p95 ≤ 2,5 detik |
| B9  | Halaman memori 16 KB | Periksa penjajaran semua `.so`; jalankan di emulator 16 KB | Semua pustaka sejajar 16 KB |

## Task

- [x] Proyek kosong di `mobile/pembuktian` dengan `flutter_rust_bridge`, jalan di Android dan iOS.
- [x] `masuk`, refresh satu jalur, dan `simpan_harga` ke SQLite, memakai akun uji staging.
- [ ] Jalankan B1–B9 di perangkat nyata: Android kelas bawah dan iPhone. Emulator hanya untuk B5, B7, dan B9.
- [ ] Bila B4 menunjukkan dua proses, tulis dan uji kunci berbatas waktu di SQLite.
- [ ] Bila B5 gagal, laporkan pilihan K3 beserta risikonya; jangan diam-diam mematikan enkripsi.
- [ ] Tulis hasil angka, model perangkat, dan versi OS di bagian "Hasil" file ini.

## Hasil

27 Des 2026. Belum ada ponsel fisik yang tersambung, jadi yang bertanda "ponsel" di bawah **belum diuji**. Hasil emulator dan simulator
bukan penggantinya.

| #   | Status | Bukti yang ada | Sisa |
| --- | ------ | -------------- | ---- |
| B1  | Emulator Android lulus; ponsel dan iOS belum | Harga dicatat, aplikasi ke latar, `workmanager` mengirimnya (ID harga staging 69) | Android dan iPhone fisik |
| B2  | Emulator Android lulus; ponsel dan iOS belum | Proses dimatikan (`am kill`), tugas lahir di proses baru, token dibaca dari Keystore, refresh 0→1, layar sesudahnya tetap masuk | Android dan iPhone fisik |
| B3  | Belum diuji | Butuh iPhone terkunci | iPhone |
| B4  | Android: satu proses, satu SDK. iOS belum | PID 1899 dan alamat SDK sama dari layar dan latar; 20 permintaan serentak menghasilkan 1 refresh | iPhone |
| B5  | **Lulus** | `rusqlite` 0.44 dengan SQLCipher 4.21.0 terbangun untuk arm64, armv7, x86_64, iOS arm64, dan simulator. Kunci salah: "file is not a database"; teks penanda dan kepala SQLite tidak ada di berkas (Android arm64 dan macOS; di simulator iOS hanya kepala berkas yang diperiksa) | armv7 dan x86_64 baru dibangun, belum dijalankan |
| B6  | Klien lulus di Mac; ponsel belum | Peladen palsu dengan CA buatan: `curl` yang percaya CA itu 200, SDK menolak `UnknownIssuer`. `http://` ditolak. Tanpa pencegatan 200 | Android dan iPhone dengan CA terpasang |
| B7  | **Lulus** | Ke-101 skema terbentuk dan terkompilasi; 200 dari 202 contoh terbaca, field tak dikenal diabaikan | — |
| B8  | Ukuran Android **lulus**; waktu di ponsel belum | Tambahan unduhan (terkompresi): arm64 4,27 MB, armv7 3,07 MB, x86_64 3,95 MB. Emulator, 12 kali: 647–857 ms, median 730 ms; tanpa SDK median 708 ms | p95 di ponsel kelas bawah; tambahan ukuran di iOS (paket rilis seluruhnya 11,1 MB terkompresi) |
| B9  | Penjajaran **lulus**; emulator 16 KB belum | Semua `.so` 64-bit di APK: segmen ≥ 16 KB, dan `zipalign -P 16` lulus untuk arm64 | Emulator yang ada memakai 4 KB; citra 16 KB belum diunduh karena disk |

Lingkungan: emulator Android 16 (API 36) arm64 dengan APK rilis; simulator iPhone 16, iOS 26.4 dengan build debug. Di iOS alur masuk, SQLCipher,
refresh serentak, dan sinkron berjalan, dan build rilis iPhone tanpa tanda tangan berhasil.

### Yang dibawa ke task 02

1. **Akar sertifikat ditanam** (`webpki-root-certs` + `tls_certs_only`). Bawaan `reqwest` 0.13 memakai verifikasi sistem, yang di iPhone bisa menerima
   CA yang dipercaya pengguna. Akibatnya daftar akar hanya berubah lewat pembaruan aplikasi.
2. **Inti SDK satu per proses, callback `TokenVault` per isolate.** Isolate latar mati setelah tugasnya; bila callback-nya dipakai bersama, layar ikut
   kehilangan akses ke `TokenVault`.
3. **K3 tetap: SQLCipher.** Android membangun OpenSSL dari sumber; Apple memakai CommonCrypto milik sistem.
4. **Pengecualian `typify`:**
   - Perlu crate `json-serde`, dari pembuat yang sama.
   - 31 pembungkus `Data_*` dan `Halaman_*` menyalin isi DTO-nya menjadi tipe kembar. Lebih baik dilewati dan diganti satu `Data<T>`.
   - `TipeDto` adalah enum tertutup di balasan: nilai baru dari server menjadi galat baca.
5. **Kunci SQLite antarproses belum dibuat.** Android tidak memerlukannya. Putuskan setelah B4 di iPhone.
6. Mesin ini punya toolchain Swift 6.2.1 yang menggantikan milik Xcode; build iOS perlu `TOOLCHAINS=com.apple.dt.toolchain.XcodeDefault`.

Salah di contoh kontrak, belum diperbaiki: `AsalDto.perangkat` bertipe UUID tetapi contohnya "Redmi Note 12".

### Menjalankan di ponsel

Ambil dulu kode ujinya ke folder lain, lalu jalankan semua perintah di bawah dari sana:

```bash
git worktree add ../garda-uji-ponsel 1bfa5af && cd ../garda-uji-ponsel
```

**Android** (mode pengembang, kabel). Pasang dan buka:

```bash
mobile/pembuktian/bukti.sh android
~/Library/Android/sdk/platform-tools/adb -d logcat -s flutter:I | grep BUKTI
```

- **B1, B2, B4:** Masuk dengan akun uji → Simpan harga → Jadwalkan latar → tombol beranda. Lalu `adb -d shell am kill id.sementara.garda.garda_bukti` dan kunci
  layar. Tunggu sampai 2 menit. Lulus bila baris `[latar] terkirim=[<id>] … refresh=0->1` muncul. Untuk B4, ulangi tanpa `am kill` dan bandingkan
  `pid` dan `sdk` dengan baris "Jadwalkan latar".
- **B8:** `mobile/pembuktian/bukti.sh mulai`.

**iPhone** (Apple ID di Xcode). `mobile/pembuktian/bukti.sh ios`, pilih tim di Signing & Capabilities, jalankan dengan konfigurasi Debug.

- **B1, B4:** Masuk → Simpan harga → Jadwalkan latar → ke beranda. Di Xcode tekan Pause, lalu ketik di konsol dan tekan Continue:

  ```text
  e -l objc -- (void)[[BGTaskScheduler sharedScheduler] _simulateLaunchForTaskWithIdentifier:@"id.sementara.garda.gardaBukti.sinkron"]
  ```

- **B3:** sama, tetapi kunci iPhone lebih dulu. Lulus bila `refresh` bertambah dan `terkirim` terisi.
- **Percobaan alami:** jadwalkan, cabut kabel, isi daya semalaman, lalu lihat `hasil.log` lewat Xcode → Devices → Download Container.

**B6, kedua ponsel.** SDK tidak membaca setelan proxy Wi-Fi, jadi proxy biasa tidak membuktikan apa pun. Pakai mode VPN:

1. `mitmweb --mode wireguard`, pindai kodenya dengan aplikasi WireGuard, pasang CA dari `http://mitm.it`. Di iPhone, percayai juga CA-nya di Pengaturan →
   Umum → Mengenai.
2. Pastikan pencegatan bekerja: di iPhone, Safari membuka `https://api-mobile.gardainflasi.id/v1/app/version` tanpa peringatan dan muncul di mitmweb.
3. "Cek jaringan" di aplikasi harus gagal dengan `invalid peer certificate`. Matikan VPN: harus 200. Hapus CA dan profil VPN sesudahnya.

**B9:** setelah ada ruang disk, pasang citra `ps16k` untuk arm64 dari `sdkmanager --list`, lalu `adb shell getconf PAGE_SIZE` harus 16384 dan alur
di atas berjalan.

Harga uji masuk validasi staging seperti harga biasa: tolak setelah selesai.

## Catatan

- B1 di iOS: sistem yang memilih waktunya. Pakai perintah simulasi peluncuran `BGTaskScheduler` di debugger, lalu satu percobaan alami.
- Bila bagian latar tidak bisa dipakai, aplikasi tetap layak: sinkron saat dibuka dan saat sinyal kembali. Bila SDK Rust sendiri tidak
  layak, jalan mundurnya di PRD §20.

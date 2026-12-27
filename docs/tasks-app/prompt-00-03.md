# Prompt pengerjaan task 00–03

Dua prompt, karena task 01 berakhir dengan "berhenti untuk ditinjau". Jalankan Prompt A, tinjau hasilnya, baru jalankan Prompt B.

**Siapkan sebelum Prompt A**

- Ruang disk ≥ 40 GB (perkiraan). Pada 27 Des 2026 tersisa 9,4 GB.
- Satu ponsel Android kelas bawah (arm64) dan satu iPhone, dengan kabel dan mode pengembang aktif.
- Apple ID di Xcode untuk menandatangani build ke iPhone.
- Proxy dengan CA sendiri (misalnya mitmproxy) untuk B6. Memasang CA di ponsel dilakukan oleh Anda.

---

## Prompt A — task 00 dan 01

```text
Kerjakan docs/tasks-app/00-kontrak-galat-server.md, lalu docs/tasks-app/01-pembuktian.md, kemudian BERHENTI untuk saya tinjau.
Jangan mulai task 02.

TUJUAN
Aplikasi Garda Lapangan adalah Flutter yang menanam SDK Rust (mobile/sdk, lewat flutter_rust_bridge). Hanya SDK yang memanggil
api-mobile; Flutter menampilkan data dari SDK. Task 00 merapikan kontrak galat yang dipakai SDK. Task 01 membuktikan bahwa susunan
ini layak di ponsel nyata sebelum fondasinya dibangun.

BACA DULU
- docs/tasks-app/README.md, 00, dan 01
- docs/prd-garda-lapangan-flutter.md: §14 (arsitektur, SDK, sesi, antrean), §16 (keamanan OWASP), §19 (build), §20 (tahap), §22, §23
- openapi/mobile.json dan crates/adapters/http-mobile (kode_galat.rs, harga/errors.rs)
Bila dokumen berbeda dengan kode, kode yang benar. Laporkan bedanya.

PEMERIKSAAN AWAL (laporkan hasilnya sebelum memasang apa pun)
1. Ruang disk. Di bawah 25 GB: berhenti dan beri tahu saya apa yang memakan tempat. Jangan menghapus sendiri.
2. Ponsel yang tersambung (adb devices, xcrun xctrace list devices). Yang tidak ada: kerjakan bagian yang tidak membutuhkannya.
3. Perkakas. Yang sudah ada: Flutter 3.44.8, Xcode 27.3, NDK 28.2.13676358, cargo-deny, JDK 17 dan 21 di Homebrew. Yang belum:
   target Rust Android dan iOS, cargo-ndk, flutter_rust_bridge_codegen. `java` di PATH masih versi 11; pakai JDK 17 atau 21 lewat JAVA_HOME
   untuk proyek ini saja, jangan mengubah pengaturan global. Codegen harus satu versi dengan paket flutter_rust_bridge.
   Anda boleh memasang yang belum ada itu, dengan versi dikunci dan dicatat.

TASK 00 (server)
- Tulis tesnya dulu dan tunjukkan bahwa ia gagal pada kode sekarang, baru perbaiki.
- Pastikan status KUNCI_DIPAKAI_ULANG dengan permintaan sungguhan ke lingkungan uji sementara, bukan ke staging.
- Periksa juga field `metode` di riwayat sesi: deskripsi kontrak menulis `SANDI`, contohnya `PASSWORD`. Samakan dengan yang benar-benar dikirim.
- `make mobile/openapi`, lalu `make mobile/periksa`. Perubahan kontrak hanya boleh menambah atau membetulkan, tidak merusak.
- Tidak ada deploy.

TASK 01 (pembuktian)
- Susun mobile/app dan mobile/sdk. Kode pembuktian boleh dibuang, tetapi aturan keamanan di bawah tetap berlaku.
- Jalur minimum: masuk → refresh satu jalur → save_price ke SQLite terenkripsi → syncNow() dari tugas latar → harga diterima server.
- Jalankan B1–B9. Untuk setiap nomor tulis: cara, perangkat, versi OS, angka atau bukti mentah, dan lulus/gagal/belum diuji.
- Bangun APK rilis per arsitektur untuk B8 dan B9, ditandatangani kunci uji sementara di luar repo. AAB baru dipakai saat rilis ke Play.
- B6: beri saya langkah memasang CA di ponsel, lalu tunggu. Uji juga bahwa permintaan berhasil TANPA proxy, supaya "ditolak" berarti sesuatu.
- Hasil emulator tidak boleh ditulis sebagai hasil ponsel. Yang belum bisa diuji ditulis "belum diuji" beserta alasannya.
- Data uji hanya ke staging dengan akun uji di secrets/akun-uji-staging.txt. Kirim sesedikit mungkin dan catat ID harga yang dibuat.

KEAMANAN (OWASP MASVS 2.1.0 dan Mobile Top 10 2024, rinciannya di PRD §16)
- STORAGE-1, CRYPTO-2: refresh token dan kunci DB (acak 256 bit) hanya di Keystore/Keychain. Access token tidak pernah keluar ke Dart.
- STORAGE-2: token, sandi, kode, email, koordinat, dan harga tidak masuk log, crash, atau cadangan. Uji dengan nilai penanda.
- CRYPTO-1: SQLite dengan SQLCipher. Bila tidak bisa dibangun, laporkan pilihannya; jangan mematikan enkripsi diam-diam.
- NETWORK-1: hanya HTTPS. Tidak ada opsi, fitur, atau variabel yang mematikan validasi sertifikat, juga untuk memudahkan uji.
- CODE-3, M2: versi dikunci di lockfile, cargo deny lulus, dan setiap dependensi baru disebut alasannya.
- Tidak ada secret, sandi akun uji, atau kunci tanda tangan di repo, log, tangkapan layar, atau laporan.

BATAS
- Tetap di branch feat/api-mobile. Commit lokal per task; jangan git push.
- crates/adapters/object-store/src/foto.rs punya perubahan yang bukan milik Anda: jangan diubah dan jangan ikut di-commit.
- Jangan deploy, jangan mengubah konfigurasi staging, DB dev, atau kontainer garda-* yang sedang berjalan. Hentikan hanya proses yang Anda mulai.
- Jangan melonggarkan tes, clippy, atau check-arch supaya lulus. Tidak ada unwrap/expect di jalur produksi.
- ID paket (K9) belum ditentukan: pakai ID sementara dan jangan unggah ke toko mana pun.

SELESAI BILA
- Task 00: G1 dan G2 terbukti, make mobile/periksa lulus.
- Task 01: tabel hasil B1–B9 terisi di bagian "Hasil" 01-pembuktian.md, kotak yang benar-benar selesai dicentang, status di README diperbarui.
Akhiri dengan laporan singkat: hasil B1–B9, yang gagal atau belum diuji, saran lanjut dengan SDK Rust / lanjut dengan perubahan / memakai jalan
mundur PRD §20, dan keputusan yang Anda butuhkan dari saya. Lalu berhenti.
```

---

## Prompt B — task 02 dan 03

Isi baris HASIL TINJAUAN sebelum mengirim.

```text
Kerjakan docs/tasks-app/02-fondasi-sdk.md, lalu docs/tasks-app/03-fondasi-app.md. Berhenti sebelum 03b.

HASIL TINJAUAN TASK 01: <disetujui / disetujui dengan catatan: …>

TUJUAN
Fondasi yang dipakai semua fitur berikutnya: SDK Rust tiga crate dengan arah dependensi yang dijaga compiler, lalu aplikasi Flutter yang
menanamnya, dengan splash, cek versi, router, dan `TokenVault`. Hasil akhirnya APK rasa dev dan staging yang bisa dipasang di ponsel.

BACA DULU
- docs/tasks-app/README.md, 02, 03, 03b (supaya tidak mendahuluinya), dan bagian "Hasil" di 01
- docs/prd-garda-lapangan-flutter.md: §4, §5, §7.17, §12, §14, §16, §19, §23
- docs/mobile-design/Garda Lapangan — Mobile App.html sebagai arah hasil akhir
Mulai dengan rencana singkat: berkas yang dibuat, urutan, dan bagian kode pembuktian yang dipakai atau dibuang. Lalu langsung kerjakan.

TASK 02 (SDK)
- garda-sdk (domain, use case, port) tanpa reqwest dan SQLite; garda-sdk-adapters (reqwest+rustls, SQLCipher); garda-sdk-ffi hanya merakit.
- Tipe dan peta tindakan galat dihasilkan dari openapi/mobile.json. Tidak ada tipe kontrak yang ditulis tangan.
- Setiap port punya tiruan. Alur sesi dan galat dites dengan cargo test tanpa ponsel, lalu diuji terhadap api-mobile sungguhan di lingkungan
  sementara (lihat scripts/uji/mobile_lingkungan.py), bukan staging.
- Buat `make app/check`: format, clippy, deny, tes, dan pemeriksaan tipe hasil generate. xtask check-arch ikut menjaga batas mobile/.

TASK 03 (aplikasi)
- Struktur lib/ dan penamaan sesuai PRD §14.2, dengan pemeriksaan impor R1–R3. View tidak memanggil repository, SDK, atau plugin native.
- Rasa dev, staging, prod dengan alamat API dari build. ID paket `id.gardainflasi.lapangan` sampai K9 dijawab.
- Router sesuai PRD §14.5. Tab dan halaman yang belum dikerjakan diisi halaman kosong bernama, tanpa gaya; FloatingNav dan token lengkap dibuat di 03b.
- Splash, Perbarui Aplikasi, dan tawaran perbarui belum punya desain (KD26): ikuti isi minimum PRD §7.17, warna dan huruf dari PRD §4, tanpa
  gaya karangan. Nilai visual ditulis di satu berkas tema, karena 03b akan menggantinya.
- Copy Bahasa Indonesia. Teks galat berasal dari kontrak (PRD §12.2).

KEAMANAN: penuhi dan beri bukti untuk kontrol ini
| Kontrol | Yang harus terbukti |
| STORAGE-1, CRYPTO-1, CRYPTO-2 | Folder aplikasi disalin dari perangkat uji: token dan isi DB tidak terbaca; tanpa kunci, DB tidak terbuka |
| STORAGE-2 | Tes nilai penanda di log SDK dan aplikasi; allowBackup=false; berkas dikecualikan dari iCloud |
| AUTH-1 | 20 permintaan bersamaan dengan token kedaluwarsa menghasilkan satu refresh; token baru masuk `TokenVault` sebelum dipakai |
| NETWORK-1 | http:// ditolak di build rilis; HTTP diblokir di manifest; tanpa pengecualian ATS |
| PLATFORM-1, PLATFORM-2 | Hanya aktivitas utama yang diekspor, tanpa skema khusus, tanpa WebView |
| CODE-1, CODE-2 | targetSdk 36, Android 9 dan iOS 15 minimum; 426 memblokir layar dan antrean tetap utuh |
| CODE-3 | cargo deny lulus; pemeriksaan kerentanan paket Dart; tidak ada paket HTTP Dart di kode aplikasi |
| CODE-4 | Balasan rusak, terpotong, atau sangat besar menjadi galat bertipe, tanpa panic |
| RESILIENCE-3, M8 | APK rilis: --obfuscate, simbol dipisah, debuggable=false; isi APK dicari string rahasia |
| PRIVACY-2 | X-Device-Id berupa UUID acak per pemasangan |

BATAS
- Tetap di branch feat/api-mobile. Commit lokal per task; jangan git push, jangan deploy, jangan unggah ke toko.
- crates/adapters/object-store/src/foto.rs punya perubahan yang bukan milik Anda: jangan diubah dan jangan ikut di-commit.
- Jangan sentuh DB dev, konfigurasi staging, atau kontainer garda-* yang sedang berjalan. Cek ruang disk sebelum build besar.
- Tidak ada secret atau kunci tanda tangan di repo. Tidak ada unwrap, expect, atau panic di jalur produksi SDK.
- Jangan melonggarkan tes, lint, atau check-arch supaya lulus. Jangan mengerjakan fitur di luar 02 dan 03.
- Bila perlu menyimpang dari PRD, berhenti dan tanyakan dengan satu usulan; jangan diputuskan diam-diam.

SELESAI BILA
- D1–D6 dan U1–U6 masing-masing punya tes yang namanya menyebut perilakunya, atau catatan uji ponsel (model dan versi OS).
  Untuk D1, D2, dan U5 tunjukkan bahwa pelanggaran buatan memang menggagalkan pemeriksaan.
- make app/check lulus; make mobile/periksa juga bila server disentuh.
- APK staging terpasang dan terbuka di ponsel Android; build iOS jalan di iPhone, atau tertulis "belum diuji" dengan alasannya.
- Kotak task dicentang hanya bila benar-benar selesai; status di README diperbarui.
Laporkan: berkas utama, hasil nyata setiap perintah, tabel bukti keamanan, ukuran APK per arsitektur, asumsi, dan sisanya. Lalu berhenti.
```

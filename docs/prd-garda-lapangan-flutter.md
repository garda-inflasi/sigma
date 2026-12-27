# PRD aplikasi Garda Lapangan (Flutter + SDK Rust)

| Atribut  | Nilai |
| -------- | ----- |
| Status   | Revisi 3, disesuaikan dengan desain UI/UX final. K1–K8 disetujui 27 Des 2026. K9 dan konflik desain di §23.1 menunggu pemilik proyek |
| Tanggal  | 27 Des 2026 |
| Platform | Android 9 (API 28) ke atas dan iOS 15 ke atas |
| Dasar    | [`openapi/mobile.json`](../openapi/mobile.json) (45 endpoint, sudah jalan di staging), [tasks-mobile](tasks-mobile/README.md), [arch/api-mobile.md](arch/api-mobile.md) §7, [sketsa](arch/api-mobile-sketsa.md) §3–§4 |
| Desain   | "Garda Lapangan — Mobile App": 17 layar statis (01–08i) dan prototipe interaktif, 390×844. Berkasnya di [mobile-design](mobile-design/); **hasil akhir aplikasi harus seperti `Garda Lapangan — Mobile App.html` di sana**. Gambar state yang tidak ada di layar statis: [tasks-app/acuan](tasks-app/acuan/) |
| Pekerjaan | [tasks-app](tasks-app/README.md) |
| Hubungan | Meneruskan [prd-api-mobile.md](prd-api-mobile.md). Bila berbeda dengan sketsa atau `arch/api-mobile.md` §7, PRD ini yang berlaku; perbedaannya di §24 |

**Cara membaca.** **[DIREVISI]** berarti isi lama diganti, **[BARU]** berarti belum ada sebelumnya, tanpa tanda berarti tetap. "Usulan" berarti
tidak ada di desain dan perlu persetujuan. `KDn` merujuk ke konflik di §23. Desain menentukan tampilan dan interaksi; PRD menentukan aturan
bisnis, izin, validasi, dan keamanan. Bila layar statis berbeda dengan prototipe, prototipe yang dipakai karena lebih baru dan cocok dengan
fakta desain di dokumen spesifikasi. Ukuran ditulis dalam px desain, sama dengan dp di Flutter.

## Audit: celah PRD lama dan desain [BARU]

Nomor bagian di kolom pertama memakai penomoran PRD lama.

| Bagian PRD lama | Isi lama | Isi menurut desain | Tindakan | Prioritas |
| --------------- | -------- | ------------------ | -------- | --------- |
| §3 Tujuan | Tanpa ukuran pengalaman | Input ≤ 20 detik, 0 scroll di Input, 99% tersinkron < 5 menit | Tambah | Tinggi |
| §4 Fitur | 13 fitur, nama layar saja | 16 layar dan sheet dengan anatomi, state, dan copy | Revisi, §7 | Tinggi |
| §4 Navigasi | Tidak ditetapkan | 4 tab melayang, push, dan sheet | Tambah, §5 | Tinggi |
| §4 Setelah Simpan (task 06) | Lanjut ke komoditas berikutnya | Kembali ke Tugas, sheet Detail tugas terbuka dengan "Isi berikutnya" | Revisi | Tinggi |
| §4 Status | Lima status: Menunggu, Mengirim, Terkirim, Perlu diperiksa, Ditolak | Tujuh pil riwayat dan lima pil antrean | Revisi, §10.2 | Tinggi |
| §4 Keluar | Antrean disimpan | "Keluar tanpa sinkron" menghapus entri | Konflik KD5 | Tinggi |
| §7 AUTH-2 | Terkunci setelah 5 menit; wajib bila antrean berisi | Sakelar dengan 3 pilihan waktu | Konflik KD2, KD3 | Tinggi |
| §7 STORAGE-2 | Kode tidak boleh ke papan klip | "Salin semua" kode cadangan, salin kunci rahasia | Konflik KD9 | Tinggi |
| Sandi | Mengikuti server: 8 karakter dan angka | 12 karakter, angka **atau** simbol | Konflik KD1 | Tinggi |
| §9 Tampilan | Rujukan ke Design System web | Token sendiri: kanvas `#f5f7f8`, radius 20–24, 4 huruf | Revisi, §4 | Tinggi |
| §9 Mode gelap | Terang dan gelap | Terang saja | Revisi: gelap fase 2 | Sedang |
| §9 Ukuran teks | 200% | 130% | Revisi, KD19 | Sedang |
| §9 Target sentuh | 48 dp | 44 px | Revisi: tampak ≥ 44, area sentuh 48 | Sedang |
| Foto (task 06) | 2.048 px, ≤ 1 MB | 1.280 px, < 1 MB | Revisi | Sedang |
| Kode etik (task 05) | Tombol aktif setelah digulir ke akhir | Kotak centang wajib; muncul saat simpan pertama | Revisi | Sedang |
| Antrean | Backoff dengan acak, tanpa angka | 2, 4, 8 detik … paling lama 5 menit | Revisi, §14.9 | Sedang |
| Kode cadangan | Tampil sekali | Daftar permanen, yang terpakai dicoret | Konflik KD7 | Sedang |
| Gerak | Tidak ada | 14 pola gerak | Tambah, §9 | Sedang |
| §5 Arsitektur, §6 SDK | Penyimpanan di Rust | Menyebut `drift` | Pertahankan, KD20 | Sedang |
| §10 Notifikasi | Dibuka dari data push | Deep link `gardalapangan://` di spesifikasi | Pertahankan, KD16 | Sedang |
| §7 Keamanan, §8 Privasi, §12 Rilis | — | Tidak disentuh desain | Pertahankan | — |

## 1. Ringkasan, tujuan, dan ukuran [DIREVISI]

Garda Lapangan adalah aplikasi petugas untuk mencatat harga di pasar, juga saat tidak ada sinyal. Flutter menggambar layar dan
memakai kamera, GPS, dan notifikasi. SDK Rust mengerjakan sisanya: memanggil `api-mobile`, menjaga sesi, menyimpan antrean luring, dan
menyinkronkannya. Layar hanya membaca data dari SDK dan tidak pernah memanggil HTTP sendiri.

Tiga hal yang menentukan berhasil atau tidaknya:

1. Harga yang sudah disimpan petugas tidak pernah hilang dan tidak pernah tercatat dua kali. Satu-satunya pengecualian adalah petugas
   yang memilih "Keluar tanpa sinkron" setelah diberi tahu jumlahnya (KD5).
2. Ponsel yang hilang atau dipinjam tidak membuka akun dan data petugas.
3. Perilaku Android dan iOS sama, karena aturannya ditulis satu kali di Rust.

Angka tanpa keterangan adalah usulan dan ditinjau setelah tahap 0.

| Tujuan | Ukuran | Sasaran |
| ------ | ------ | ------- |
| **[BARU]** Input satu harga cepat | Dari layar Input terbuka sampai "Kirim harga" atau "Simpan ke perangkat" diketuk, termasuk foto | ≤ 20 detik (desain) |
| **[BARU]** Input tanpa scroll | Tinggi isi melebihi layar pada 360×740 | 0 (desain; syaratnya di §7.5) |
| Cepat tersinkron | Entri tersimpan di server < 5 menit setelah ponsel daring (`mobile_sync_online_seconds`) | 99% |
| Tidak ada data hilang | Entri tersimpan yang tidak sampai ke server atau ke status yang terlihat petugas | 0 di uji §15 |
| Tidak ada data ganda | `local_id` dengan lebih dari satu entri | 0 |
| Simpan terasa seketika | Ketuk Simpan sampai konfirmasi, tanpa jaringan | p95 ≤ 200 ms |
| Buka cepat | Cold start sampai layar Tugas dari cache, di ponsel Android uji terendah | p95 ≤ 2,5 detik |
| **[BARU]** Gerak halus | Frame yang lewat 16,7 ms selama animasi §9, di ponsel uji terendah | < 1% |
| Stabil | Sesi tanpa crash | ≥ 99,5% |
| Ringan | Tambahan ukuran unduhan karena SDK Rust, per arsitektur | ≤ 8 MB |

Sasaran 99% bergantung pada sistem operasi dan hanya dihitung bila "Sinkron otomatis di latar belakang" menyala. iOS tidak menjamin kapan
tugas latar dijalankan, jadi aplikasi selalu menyinkron saat dibuka dan saat sinyal kembali ketika sedang tampil.

## 2. Persona, konteks, dan cakupan [DIREVISI]

**Persona utama [BARU].** Petugas lapangan, umumnya mahasiswa, mencatat 4–8 komoditas di satu pasar pada pagi hari sebelum tenggat. Ia berdiri di antara
lapak, satu tangan memegang barang atau catatan, layar terkena matahari, sinyal hilang timbul, dan ponselnya Android kelas menengah
berukuran 360–430 px. Ia tidak mau memikirkan jaringan, dan takut harus mengetik ulang.

| Kelompok | Kebutuhan di ponsel | Rilis |
| -------- | ------------------- | ----- |
| Petugas (`OPS_MAHASISWA`) | Tugas, catat harga luring, foto, status kiriman, kinerja | 1 |
| Koordinator (`OPS_KOORDINATOR`) | Mencatat harga seperti petugas. Validasi dan pembuatan tugas tetap di web | 1 |
| Pimpinan dan analis | Dashboard, peringatan, prediksi | 2 |

Menu dibentuk dari `izin` di `GET /v1/auth/me`, bukan dari nama peran. Akun tanpa `harga.input` dan `tugas.lihat_sendiri` hanya melihat
Profil, dengan penjelasan bahwa pencatatan tidak tersedia untuknya.

**Di luar rilis 1:** layar pimpinan dan analis, validasi harga, harga `GROSIR` (server menolaknya), pelacakan lokasi di latar, mode gelap,
web Flutter, serta bahasa selain Indonesia. Tablet tidak dirancang khusus: isi dibatasi 448 px di tengah.

### 2.1 Fitur dan endpoint

| #   | Fitur | Layar | Endpoint | Saat luring |
| --- | ----- | ----- | -------- | ----------- |
| F1  | Mulai dan versi | Splash dan Perbarui Aplikasi (Usulan, §7.17) | `app/version`, `auth/refresh` | Masuk dengan cache |
| F2  | Masuk | §7.1, §7.2, §7.17 | `auth/login`, `mfa/validate`, `forgot-password`, `reset-password`, `aktivasi`, `sso/*` | Tidak bisa |
| F3  | Sinkron awal | §7.17 | `lapangan/acuan`, `tugas/saya`, `kode-etik` | Cache |
| F4  | Tugas | §7.3, §7.4 | `tugas/saya`, `tugas/{id}`, `tugas/bulk` | Cache; tandai selesai masuk antrean |
| F5  | Catat harga | §7.5–§7.8 | `sync/batch`, `harga/{id}/foto` | Penuh |
| F6  | Kode etik | §7.9, §7.15 | `kode-etik`, `kode-etik/setuju` | Masuk antrean |
| F7  | Pusat sinkronisasi | §7.10 | `sync/batch`, `sync/cek` | Antrean terlihat |
| F8  | Konflik | §7.13 | `PATCH harga/{id}`, `harga/{id}/catatan` | Masuk antrean |
| F9  | Riwayat | §7.11, §7.12 | `harga/saya`, `harga/{id}`, `riwayat`, `versi`, `lineage` | Cache halaman terakhir |
| F10 | Profil dan keamanan | §7.14–§7.16 | `auth/me`, `change-password`, `mfa/*`, `logout`, `logout-all` | Baca cache |
| F11 | Perangkat | §7.15 | `auth/sessions*`, `riwayat-sesi`, `aktivitas` | Tidak bisa |
| F12 | Kinerja | §7.14 | `lapangan/kinerja` | Cache dengan waktu data |
| F13 | Notifikasi | Izin, buka dari notifikasi | `devices/push-token` | — |

### 2.2 Aturan bisnis yang tetap

- **Simpan selalu ke ponsel dulu**, juga saat daring. Konfirmasi muncul begitu entri dan fotonya ada di penyimpanan lokal.
- **Status jujur.** Setiap yang gagal menyebut alasan dan tindakan berikutnya. "Harga terkirim" hanya tampil setelah server menjawab (KD6).
- **Data lama diberi waktu.** Data dari cache menampilkan "Diperbarui …" dengan waktu server.
- **Pembanding.** Median dari acuan. Batas nada: −8, −3, +3, +7, +12%. Tanpa median, tidak ada pembanding.
- **Lokasi.** Aplikasi menghitung jarak dan memberi peringatan bila di luar radius, tetapi tidak melarang. Server yang menentukan.
  Lokasi tiruan dikirim sebagai `sumber_lokasi: simulasi`, tidak disembunyikan.
- **Jam.** Bila server menolak dengan `WAKTU_MASA_DEPAN`, petugas diminta memperbaiki jam ponsel. Entrinya tetap ada.
- **Wajib perbarui** (426 atau `force_update`) memblokir layar lain, tetapi antrean tidak dihapus. `store_url: null` menyembunyikan tombol.
- **Pemisahan tugas.** Petugas tidak memvalidasi harganya sendiri. Aplikasi tidak menampilkan nama petugas pembanding.

## 3. Prinsip pengalaman [BARU]

| Prinsip | Artinya di layar | Yang dilarang |
| ------- | ---------------- | ------------- |
| Input dulu, internet belakangan | Tombol simpan selalu aktif; hanya labelnya berubah: "Kirim harga" atau "Simpan ke perangkat" | Spinner yang menahan petugas karena jaringan |
| Satu tangan | Keypad, tombol utama, dan nav ada di separuh bawah. Detail dibuka sebagai sheet | Aksi penting hanya di pojok atas |
| Tidak pernah kehilangan data | Jumlah yang belum terkirim terlihat di pil, badge, dan sheet Keluar | Menghapus entri tanpa menyebut jumlahnya |
| Setiap gerak menjawab aksi | Animasi hanya setelah ketukan atau perubahan status (§9) | Gerak hiasan yang berulang |

## 4. Design system dan token [DIREVISI]

Gaya "Clean Clinical" versi lembut: kanvas abu sangat muda, kartu putih, aksi utama hampir hitam, aksen teal. Aplikasi memakai token sendiri;
[Garda Design System](arch/DESIGN-SYSTEM.md) tetap acuan web. Tidak ada nilai warna atau ukuran yang ditulis langsung di widget.

### 4.1 Warna

| Token | Hex | Dipakai untuk | Flutter |
| ----- | --- | ------------- | ------- |
| `canvas` | `#f5f7f8` | Latar layar | `scaffoldBackgroundColor` |
| `surface` | `#ffffff` | Kartu, sheet, nav, keypad | `ColorScheme.surface` |
| `fill` | `#f8f9fa` | Kotak di dalam sheet, tombol Ganti | `AppColors.fill` |
| `fillStrong` | `#f3f4f6` | Kolom terkunci, tombol netral | `AppColors.fillStrong` |
| `segment` | `#eaecef` | Latar segmented, pil Offline | `AppColors.segment` |
| `track` | `#f1f3f5` | Dasar progress bar, tombol "000" dan hapus | `AppColors.track` |
| `border` | `#eceef1` | Garis kartu 1 px | `ColorScheme.outlineVariant` |
| `fieldBorder` | `#d1d5db` | Kolom isian, handle, sakelar mati | `ColorScheme.outline` |
| `text` | `#111827` | Teks utama | `ColorScheme.onSurface` |
| `textMedium` | `#4b5563` | Teks sekunder di atas `segment` dan `fillStrong`, tombol nonaktif | `AppColors.textMedium` |
| `textMuted` | `#6b7280` | Keterangan di atas putih | `ColorScheme.onSurfaceVariant` |
| `primary` / teksnya | `#18181b` / `#fafafa` | Tombol utama, tab aktif, chip aktif | `ColorScheme.primary` / `onPrimary` |
| `accent` | `#0d9488` | Progress, caret, cincin fokus, sakelar. **Bukan teks** | `ColorScheme.secondary` |
| `accentInk` / `accentSoft` | `#0f766e` / `#f0fdfa` | Teks aksen / latarnya | `onSecondaryContainer` / `secondaryContainer` |
| `avatar` | `#134e4a` | Kotak inisial di Profil | `AppColors.avatar` |
| `danger` / `dangerInk` | `#dc2626` / `#b91c1c` | Destruktif / teksnya | `ColorScheme.error` / `onErrorContainer` |
| `disabled` | `#e5e7eb` | Latar tombol nonaktif, dengan `textMedium` | `AppColors.disabled` |
| `scrim` | `rgba(12,13,16,.42)` | Latar gelap di belakang sheet | `barrierColor` |

**Nada pil** (`AppTones`, `ThemeExtension`): latar lembut, tinta, dan titik 6 px.

| Nada | Lembut | Tinta | Titik | Kontras tinta |
| ---- | ------ | ----- | ----- | ------------- |
| `success` (hijau) | `#ecfdf5` | `#047857` | `#10b981` | 5,21 |
| `warning` (amber) | `#fffbeb` | `#b45309` | `#f59e0b` | 4,84 |
| `danger` (merah) | `#fef2f2` | `#b91c1c` | `#ef4444` | 5,91 |
| `accent` (teal) | `#f0fdfa` | `#0f766e` | `#0d9488` | 5,25 |
| `neutral` (abu) | `#f3f4f6` | `#4b5563` | `#b5bac3` | 6,87 |
| `info` (biru) | `#eff6ff` | `#1d4ed8` | `#3b82f6` | 6,16 |

Tinta ini lebih gelap daripada token web. Tinta web untuk normal, waspada, dan defisit hanya 3,58, 3,07, dan 4,41, jadi tidak dipakai di sini.

**Nada selisih median** (Δ = harga saya terhadap median):

| Δ | Label | Latar | Teks |
| - | ----- | ----- | ---- |
| ≤ −8% | Turun tajam | `#dbeafe` | `#1d4ed8` |
| −8 sampai −3% | Turun | `#eff6ff` | `#2563eb` |
| −3 sampai +3% | Stabil | `#ecfdf5` | `#047857` |
| +3 sampai +7% | Naik | `#fffbeb` | `#b45309` |
| +7 sampai +12% | Naik tajam | `#fef3c7` | `#b45309` |
| > +12% | Lonjakan | `#fef2f2` | `#b91c1c` |

Batas atas termasuk ke rentangnya: +3,0% masih "Stabil".

**Koreksi kontras (KD18).** Teks < 4,5:1 di desain diganti: placeholder `#8b919c` → `#6b7280`; nominal kosong `#9ca3af` → `#6b7280`; label
kekuatan sandi `#f59e0b` dan `#ef4444` → `#b45309` dan `#b91c1c` (balok meternya tetap); keterangan `#6b7280` di atas `segment`, `fillStrong`, dan langsung di atas kanvas
(4,09, 4,39, dan 4,499) → `#4b5563`.

**Mode gelap** masuk fase 2. Token diberi nama menurut fungsi supaya nilainya bisa ditambah tanpa mengubah widget. Rilis 1 mengunci `ThemeMode.light`.

### 4.2 Tipografi

Keempat huruf berlisensi OFL dan **dibundel** di aplikasi. Tidak ada unduhan saat berjalan, karena layar pertama bisa terbuka tanpa sinyal.

| Token | Huruf, tebal, ukuran/tinggi baris | Dipakai untuk |
| ----- | --------------------------------- | ------------- |
| `price` | Plus Jakarta Sans 800, 38/1,08 ("Rp" 20, 700) | Harga di Input |
| `signInTitle` | Plus Jakarta Sans 800, 30/1,12 | "Garda Lapangan" di Masuk |
| `screenTitle` | Plus Jakarta Sans 800, 22–26/1,2 | Input 22, Riwayat 24, Verifikasi 26 |
| `sheetTitle` | Plus Jakarta Sans 800, 20/1,25 | Judul sheet, hero sinkron |
| `pageTitle` | Plus Jakarta Sans 700, 18/24 | Judul halaman push |
| `cardTitle` | Plus Jakarta Sans 700, 16/22 | Nama pasar, nama komoditas |
| `sectionTitle` | Plus Jakarta Sans 700, 14 | "Checklist komoditas" |
| `keypadDigit` | Plus Jakarta Sans 600, 20 | Tombol keypad |
| `button` | Inter 600, 15 | Tombol utama |
| `body` | Inter 400–500, 14/1,4 | Isi, baris daftar |
| `caption` | Inter 400–600, 12–13 | Keterangan, pil |
| `header` | IBM Plex Sans 600, 15/20 dan 400, 12/16 | Header Tugas, pil sinkron |
| `tabLabel` | IBM Plex Sans 500, 11/16 | Label nav |
| `code` | JetBrains Mono 500, 11–12 | Kode pasar dan komoditas, koordinat, ID lokal |

Judul Plus Jakarta Sans dirapatkan −0,02em (nominal −0,03em). Label "AI GARDA INFLASI", "HARI INI · 7 ENTRI", dan nama hari di Riwayat login ditulis huruf besar, renggang 0,06–0,08em; "AI GARDA INFLASI" berwarna `accentInk`.

Semua angka memakai `FontFeature.tabularFigures()`. Harga ditulis "Rp 62.500", persen "+8,8%", jam "09.31". Teks terkecil 11 px; badge 10 px
di desain dinaikkan ke 11 (Usulan, untuk keterbacaan).

### 4.3 Jarak, radius, bayangan, ikon

| Kelompok | Token → px | Flutter |
| -------- | ---------- | ------- |
| Jarak (4-pt) | `space1` 4, `space2` 8, `space3` 12, `space4` 16, `space5` 20, `space6` 24. Nilai antara di desain: 6, 10, 14, 18 | `AppDimens` |
| Tepi layar | 16; layar Masuk 24; sheet 20 | `AppDimens.screenPadding` |
| Radius kecil | 6, 8 (label kode), 12 (tombol kecil, segmen aktif), 14 (kolom, tombol kembali) | `AppDimens.radiusSmall` … |
| Radius sedang | 16 (tombol utama, kotak info), 18 (daftar di sheet, tombol Lokasi dan Foto) | `AppDimens.radiusMedium` |
| Radius besar | 20, 22 (kartu), 24 (nav, kartu identitas), 26 (keypad, hero sinkron), 28 (sudut atas sheet) | `AppDimens.radiusLarge` … |
| Radius penuh | 999 (pil, chip, avatar) | `StadiumBorder` |
| Bayangan kartu | `0 1px 2px rgba(16,24,40,.04)` | `AppDimens.cardShadow` |
| Bayangan kartu utama | Ditambah `0 12px 28px -18px rgba(16,24,40,.14)`: header, kartu progres, kartu harga, identitas, hero sinkron | `AppDimens.heroShadow` |
| Garis berwarna | Hijau `#d1fae5`, teal `#ccfbf1`, amber `#fde68a`, merah `#fecaca` untuk kartu dan tombol bernada; putus-putus 1,5 px untuk lingkaran "belum diisi" dan "Unggah galeri" (`#99f6e4`) | `AppTones.border` |
| Bayangan melayang | `0 12px 32px -8px rgba(16,24,40,.16)`: nav, sheet, toast, keypad | `AppDimens.floatingShadow` |
| Ikon | Lucide outline, garis 1,8–2, ukuran 16 dan 20 | `lucide_icons_flutter` |

Token dipasang sebagai `ThemeData` ditambah `ThemeExtension` `AppColors`, `AppTextStyles` (§4.2), dan `AppTones`. `AppDimens` (jarak, radius, bayangan) dan `AppMotion` (§9) sama di semua tema, jadi berupa konstanta.

## 5. Arsitektur informasi dan navigasi [BARU]

```mermaid
flowchart TB
  M["Masuk"] --> O["Verifikasi 2 langkah"] --> T
  M --> T
  subgraph TAB["Tab, nav melayang"]
    T["Tugas"]
    I["Input"]
    R["Riwayat"]
    P["Profil"]
  end
  T -- sheet --> DT["Detail tugas"] --> I
  I -- sheet --> L["Lokasi"] & F["Foto bukti"] & K["Pilih komoditas"] & E["Setujui kode etik dulu"]
  R -- sheet --> DK["Detail kiriman"]
  DK -- push --> C["Perlu dicek"]
  R -- push --> C
  C --> I
  T -- push --> S["Sinkronisasi"]
  R -- push --> S
  P -- push --> S & EP["Edit profil"] & GS["Ganti kata sandi"] & V["Verifikasi 2 langkah"] & KS["Kunci sidik jari"] & PS["Perangkat & sesi"] & RL["Riwayat login"] & KE["Kode etik pencacah"]
  V -- push --> AA["Atur autentikator"]
  V -- sheet --> NV["Nonaktifkan 2 langkah?"]
  P -- sheet --> X["Keluar dari akun?"]
```

| Pola | Kapan | Aturan |
| ---- | ----- | ------ |
| Tab | Empat tujuan utama | Nav hanya tampil di layar tab tanpa push. Pindah tab menghapus tumpukan push. Posisi gulir tiap tab disimpan (Usulan) |
| Push | Tugas yang butuh satu layar penuh | Geser dari kanan. Tombol kembali 44×44 di kiri atas. Tombol dan gestur kembali sistem berlaku |
| Sheet | Detail dan aksi cepat tanpa meninggalkan konteks | Paling tinggi 90% layar. Tutup dengan handle, ketuk tirai, geser turun, atau tombol kembali sistem. Satu sheet pada satu waktu |

- Mengetuk tab Input membuka komoditas yang terakhir dipilih, atau komoditas pertama yang belum diisi bila yang terakhir sudah tercatat.
- Tombol kembali sistem di tab selain Tugas kembali ke Tugas; di Tugas menutup aplikasi (Usulan).

**Tautan (KD16).** Notifikasi dibuka dari data push di dalam aplikasi, tanpa skema `gardalapangan://`. Hanya dua tautan `https` terverifikasi yang diterima.

| Pemicu | Tujuan |
| ------ | ------ |
| `TUGAS_BARU`, `TUGAS_TENGGAT` | Tugas, lalu sheet Detail tugas |
| `HARGA_DITOLAK` | Riwayat "Di server", disaring Ditolak (KD28) |
| `HARGA_KONFLIK` | Perlu dicek |
| `KODE_ETIK_BARU` | Kode etik pencacah |
| `https://<PUBLIC_HOST>/reset-password`, `/aktivasi` | Atur ulang sandi, aktivasi (§7.17) |

## 6. Alur pengguna [DIREVISI]

### 6.1 Masuk dan verifikasi

```mermaid
flowchart LR
  A["Masuk"] --> B{"auth/login"}
  B -- "salah" --> A1["Pesan inline, guncang"] --> A
  B -- "perlu 2FA" --> C["6 digit atau kode cadangan"] --> D{"mfa/validate"}
  D -- "salah" --> C
  D -- "waktu habis" --> A
  B -- "sesi" --> W{"Ada kewajiban?"}
  D -- "sesi" --> W
  W -- "ganti sandi, aktifkan 2FA" --> G["Layar terkait"] --> S
  W -- "tidak" --> S["Sinkron awal"] --> T["Tugas, toast sapaan"]
```

### 6.2 Dari tugas sampai tersinkron

```mermaid
flowchart TB
  T["Ketuk kartu tugas"] --> D["Sheet Detail tugas"] --> M["Mulai isi"] --> I["Input: harga, lokasi, foto"]
  I --> V{"Harga terisi?"}
  V -- tidak --> G["Guncang, 'Masukkan harga dulu'"] --> I
  V -- ya --> E{"Kode etik disetujui?"}
  E -- belum --> KE["Setuju & simpan harga"] --> SL
  E -- sudah --> SL["Tersimpan di ponsel"]
  SL --> N["Kembali ke Tugas, sheet terbuka: Isi berikutnya"]
  SL --> J{"Ada sinyal?"}
  J -- tidak --> Q["Antrean, toast 'Tersimpan di HP'"] -- "sinyal kembali" --> K
  J -- ya --> K{"Jawaban server"}
  K -- "201, 200" --> F["Foto diunggah"] --> W["Menunggu validasi"]
  K -- "409" --> C["Perlu dicek"]
  K -- "4xx lain" --> P["Ditolak kirim, dengan alasan"]
  K -- "putus, 429, 5xx" --> Q
```

### 6.3 Alur lain

| Alur | Langkah |
| ---- | ------- |
| Foto gagal | Harga sudah "Menunggu validasi" → pil antrean "Foto gagal" → ketuk entri → "Ulangi upload foto" → "Foto berhasil diunggah". Tanpa sinyal: "Butuh sinyal untuk mengunggah foto" |
| Konflik 409 | Entri tersimpan di server sebagai `KONFLIK` → kartu "N harga perlu dicek" di Riwayat → bandingkan → "Kirim dengan catatan" atau "Ubah harga saya" → "Menunggu validasi" |
| Harga ditolak validator | Push `HARGA_DITOLAK` → Riwayat → Detail kiriman dengan "Alasan penolakan" → "Catat ulang" (Usulan, KD27) → Input terisi, entri baru dengan `local_id` baru |
| Keamanan akun | Profil → Riwayat login → "Ada yang tidak Anda kenali? Cabut sesi lain" → Perangkat & sesi → "Cabut" → Ganti kata sandi |
| Keluar dengan antrean | Profil → Keluar → jumlah entri disebut → "Sinkron dulu, lalu keluar" membuka Sinkronisasi, lalu keluar otomatis setelah kosong. Bila masih ada sisa, tetap di Sinkronisasi (Usulan) |
| Sesi habis saat antrean berisi | Masuk dibuka → masuk lagi dengan akun yang sama → antrean dilanjutkan. Antrean tidak pernah dihapus karena sesi habis |

## 7. Spesifikasi layar dan sheet [BARU]

Aturan yang berlaku untuk semua layar, supaya tidak diulang:

- **Memuat.** Desain tidak menggambar keadaan memuat. Usulan: kerangka berbentuk kartu aslinya, warna `track`, berkilau 1,4 detik, dan baru
  muncul setelah 300 ms. Bila cache ada, cache langsung tampil tanpa kerangka.
- **Galat tanpa cache.** Usulan: kartu putih berisi pesan dari §12 dan tombol sekunder "Coba lagi".
- **Data cache.** Baris "Diperbarui 09.12" gaya `caption` di bawah judul bila datanya lebih tua dari 15 menit atau ponsel luring (Usulan).
- **Tombol utama:** tinggi 52, radius 16, `primary`. **Nonaktif:** `disabled` dengan `textMedium`; tetap bisa diketuk dan menjawab dengan toast alasan.
  **Mengirim:** label diganti spinner 20 px, lebar tetap, ketukan kedua diabaikan (Usulan).
- **Kolom isian:** tinggi 48, radius 14, garis `fieldBorder`, label di atas 13/18, fokus garis `accent` 1,5 px dengan cincin 4 px `rgba(13,148,136,.14)`.
- **Halaman push:** jarak atas area aman + 8, tepi 16, tombol kembali 44×44 radius 14 putih, judul `pageTitle`, jarak antarkartu 14.
- **Sheet:** radius atas 28, handle 40×5 `fieldBorder` dalam area sentuh 72×26, isi bertepi 20.

### 7.1 Masuk

**Tujuan.** Masuk dengan akun yang dibuat koordinator, atau membuka aplikasi yang terkunci.

**Anatomi, atas ke bawah.** Logo · "AI Garda Inflasi" (Inter 600, 12) · "Garda Lapangan" (`signInTitle`) · "Catat harga pasar dengan cepat, bahkan tanpa sinyal." ·
kartu radius 24, isi 20: kolom "Email", kolom "Kata sandi" (placeholder "Masukkan kata sandi") dengan tautan "Lupa kata sandi?" di kanan labelnya, pesan galat, tombol "Masuk", garis "atau", tombol putih
50 px "Masuk dengan Google" · pil teal 48 px "Buka dengan sidik jari" · "Petugas baru? **Aktifkan kode undangan**" · kaki "FMIPA USK × Kanwil DJPb Aceh".

| State | Tampilan |
| ----- | -------- |
| Awal | Email terakhir terisi; sandi selalu kosong |
| Kosong saat dikirim | "Isi email dan kata sandi terlebih dulu." inline, kartu berguncang |
| Mengirim | Tombol Masuk menjadi spinner |
| Ditolak | "Email atau kata sandi salah." inline, guncang, sandi dikosongkan |
| Terkunci (423) | Pesan ditambah hitung mundur dari `Retry-After`; tombol nonaktif |
| Luring | "Belum ada sinyal. Masuk pertama kali butuh jaringan." inline (Usulan) |
| Google tidak tersedia | Tombol dan garis "atau" disembunyikan: `sso/status` = `false`, atau iOS (K8) |
| Aplikasi terkunci | Sesi masih ada: pil "Buka dengan sidik jari" tampil dan dipanggil otomatis sekali. Tanpa sesi: pil disembunyikan (KD4) |

| Aksi | Hasil | Endpoint |
| ---- | ----- | -------- |
| "Masuk" | Verifikasi 2 langkah, layar kewajiban, atau Tugas dengan toast "Halo, Aulia. Selamat bertugas!" | `POST auth/login` |
| "Masuk dengan Google" | Toast "Membuka Google di browser aman…", lalu sama seperti di atas | `sso/google/mobile/mulai`, `sso/google/mobile` |
| "Lupa kata sandi?" | Minta tautan; toast "Bila email terdaftar, tautan atur ulang sudah dikirim." (KD15) | `POST auth/forgot-password` |
| "Buka dengan sidik jari" | "Sidik jari dikenali", aplikasi terbuka | Lokal |
| "Aktifkan kode undangan" | Toast "Buka tautan undangan dari email koordinator" | — |

**Validasi.** Email berformat benar; sandi tidak kosong. Kekuatan sandi tidak diperiksa di sini.
**Aksesibilitas.** Pesan galat diumumkan sebagai *live region*; isi otomatis pengelola sandi aktif; ikon mata pada sandi berlabel "Tampilkan kata sandi" (Usulan).
**Diterima bila** pesan salah sandi tidak membedakan email yang terdaftar, dan sandi tidak tersisa di layar setelah kembali dari 2FA.

### 7.2 Verifikasi 2 langkah

**Anatomi.** Tombol kembali · kotak ikon perisai 64, radius 22, teal · "Verifikasi 2 langkah" (26) · "Masukkan 6 digit dari aplikasi autentikator untuk aulia@contoh.go.id." · 6 kotak OTP tinggi 56,
radius 16, angka 24 · tautan "Pakai kode cadangan" di kiri · tombol "Verifikasi" menempel di bawah layar, naik bersama keyboard.

| State | Tampilan |
| ----- | -------- |
| Mengetik | Kotak aktif bergaris `accent` 1,5 px dan bercincin teal; lainnya bergaris `fieldBorder` |
| < 6 digit | Tombol nonaktif; diketuk: guncang dan "Kode harus 6 digit" |
| Kode salah | "Kode salah. Coba kode terbaru.", guncang, kotak dikosongkan |
| Waktu habis | Kembali ke Masuk dengan "Waktu verifikasi habis. Masuk lagi." |
| Kode cadangan | Kotak OTP diganti satu kolom teks; tautan menjadi "Pakai kode autentikator" (Usulan: kode cadangan bukan 6 digit, jadi tidak muat di kotak OTP) |

"Verifikasi" memanggil `POST auth/mfa/validate` dengan `code` atau `backup_code`. **Aksesibilitas:** satu kolom bagi pembaca layar, "Kode 6 digit"; tempel dan isi otomatis kode didukung.
**Diterima bila** kode yang sudah dipakai ditolak dengan pesan di atas (L10).

### 7.3 Tugas

**Tujuan.** Melihat apa yang harus dicatat hari ini dan apakah datanya sudah terkirim.

**Anatomi.** Tepi 16, jarak 14, ruang bawah 124 untuk nav:

1. Header melayang 60 px, radius 20: logo, "Halo, Aulia" (`header`), wilayah ("Kota Banda Aceh"), pil sinkron 36 px (§10.1), avatar 40 px berisi inisial.
2. Banner luring, hanya saat luring: latar `primary`, radius 18, ikon awan dicoret teal, "Anda sedang offline", "Tetap isi harga seperti biasa. 3 entri tersimpan aman di HP dan terkirim otomatis saat sinyal
   kembali." Tanpa antrean: "Tetap isi harga seperti biasa. Semua data sebelumnya sudah terkirim."
3. Kartu progres radius 22: ring persen (`accent` di atas `accentSoft`), "Target hari ini · Sen, 21 Des", "9 / 14 komoditas", "3 tugas aktif · terdekat 11.00".
4. Chip filter 36 px, bergeser mendatar: Semua, Berjalan, Belum, Terlambat, Selesai, masing-masing dengan jumlah. Aktif: `primary`; lainnya putih bergaris.
5. "Tugas dari koordinator" dan "Geser untuk melihat semua", lalu kartu tugas radius 22: nama pasar, "BNA-PNY · Harga eceran" (`kode`), pil status 26 px, progress bar 8 px, "5/8 komoditas", tenggat.

| Status | Nada | Bar | Teks tenggat |
| ------ | ---- | --- | ------------ |
| Belum | `neutral` | `#b5bac3` | "Tenggat 14.00" |
| Berjalan | `accent` | `accent` | "Tenggat 11.00" |
| Terlambat | `danger` | `#ef4444` | "Lewat tenggat 09.00", `dangerInk` |
| Selesai | `success` | `#10b981` | "Tuntas" |

| State | Tampilan |
| ----- | -------- |
| Filter kosong | "Tidak ada tugas dengan status ini." |
| Tidak ada tugas sama sekali | Ringkasan "0 / 0 komoditas" dan chip filter tetap ada; daftarnya "Belum ada tugas dari koordinator." dengan tombol "Catat harga" ke Input. Akun tanpa `harga.input`: tanpa tombol |
| Tenggat hari lain | Tanggal ikut ditulis: "Tenggat Sel, 22 Des 14.00" (Usulan) |

**Aksi.** Kartu → sheet Detail tugas. Pil sinkron → Sinkronisasi. Avatar → tab Profil. Tarik ke bawah → muat ulang `GET lapangan/tugas/saya` (Usulan; perilaku PRD lama).
**Aturan.** Kemajuan menghitung entri server ditambah entri lokal, tanpa ganda. `TERLAMBAT` dihitung dari tenggat saat dibaca. Urutan: terlambat, lalu tenggat terdekat.
"Target hari ini" menghitung semua tugas yang belum selesai ditambah yang selesai dengan tenggat hari ini. "Terdekat" hanya tenggat yang belum lewat.
**Aksesibilitas.** Satu kartu satu label: "Pasar Peunayong, berjalan, 5 dari 8 komoditas, tenggat 11.00". Chip menyebut "terpilih".
**Diterima bila** tiga harga luring menambah kemajuan tiga dan tetap tiga setelah terkirim.

### 7.4 Sheet Detail tugas

**Anatomi.** Nama pasar (`screenTitle` 22), "BNA-PNY · Eceran · s.d. 11.00", pil status · dua kotak sejajar radius 16: "Progres" (`fill`, angka 20, bar 6 px) dan "Geofence pasar" (teal, koordinat mono, "Radius 500 m" dari
`radius_m`) · "Checklist komoditas" dan "3 belum diisi" · daftar radius 18, yang belum diisi di atas · tombol utama.

| Baris | Kiri | Keterangan | Kanan |
| ----- | ---- | ---------- | ----- |
| Belum diisi | Lingkaran putus-putus 26 px | "Belum diisi · per kg" | Tombol teal 34 px "Mulai isi" |
| Di ponsel | Centang teal | "Tersimpan di HP · belum terkirim" | "Rp 36.000" |
| Foto tertinggal | Centang teal | "Terkirim · foto belum terunggah" | Harga |
| Di server | Centang teal | Label pil status, dengan warna tintanya | Harga |

Harga pada checklist tidak ada di `tugas/{id}`. SDK mengisinya dari entri lokal, lalu dari cache Riwayat lewat `harga_id`; bila keduanya tidak ada, kolomnya "Terisi" (Usulan, KD21).

| Aksi | Hasil |
| ---- | ----- |
| "Mulai isi" | Sheet turun, Input terbuka dengan pasar, tipe, dan komoditas itu |
| Harga | Sheet Detail kiriman |
| "Isi berikutnya: Cabai Merah Keriting" | Input untuk komoditas pertama yang belum diisi |
| "Tandai tugas selesai" | Hanya bila semua terisi. `POST tugas/bulk`, toast "Pasar Peunayong ditandai selesai". Luring: masuk antrean setelah harganya |

Bila server melewati tugas dengan `BELUM_LENGKAP`, tugas kembali Berjalan dan toast menyebut alasannya.
**Diterima bila** komoditas `DITOLAK` tampil merah "Ditolak" dan bisa dicatat ulang.

### 7.5 Input harga

**Tujuan.** Satu harga dalam ≤ 20 detik, **tanpa scroll**.

**Anatomi pada 390×844** (posisi terukur di prototipe):

| y (px) | Elemen |
| ------ | ------ |
| 52–96 | "Input harga" (`screenTitle` 22), "Pasar Peunayong · komoditas 6 dari 8"; pil jaringan 32 px: "Offline", "Online · Wi-Fi", "Online · 4G" |
| 104–284 | Kartu harga, radius 22: nama komoditas, "CBM-KRT · per kg", tombol "Ganti" 34 px; "Rp" dan nominal 38 px dengan caret teal 2×32 berkedip; baris median radius 12 bernada §4.1; satu baris catatan |
| 294–358 | Dua tombol 64 px, radius 18, sejajar: "Lokasi" dan "Foto bukti", kotak ikon 40 px. Garisnya mengikuti state: hijau, amber, atau merah (§4.3) |
| 368–383 | Keterangan simpan |
| 445–746 | Keypad melayang, radius 26: handle 22 px, tombol 1–9, 000, 0, hapus (3×4, 46 px, jarak 6), tombol simpan 50 px |
| 754–822 | Nav 68 px, 22 px dari bawah |

| Bagian | State → copy |
| ------ | ------------ |
| Nominal | Kosong: "0" redup dan "Ketik harga" di baris median. Terisi: "68.000" |
| Baris median | "Median 7 hari **Rp 62.500**" dan "+8,8% · Naik tajam". Median kabupaten: "Median 7 hari kabupaten". Tanpa median: "Belum ada pembanding", latar `fill` (dua yang terakhir Usulan) |
| Catatan, paling banyak satu | \|Δ\| ≥ 7%: "Jauh dari median, periksa lagi sebelum kirim." (`#92400e`). Selain itu, bila sudah dicatat: "Sudah tercatat Rp 42.000 pukul 09.12 · simpan untuk mengganti" (teal) |
| Lokasi | "Mencari GPS…" · "Di area · ±8 m" (hijau) · "Di luar · 1,2 km" (merah) · "Ketuk untuk ambil" |
| Foto bukti | "Belum ada · ketuk" (amber) · "Mengompres…" · thumbnail dan "JPEG · 0,42 MB" (hijau) |
| Tombol simpan | Daring: "Kirim harga", ikon kirim. Luring: "Simpan ke perangkat", ikon disket |
| Keterangan | Daring: "Harga dikirim dulu, foto menyusul di latar belakang". Luring: "Terkirim otomatis begitu ada sinyal" |

| Aksi | Hasil |
| ---- | ----- |
| Angka, "000", hapus | Paling banyak 9 digit, nol di depan dibuang, nada median berubah seketika. Tahan hapus: kosongkan (Usulan) |
| "Ganti" | Sheet Pilih komoditas |
| "Lokasi", "Foto bukti" | Sheet Lokasi, sheet Foto bukti. GPS sudah dicari sejak layar dibuka |
| Handle keypad | Keypad turun, diganti pil hitam 56 px "Keypad" di kanan bawah. **Tombol simpan ikut turun**, jadi untuk menyimpan keypad dibuka lagi |
| "Kirim harga" / "Simpan ke perangkat" | Tulis lokal → toast → Tugas → 380 ms kemudian sheet Detail tugas. Bila sudah pernah tercatat, lihat di bawah |

**Toast simpan.** Luring: "Tersimpan di HP · dikirim otomatis saat online". Daring: menunggu jawaban server paling lama 3 detik tanpa menahan layar, lalu "Harga terkirim · menunggu validasi"; lewat dari itu, teks luring yang dipakai (KD6).

**Mengganti harga yang sudah tercatat (KD13).** Belum terkirim: entri lokal diubah. Sudah terkirim dan belum diputuskan: `PATCH harga/{id}` dengan `If-Match`. Sudah divalidasi, dipublikasi, atau ditolak: harga tidak bisa diganti; "Harga sudah
divalidasi, jadi tidak bisa diubah." Yang ditolak dicatat sebagai entri baru.

**Validasi.** Kosong: guncang dan "Masukkan harga dulu". Di atas Rp 100.000.000: "Harga paling tinggi Rp 100.000.000" (Usulan; batas server). Foto dan lokasi tidak wajib. Di luar area tetap boleh disimpan. Tanpa GPS, koordinat dikirim kosong, **bukan** titik
pusat pasar seperti di prototipe (KD12).

**Muat tanpa scroll di 360×740 (KD17).** Dengan ukuran asli, keypad mulai di y = 341 pada tinggi 740 dan menutupi 17 px tombol Lokasi dan Foto. Usulan **mode ringkas**, aktif bila tinggi di antara area aman sistem < 748:

| Urutan | Penghematan | Px |
| ------ | ----------- | -- |
| 1 | Keterangan simpan disembunyikan | 25 |
| 2 | Jarak nav ke bawah 22 → 8 | 14 |
| 3 | Handle keypad 22 → 12, jarak antarblok 10 → 6 | 22 |
| 4 | Nominal 38 → 32, jarak tombol keypad 6 → 4, tombol keypad 46 → 44 | 24 |

Kebutuhan tinggi turun dari 748 ke 663. Layar 360×740 dengan status bar 24 dan navigasi tiga tombol 48 menyisakan 668, jadi muat dengan sisa 5 px. Angka ini hitungan dari ukuran prototipe dan harus dibuktikan lewat uji golden. Bila tetap tidak muat (teks diperbesar), keypad
mulai ciut supaya Lokasi dan Foto terlihat, dan saat dibuka boleh menutupinya. Tombol simpan selalu tampil bersama keypad.

**Aksesibilitas.** Tombol hapus berlabel "Hapus angka". Nominal dibacakan setelah jeda 500 ms. Nada median selalu disertai katanya, bukan warna saja.
**Diterima bila** 0 scroll di 360×740 dan 430×932; simpan p95 ≤ 200 ms; ketuk simpan dua kali cepat menghasilkan satu entri; mode pesawat dan mati paksa tidak menghilangkan entri (L1).

### 7.6 Sheet Lokasi

**Anatomi.** "Lokasi pencatatan", "Pasar Peunayong · geofence 500 m", tombol perbarui 40 px · peta mini 180 px, radius 18 · chip 30 px: koordinat mono di atas `primary`, "±8 m", pil area, "Simulasi" (biru) · "120 m dari titik pusat" dan
"Buka di peta ↗" · "Gunakan lokasi ini".

**Peta mini** adalah gambar skematis, bukan peta sungguhan: latar `#eef4f3` berpetak 24 px `#e0ebe9`, dua garis jalan putih, lingkaran geofence 204 px `rgba(13,148,136,.10)` bergaris putus-putus `accent` 1,5 px, titik pusat 10 px `accentInk` "Titik pusat pasar" (pindah ke atas titik bila posisi petugas menutupinya, Usulan), dan titik posisi 18 px yang berdenyut, biru `#2563eb` di dalam atau merah
`#dc2626` di luar. Digambar dengan `CustomPainter`, jadi berfungsi tanpa sinyal dan tanpa SDK peta. Skalanya mengikuti `radius_m` (KD11); titik di luar bingkai ditahan di tepi.

| State | Tampilan |
| ----- | -------- |
| Mencari | Tirai di atas peta, "Mencari titik GPS…"; paling lama 15 detik (Usulan) |
| Di dalam / di luar | "Di area pasar" / "Di luar area · 1,2 km" |
| Gagal atau GPS mati | "GPS belum mendapat titik. Coba di tempat terbuka." dan tombol perbarui (Usulan) |
| Izin ditolak | §11.1 |
| Lokasi tiruan terdeteksi | Chip "Simulasi" |

**Aksi.** Perbarui → cari ulang. "Buka di peta ↗" → aplikasi peta dengan koordinat itu; hanya atas ketukan petugas. "Gunakan lokasi ini" → sheet tertutup, tombol Lokasi diperbarui. Tidak ada endpoint; `akurasi_m` dan `sumber_lokasi` ikut saat entri dikirim.
**Aksesibilitas.** Peta satu label: "Posisi Anda 120 meter dari titik pusat, di area pasar". **Diterima bila** hasil di tepi radius sama dengan server.

### 7.7 Sheet Foto bukti

**Belum ada foto.** "Foto bukti", "Dikompres otomatis < 1 MB" · dua kotak 140 px radius 20: "Ambil foto / Kamera belakang" (`primary`) dan "Unggah galeri / JPEG, PNG, WebP" (teal bergaris putus-putus) · "Pastikan label harga terbaca jelas. Foto dikirim terpisah setelah harga tersimpan,
jadi aman saat sinyal lemah."

**Sudah ada foto.** Pratinjau 240 px radius 18 dengan dua label gelap: "JPEG · 0,42 MB (asli 3,8 MB)" dan koordinat · "Ambil ulang" dan "Hapus foto" 46 px · "Pakai foto ini".

| Kejadian | Umpan balik |
| -------- | ----------- |
| Mengompres | Kotak 200 px "Mengompres foto…" |
| Selesai | Toast "Foto siap · dikompres 0,42 MB" |
| Format lain | "Format harus JPEG, PNG, atau WebP" |
| Berkas rusak | "Gambar tidak bisa dibaca" |
| Dihapus | "Foto dihapus" |

Koordinat hanya tampil di layar, tidak dicetak ke gambar. **Diterima bila** foto 12 MP menjadi tegak, < 1 MB, dan tanpa EXIF; menutup sheet tanpa "Pakai foto ini" tetap menyimpan foto, seperti di prototipe.

### 7.8 Sheet Pilih komoditas

"Pilih komoditas" · chip pasar 34 px bergeser mendatar · daftar radius 18: nama, "CBM-KRT · per kg", dan status "Dipilih" (teal, latar `accentSoft`), harga, atau "Belum". Memilih menutup sheet dan mengosongkan nominal; pasar berbeda memicu pencarian GPS ulang. Foto yang sudah diambil
dibuang bila komoditas berganti (Usulan, supaya foto cabai tidak terkirim untuk beras; prototipe mempertahankannya).
Tanpa tugas, chip berisi pasar kabupaten petugas dari acuan (Usulan). Kosong: "Data pasar belum diunduh. Sambungkan ke internet sekali." (Usulan).
**Diterima bila** hanya komoditas aktif di acuan yang tampil.

### 7.9 Sheet Setujui kode etik dulu

Muncul saat simpan pertama untuk setiap versi. Ikon dokumen 52 px · "Setujui kode etik dulu" · "Sekali per versi (v1.0), sebelum kiriman harga pertama." · butir ringkas dalam kotak `fill` · kotak centang "Saya telah membaca dan menyetujui" · "Setuju & simpan harga".

Belum dicentang: tombol nonaktif, diketuk "Centang pernyataan persetujuan dulu". Disetujui: sheet turun, lalu **penyimpanan berlanjut otomatis** tanpa mengetik ulang. Persetujuan masuk antrean di depan harga (`POST kode-etik/setuju`). Sheet ditutup tanpa setuju: harga tetap di layar, belum
tersimpan. Butir dan versi diambil dari `GET kode-etik`, tidak ditulis di aplikasi; 404 berarti tidak ada kode etik aktif dan gerbang dilewati.
**Diterima bila** persetujuan luring terkirim lebih dulu daripada harganya (L9).

### 7.10 Sinkronisasi

**Anatomi.** Halaman push "Sinkronisasi" dengan pil jaringan 30 px · hero radius 26: ikon 52 px, judul 20, keterangan, bar 8 px, tombol 52 px · kartu dua sakelar · "Antrean di perangkat" dan "ID lokal unik, anti-duplikat" · daftar antrean. Panel "Mode demo" di prototipe **tidak** dibangun.

| State hero | Judul | Keterangan | Tombol |
| ---------- | ----- | ---------- | ------ |
| Mengirim (teal, ikon berputar) | "Mengirim 2 dari 4" | "Aman bila sinyal putus lagi" | "Sedang menyinkronkan…" |
| Luring (abu) | "4 entri tersimpan di HP" atau "Tidak ada antrean" | "Menunggu sinyal untuk dikirim" | "Sinkron sekarang" |
| Menunggu (amber) | "4 entri belum terkirim" | "Terakhir sinkron 08.42" | "Sinkron sekarang" |
| Selesai (hijau) | "Semua data terkirim" | "Terakhir sinkron 09.31", atau "Foto menunggu Wi-Fi · terakhir 09.31" | "Sinkron sekarang", netral |

Baris antrean: nama, "Rp 36.000 · a3f1…9c · 09.05 · foto" (`kode` 11), dan pil §10.2. Kosong: centang hijau, "Antrean kosong", "Semua harga dan foto sudah di server."

| Aksi | Hasil |
| ---- | ----- |
| "Sinkron sekarang" | `sync/cek`, `sync/batch`, foto. Luring: "Belum ada sinyal. Data tetap aman di HP." Kosong: "Semua data sudah terkirim". Selesai: "Semua data terkirim" |
| "Sinkron otomatis di latar belakang" (bawaan menyala) | "Sinkron otomatis aktif" atau "Sinkron otomatis mati · pakai tombol manual" |
| "Foto hanya lewat Wi-Fi" (bawaan mati) | Harga tetap dikirim lewat data seluler |
| Baris antrean | Sheet Detail kiriman (Usulan; layar statis menulis "ketuk untuk ulangi", prototipe tidak menanggapinya) |

Entri yang ditolak saat dikirim tetap di daftar dengan pil "Ditolak" dan alasannya (Usulan; desain tidak menggambarnya).
**Diterima bila** 120 entri terkirim dalam tiga batch dan angka hero naik per entri yang benar-benar dijawab server.

### 7.11 Riwayat

**Anatomi.** "Riwayat" (24) dan pil sinkron · segmented 38 px dengan jumlah: "Semua", "Di perangkat", "Di server" · kartu merah "1 harga perlu dicek" / "Bawang Merah, Peunayong berbeda dengan kiriman petugas lain", bila ada · "Hari ini · 7 entri" · daftar radius 22: thumbnail 48 px radius 14
(atau inisial berwarna), nama, "Peunayong · 09.12", tag koordinat mono berikon pin, harga, dan pil 22 px.

"Di perangkat" berarti harganya atau fotonya belum sampai ke server. Hari sebelumnya memakai kepala tanggal yang sama (Usulan). Warna inisial dipilih tetap dari enam pasangan: `#fef3c7/#b45309`, `#fee2e2/#b91c1c`, `#dcfce7/#15803d`, `#e0e7ff/#4338ca`, `#ccfbf1/#0f766e`, `#fae8ff/#a21caf`.

| State | Tampilan |
| ----- | -------- |
| Kosong | "Belum ada entri di sini." |
| Memuat halaman berikut | Tiga kerangka baris di bawah (Usulan) |
| Luring | Lokal dan cache, dengan waktu data |
| Tanpa lokasi | "Tanpa lokasi" (Usulan) |

**Aksi.** Baris → sheet Detail kiriman. Kartu merah → Perlu dicek. **Data:** `GET harga/saya` dengan `cursor`, digabung dengan entri lokal lewat `local_id`. Jumlah "Di server" hanya menghitung yang sudah dimuat; ditulis "50+" bila masih ada halaman (Usulan).
**Diterima bila** entri yang baru terkirim tidak pernah tampil ganda.

### 7.12 Sheet Detail kiriman

**Anatomi.** Foto 230 px radius 20 dengan label "Foto bukti · 0,68 MB" (selain itu bidang berwarna 200 px dengan ikon gambar dan teks: "Memuat foto…", "Foto belum terunggah", atau "Tanpa foto"; Usulan, karena desain memakai teks contoh) · nama 20, "Pasar Peunayong · 09.12", harga 22, pil · kotak merah "Alasan penolakan: …" bila ditolak · kartu "Lokasi pencatatan": chip koordinat, "±8 m", pil area, "Simulasi", "Buka di peta" · "Perjalanan data" · "localId …" (`kode` 11) · tombol sesuai state.

| Langkah | Selesai (teal) | Sekarang (amber) | Gagal (merah) | Nanti (abu) |
| ------- | -------------- | ---------------- | ------------- | ----------- |
| "Disimpan di HP" | "09.12 · ID lokal dibuat" | — | — | — |
| "Terkirim ke server" | Jam diterima (Usulan; desain menulis "Idempotency-Key = localId") | "Menunggu sinyal" | Alasan ditolak | — |
| "Foto terunggah" / "Foto belum terunggah" | "JPEG · 0,68 MB" atau "Tanpa foto" | "Ikut antrean sinkron" | "Gagal karena sinyal, bisa diulang" | — |
| "Validasi" / "Divalidasi" / "Divalidasi & dipublikasi" / "Ditolak validator" / "Perlu dicek (409)" | "Oleh validator kabupaten" | — | "Oleh validator kabupaten" | "Menunggu giliran validasi" |

| Aksi | Kapan | Hasil |
| ---- | ----- | ----- |
| "Ulangi upload foto" | Harga terkirim, foto belum | "Mengunggah foto…" → "Foto berhasil diunggah". Luring: "Butuh sinyal untuk mengunggah foto". `POST harga/{id}/foto` |
| "Bandingkan harga" | Perlu dicek | Halaman Perlu dicek |
| "Catat ulang" | Ditolak | Usulan (KD27): Input terisi harga lama, entri baru |

**Data.** `GET harga/{id}`, `/riwayat`, dan foto dengan token. Foto penuh diunduh saat sheet dibuka; thumbnail tampil lebih dulu. "Buka di peta" sama seperti §7.6.
**Diterima bila** entri orang lain dari tautan menampilkan "Data tidak ditemukan atau sudah dihapus."

### 7.13 Perlu dicek (konflik 409)

**Anatomi.** Judul "Perlu dicek", label mono "HTTP 409" (KD24) · "Bawang Merah · Pasar Peunayong" (20) · "Dalam rentang ±3 jam, petugas lain sudah mengirim harga berbeda untuk komoditas dan tipe yang sama. Tinjau sebelum dikirim." (KD24) · dua kartu sejajar: "Harga saya" bergaris teal, "Pembanding", harga 24, "09.12 · di area pasar", "08.05 ·
petugas lain" · kartu "Selisih +Rp 4.000 · +10,5%", "Median 7 hari Rp 39.500", dan garis posisi · legenda "Saya", "Pembanding", "Median" · "Catatan untuk validator" dengan placeholder "Contoh: pedagang grosir baru turun barang, harga eceran naik pagi ini" · "Kirim dengan catatan" · "Ubah harga saya".

**Garis posisi:** dari 92% nilai terkecil sampai 106% nilai terbesar di antara ketiganya. Saya: titik 16 px `accent`; pembanding: cincin 14 px; median: garis 2×18 `#9ca3af`. Tanpa median, penanda dan barisnya hilang.

| Aksi | Hasil | Endpoint |
| ---- | ----- | -------- |
| "Kirim dengan catatan" | "Dikirim dengan catatan untuk validator", status Menunggu validasi. Catatan kosong: tombol nonaktif (KD14) | `POST harga/{id}/catatan` |
| "Ubah harga saya" | Input untuk komoditas itu; simpan memakai `PATCH` | `PATCH harga/{id}` |

Keadaan lain: tidak ada konflik, "Tidak ada konflik harga. Semua aman."; lebih dari satu konflik, halaman menampilkan yang terlama lalu berikutnya setelah selesai (Usulan); `VERSI_BERUBAH`, versi terbaru dimuat dan petugas memilih lagi; `BUKAN_KONFLIK` dan `ENTRI_TERKUNCI`, status terbaru dimuat. Semua aksi bisa luring.
**Validasi.** Catatan 1–500 karakter, penghitung muncul mulai 400 (Usulan). **Aksesibilitas.** Garis posisi dibacakan sebagai kalimat selisih. **Diterima bila** L3 lulus dan tidak ada pilihan yang terpilih dari awal.

### 7.14 Profil

**Anatomi.** Kartu identitas radius 24: inisial 60 px di atas `avatar`, nama 18, "Petugas Lapangan · Kota Banda Aceh", telepon, tombol edit 44 px · "Kinerja bulan ini" dan "Desember 2026" · 4 kartu 2×2 radius 20: "Entri terkirim", "Tugas selesai", "Tepat waktu", "Lolos validasi", angka 24 dan bar 5 px · menu, baris 50 px dengan ikon 32 px.

| Menu | Catatan kanan |
| ---- | ------------- |
| "Kata sandi" | — |
| "Verifikasi 2 langkah" | "Aktif" hijau / "Mati" merah |
| "Kunci sidik jari" | "Aktif" / "Mati" |
| "Perangkat & sesi" | "3 aktif" |
| "Riwayat login & aktivitas" | — |
| "Kode etik pencacah" | "v1.0 ✓" / "Belum" amber |
| "Pusat sinkronisasi" | "4 antre" amber |
| "Keluar" | Merah `#dc2626` |

Persentase `null` ditulis "Belum ada data", bukan 0%. "Entri terkirim" tanpa bar, karena server tidak memberi target (KD21). Luring: identitas dan kinerja dari cache dengan waktunya; "n aktif" disembunyikan. **Data:** `GET auth/me`, `GET lapangan/kinerja`, `GET auth/sessions`.
**Diterima bila** menu mengikuti `izin` dan akun tanpa izin pencatatan tidak melihat kinerja.

### 7.15 Sub-halaman Profil

**a. Edit profil.** Inisial 84 px, "Inisial dibuat otomatis dari nama" · "Nama lengkap" · "Nomor telepon" dengan awalan terkunci "+62", "Disimpan dalam format internasional (+62812…)" · "Email" terkunci, "Email hanya bisa diubah oleh koordinator" · "Peran & wilayah / Diatur admin": Peran, Wilayah tugas, Izin (`harga.input`) · "Simpan
perubahan". Nama 3–100 karakter; telepon 8–13 digit setelah 62, tidak diawali 0, boleh kosong. Salah: "Nomor terlihat belum lengkap" dan toast "Periksa nama dan nomor telepon". Berhasil: "Profil diperbarui". `PATCH auth/me`.

**b. Ganti kata sandi.** "Masukkan kata sandi lama untuk verifikasi, lalu buat kata sandi baru." · tiga kolom · meter 4 segmen: "Lemah", "Sedang", "Kuat", "Sangat kuat" · empat syarat yang tercentang langsung: "Minimal 12 karakter", "Huruf besar dan huruf kecil", "Mengandung angka" (KD1; desain: "angka atau simbol"), "Kedua isian kata sandi baru sama" · kotak teal "HP
ini tetap masuk dengan sesi baru. Perangkat lain perlu masuk ulang." · "Perbarui kata sandi". Gagal: "Isi kata sandi lama dulu", "Kata sandi baru belum memenuhi syarat", "Kata sandi lama salah.". Berhasil: "Kata sandi diperbarui · perangkat lain keluar". `POST auth/change-password`.
Meter: satu angka untuk masing-masing dari tiga syarat pertama, dan satu lagi untuk ≥ 16 karakter.

**c. Verifikasi 2 langkah.** Aktif: kartu hijau "Aktif dan melindungi akun", "Aplikasi autentikator" · kartu "Kode cadangan", "8 dari 10 tersisa", "Pakai saat HP autentikator hilang. Satu kode hanya berlaku sekali.", tombol "Buat kode baru" · "Pindah ke HP baru / Pindai ulang kode QR di autentikator" (KD10) · "Nonaktifkan verifikasi 2 langkah" merah, disembunyikan bila `mfa_wajib`.
Mati: kartu merah "Verifikasi 2 langkah mati", "Disarankan untuk diaktifkan", penjelasan, "Aktifkan sekarang".
Daftar kode 2 kolom dan "Salin semua" hanya tampil **sesaat setelah kode dibuat** (KD7). "Buat kode baru" meminta kata sandi lewat sheet yang sama dengan Nonaktifkan (KD8), lalu "10 kode cadangan baru dibuat · kode lama tidak berlaku".
Sheet: "Nonaktifkan 2 langkah?", "Konfirmasi dengan kata sandi Anda. Kode cadangan lama tidak berlaku lagi.", "Nonaktifkan", "Batal". Lima kali salah: 429 selama 15 menit, dengan hitung mundur.

**d. Atur autentikator.** "1. Pindai kode QR", "Buka Google Authenticator, Microsoft Authenticator, atau aplikasi sejenis.", QR, kunci rahasia mono dan tombol salin 40 px ("Kunci rahasia disalin") · "2. Masukkan kode 6 digit", "Kode di aplikasi autentikator berganti tiap 30 detik.", 6 kotak 52 px, "Verifikasi & aktifkan". QR digambar di ponsel dari `otpauth_url`, bukan dari `qr_svg`, supaya
tidak ada SVG dari jaringan yang diurai. Karena autentikator biasanya di ponsel yang sama, tombol "Buka di autentikator" memakai `otpauth_url` (Usulan). Berhasil: "Autentikator aktif · simpan kode cadangan baru", lalu daftar kode tampil. `mfa/setup`, `mfa/verify`; sesi baru menggantikan yang lama.

**e. Kunci sidik jari.** Ikon 112 px radius 40, "Buka aplikasi lebih cepat", "Pakai sidik jari atau Face ID, tanpa mengetik ulang kata sandi." · sakelar "Kunci dengan biometrik", "Sidik jari terdaftar di HP ini" · "Kunci otomatis setelah": "Saat aplikasi ditutup", "Setelah 1 menit di latar belakang" (bawaan), "Setelah 5 menit di latar belakang" · catatan privasi. Mati: ikon
dan pilihan memudar 45%. Aturan antrean dan cadangan PIN di KD2 dan KD3. Toast "Kunci biometrik aktif" dan "Kunci biometrik dimatikan". Tanpa biometrik terdaftar: "Belum ada sidik jari di HP ini" dengan jalan ke pengaturan (Usulan).

**f. Perangkat & sesi.** Kartu "Perangkat ini" bergaris teal: nama, "Garda Lapangan 1.4.0 · Android", kota, pil "Aktif sekarang" · "Sesi lain", "2 perangkat" · baris dengan ikon monitor atau ponsel, aplikasi, "Medan · 5 hari lalu", pil amber "Lokasi baru", tombol "Cabut" 36 px · "Lokasi adalah perkiraan dari alamat IP. Cabut sesi yang tidak Anda kenali, lalu ganti kata sandi." · "Keluar dari
semua perangkat lain". Kosong: "Hanya perangkat ini yang masuk."; tombol: "Tidak ada sesi lain". Cabut: baris bergeser 40 px dan memudar **setelah** server menjawab, "Sesi … dicabut"; semua: "Semua perangkat lain telah keluar". `GET auth/sessions`, `DELETE auth/sessions/{id}`, `POST sessions/revoke-others`. Luring: tombol nonaktif.

**g. Riwayat login.** Segmented "Login" dan "Aktivitas" · kelompok per hari, timeline titik 10 px dengan halo · kotak amber "Ada yang tidak Anda kenali? **Cabut sesi lain**" ke Perangkat & sesi.

| `jenis` | Judul | Titik |
| ------- | ----- | ----- |
| `MASUK` | "Masuk berhasil" | hijau |
| `GAGAL` | "Gagal masuk", teks merah | merah |
| `KELUAR` | "Keluar" | abu |
| `REFRESH` | "Token diperbarui otomatis" | abu |

Keterangan hanya memakai data yang ada: perangkat, kota, metode (KD21). Tab Aktivitas memakai `ringkasan` dari server apa adanya. Kosong: "Belum ada catatan." (Usulan). `GET auth/me/riwayat-sesi`, `GET auth/me/aktivitas`.

**h. Kode etik pencacah.** Di bawah butir, layar statis menulis "Persetujuan diminta ulang setiap ada versi baru, sebelum kiriman harga berikutnya."; kalimat ini dipakai. Label "v1.0" · bila disetujui, kotak hijau "Disetujui pada 21 Des 2026, 08.10" · 5 butir bernomor, saat ini: "Mencatat apa adanya", "Hadir di lokasi", "Tidak menerima imbalan", "Menjaga kerahasiaan", "Melapor bila ragu" · kotak centang "Saya telah membaca dan menyetujui kode etik ini" · "Setuju" atau "Sudah disetujui" nonaktif. Toast "Kode etik v1.0 disetujui".

**Diterima bila** layar b, c, dan d tidak bisa ditangkap layar di Android; semua state di atas punya uji widget.

### 7.16 Sheet Keluar

**Anatomi.** Ikon peringatan 48 px amber · "Keluar dari akun?" · pesan · "HP ini saja / Sesi di perangkat lain tetap aktif" (terpilih) dan "Semua perangkat / Termasuk web admin dan HP lain" · tombol utama · "Keluar tanpa sinkron" merah bergaris · "Batal" 44 px.

| State | Pesan | Tombol |
| ----- | ----- | ------ |
| Ada antrean | "Masih ada 4 entri belum terkirim di HP ini. Entri tersebut ikut terhapus bila Anda keluar tanpa sinkron." | "Sinkron dulu, lalu keluar", "Keluar tanpa sinkron", "Batal" |
| Kosong | "Semua data sudah terkirim. Anda bisa keluar dengan aman." | "Keluar", "Batal" ("Keluar tanpa sinkron" disembunyikan, Usulan) |
| Luring, "Sinkron dulu" | Toast "Butuh sinyal untuk sinkron." | Sheet tetap terbuka |
| Luring, "Semua perangkat" | Toast "Butuh sinyal untuk keluar dari semua perangkat." (Usulan) | Sheet tetap terbuka |

Jumlah entri mencakup foto yang belum terunggah. "HP ini saja": `devices/push-token` dihapus, `auth/logout`; tanpa sinyal, token lokal tetap dihapus dan pencabutan menyusul. "Semua perangkat": `auth/logout-all`. Selesai: Masuk dan "Anda telah keluar".
**Diterima bila** "Keluar tanpa sinkron" hanya menghapus antrean akun itu, dan tidak ada jalan lain yang menghapusnya.

### 7.17 Layar tanpa desain (Usulan, KD26)

Alur bisnis membutuhkan layar berikut, tetapi tidak ada di desain. Sampai digambar, layar dibangun dari komponen §8 tanpa gaya baru.

| Layar | Isi minimum |
| ----- | ----------- |
| Splash | Logo di atas kanvas; paling lama sampai cache siap |
| Perbarui Aplikasi | `pesan` dari server, jumlah entri yang tetap aman, tombol toko bila `store_url` ada |
| Sinkron awal | "Mengunduh pasar, komoditas, dan tugas…", progress bar, "Coba lagi". Tanpa cache dan sinyal: unduhan pertama butuh jaringan |
| Atur ulang sandi, aktivasi | Kolom, meter, dan syarat dari §7.15b |
| Ganti sandi wajib, aktifkan 2FA wajib | §7.15b dan §7.15d tanpa tombol kembali, dengan "Keluar" |
| Tidak punya akses pencatatan | Penjelasan dan tab Profil saja |
| Hapus data di ponsel ini | Baris di Profil dan sheet konfirmasi bergaya §7.16 (kewajiban PRIVACY-4) |

## 8. Pustaka komponen [BARU]

Semua di `ui/core/ui/`. Nama mengikuti usulan di dokumen desain. Setiap komponen punya uji golden untuk semua variannya.

| Widget | Anatomi | Varian | State | Token |
| ------ | ------- | ------ | ----- | ----- |
| `GlButton` | Ikon 16 opsional, label `button` | `primary`, `secondary` (putih bergaris), `soft` (teal), `danger` (merah lembut), `text`; tinggi 52, 46, 44, 34 | Normal, ditekan (0,975), nonaktif, mengirim | `primary`, `disabled`, radius 16/14/12 |
| `StatusPill` | Titik 6, label 600 | 6 nada; tinggi 26, 24, 22 | Diam, berdenyut | `AppTones` |
| `SyncPill` | Ikon 16, label `header` 12 | 5 keadaan §10.1 | Ikon berputar saat mengirim | 36 px, radius penuh |
| `NetworkPill` | Titik 7, label | Offline, Wi-Fi, seluler | Titik berdenyut saat daring | 32 px |
| `FloatingNav` | 4 tab, pil hitam bergeser, badge amber 18 px | — | Aktif, badge 0 (tersembunyi), "99+" | 68 px, radius 24, bayangan melayang |
| `GlBottomSheet` | Tirai, handle, isi, tombol bawah tetap | Isi pendek, isi menggulir | Naik, turun | radius 28, maks 90% |
| `PriceKeypad` | Handle, 12 tombol, tombol simpan | Normal, ringkas (§7.5), ciut | Ditekan | radius 26, tombol 46/44 |
| `PriceCard` | Komoditas, nominal, caret, baris median, catatan | Dengan dan tanpa median | Kosong, terisi, peringatan | nada §4.1 |
| `OtpField` | 6 kotak di atas satu kolom tersembunyi | Tinggi 56, 52 | Kosong, aktif, terisi, salah | radius 16/14 |
| `LocationTag` | Ikon pin, koordinat mono | Tag 11 px, chip 30 px | Ada, tanpa lokasi | `code` |
| `MiniMap` | Lingkaran, pusat, posisi | — | Mencari, di dalam, di luar | `CustomPainter` |
| `PhotoTile` | Thumbnail atau inisial | 40, 48, 200–240 | Belum ada, mengompres, siap, gagal | radius 13/14/20 |
| `TimelineStep` | Titik 12, garis 2, judul, keterangan | — | Selesai `#0d9488`, sekarang `#f59e0b`, gagal `#ef4444`, nanti `#d1d5db` | garis `#99f6e4` / `border` |
| `TaskCard` | §7.3 | 4 status | Normal, ditekan | radius 22 |
| `ProgressRing`, `ProgressBar` | Lintasan dan isi | Bar 8, 6, 5 | Bergerak ke nilai baru | `track`, `accent` |
| `GlSegmented` | Latar, pil putih bergeser | 2 dan 3 pilihan | Terpilih | radius 16/12 |
| `GlChip` | Label, jumlah | Filter, pasar | Terpilih | radius penuh |
| `GlSwitch`, `GlRadio` | Lintasan 48×28, knob 22; lingkaran 20 | — | Menyala, mati, terkunci | `accent` |
| `GlTextField` | Label, kolom, bantuan | Teks, sandi, terkunci, awalan | Fokus, salah | 48 px, radius 14 |
| `PasswordMeter` | 4 segmen, label | — | 4 tingkat | koreksi §4.1 |
| `GlToast` | Ikon, pesan | `dark` `#18181b`, `success` `#047857`, `error` `#b91c1c`, `accent` `#0f766e` | Muncul, hilang | radius 16, dari atas |
| `EmptyState`, `Shimmer` | Ikon, judul, keterangan; kerangka | — | — | Usulan |

## 9. Spesifikasi gerak [BARU]

Kurva: `standard` = `Cubic(0.22, 1, 0.36, 1)`; `spring` = `SpringDescription(mass: 1, stiffness: 360, damping: 32)`; `pop` = `Cubic(0.34, 1.4, 0.64, 1)`; `exit` = `Cubic(0.4, 0, 1, 1)`. Nilainya hanya ditulis di `AppMotion`.

| Pemicu | Elemen | Properti | Durasi | Kurva | Flutter |
| ------ | ------ | -------- | ------ | ----- | ------- |
| Pindah tab | Isi layar | Naik 14 px, memudar masuk | 440 ms | `standard` | `AnimatedSwitcher` dengan `FadeTransition` dan `SlideTransition` |
| Push, kembali | Halaman | Geser 32 px dari kanan, memudar | 420 ms | `standard` | `CustomTransitionPage` di `go_router` |
| Daftar tampil | Baris, kartu | Naik 14 px, bertahap 30–50 ms, paling banyak 12 | 460 ms | `standard` | `RiseIn` |
| Buka sheet, keypad | Sheet, keypad | Naik 100% | 480 ms | `standard` | `AnimationController` sheet, `AnimatedSlide` |
| Tutup sheet, keypad | Sheet, keypad | Turun 105% | 240 ms | `exit` | Sama |
| Sheet | Tirai | Memudar masuk / keluar | 260 / 240 ms | easeOut / easeIn | `ModalBarrier` beranimasi |
| Ganti tab, segmen | Pil aktif | Geser mendatar | ± 440 ms | `spring` | `SpringSimulation` |
| Tekan | Tombol, kartu | Skala 0,975 | 200 ms | `standard` | `AnimatedScale` |
| Badge, centang, thumbnail | Elemen | Skala 0,6 → 1,06 → 1 | 420 ms | `pop` | `PopIn` |
| Pesan | Toast | Turun 18 px, skala 0,96 → 1; tampil 2,6 detik | 420 ms | `pop` | `OverlayEntry` |
| Mengirim | Ikon sinkron | Putar | 1,4 detik per putaran | linear | `RotationTransition` |
| Daring, mengirim | Titik | Cincin 0 → 10 px memudar | 2 detik, berulang | easeOut | `CustomPainter` |
| Kemajuan berubah | Bar / ring | Lebar / busur | 700 / 800 ms | `standard` | `TweenAnimationBuilder` |
| Isian salah | Kolom, OTP, nominal | Guncang ±6 px, dua kali | 420 ms | linear | `Shake` |
| Sakelar, radio | Knob, titik | Geser 20 px, skala | 320 ms | `pop` | `AnimatedAlign`, `AnimatedScale` |
| Kolom fokus | Caret | Berkedip | 1 detik | tangga | `AnimationController` |

- **Kurangi gerakan:** bila `MediaQuery.disableAnimations` aktif, semua durasi 0, denyut dan putaran diganti ikon diam, dan perubahan tetap diumumkan lewat teks.
- **60 fps** di ponsel kelas menengah: hanya `transform` dan `opacity` yang dianimasikan, animasi berulang dibungkus `RepaintBoundary` dan berhenti saat tidak terlihat.
- Animasi tidak pernah menunda aksi. Simpan ditulis sebelum animasi dimulai.

## 10. Luring dan sinkronisasi di layar [DIREVISI]

### 10.1 Pil sinkron, menurut prioritas

| # | Syarat | Label | Latar / teks | Ikon |
| - | ------ | ----- | ------------ | ---- |
| 1 | Luring | "Offline · 3", atau "Offline" | `#eaecef` / `#18181b` | Awan dicoret |
| 2 | Sedang mengirim | "Mengirim 2" | `#f0fdfa` / `#0f766e` | Putar |
| 3 | Ada antrean | "4 belum terkirim" | `#fffbeb` / `#b45309` | Unggah |
| 4 | Ada konflik | "1 perlu dicek" | `#fef2f2` / `#b91c1c` | Peringatan |
| 5 | Selain itu | "Semua terkirim" | `#ecfdf5` / `#047857` | Centang |

Badge di tab Riwayat memakai angka antrean yang sama: entri yang harganya **atau** fotonya belum terkirim. "Daring" berarti `api-mobile` menjawab, bukan sekadar ada jaringan (Usulan); Wi-Fi tanpa internet tetap "Offline".

### 10.2 Keadaan data dan labelnya

| Keadaan di SDK (§14.9) | `EntryState` / `PhotoState` | Pil di antrean | Pil di Riwayat |
| ---------------------- | ------------------------------ | -------------- | -------------- |
| Menunggu | `pending` | "Menunggu" `warning` | "Di perangkat" `neutral` |
| Mengirim | `sending` | "Mengirim" `accent`, berdenyut | "Mengirim" `accent` |
| Foto menunggu | `photoPending` / `local` | "Foto menunggu" `warning` | Status server |
| Foto menunggu, data seluler | `photoPending` / `waitingForWifi` | "Tunggu Wi-Fi" `info` | Status server |
| Foto menunggu, gagal | `photoPending` / `failed` | "Foto gagal" `danger` | Status server |
| Ditolak | `rejected` | "Ditolak" `danger` (Usulan) | "Ditolak" `danger` |
| Selesai | `done` / `uploaded`, `none` | — | Status server |

| `status` dari server | Pil |
| --------------- | --- |
| `DIAJUKAN` | "Menunggu validasi" `warning` |
| `DIVALIDASI` | "Divalidasi" `accent` |
| `DIPUBLIKASI` | "Dipublikasi" `success` |
| `DITOLAK` | "Ditolak" `danger` |
| `KONFLIK` | "Perlu dicek" `danger` |
| `DRAF` (dikembalikan validator) | "Perlu dicek" `danger` (Usulan; desain tidak menyebutnya) |

### 10.3 Perilaku

- **Sinyal hilang:** toast "Mode offline · input tetap bisa dilakukan", banner muncul, label tombol simpan berubah. Tidak ada dialog.
- **Sinyal kembali:** toast "Sinyal kembali · sinkron otomatis berjalan", 700 ms kemudian sinkron dimulai. Tanpa antrean: "Kembali online". Jaringan yang naik-turun diredam 3 detik supaya toast tidak berulang (Usulan).
- **Sinkron otomatis mati:** tidak ada pengiriman tanpa tombol, termasuk setelah Simpan dan saat aplikasi dibuka. Tombol simpan berlabel "Simpan ke perangkat" (Usulan, supaya jujur).
- **Setelah aplikasi mati:** entri yang tertinggal di "Mengirim" ditanyakan lewat `sync/cek` saat dibuka. Petugas tidak perlu berbuat apa-apa dan tidak melihat peringatan.
- **Menunggu lebih dari 12 jam:** notifikasi lokal "4 harga belum terkirim. Buka aplikasi saat ada sinyal." (Usulan).
- **Penyimpanan penuh:** "Memori HP penuh. Harga belum tersimpan." dan isian tetap di layar (Usulan).

## 11. Lokasi dan foto [DIREVISI]

### 11.1 Izin

Izin diminta saat dipakai, didahului penjelasan singkat di sheet yang bersangkutan. Desain tidak memuat copy izin; semua teks di tabel ini **Usulan**.

| Izin | Sebelum dialog sistem (juga teks `Info.plist`) | Ditolak | Ditolak permanen |
| ---- | ---------------------------------------------- | ------- | ---------------- |
| Lokasi, saat dipakai | "Lokasi dipakai untuk menunjukkan harga dicatat di area pasar. Hanya diambil saat Anda mencatat." | Tombol Lokasi "Izin belum diberikan"; harga tetap bisa disimpan | "Izin lokasi dimatikan. Buka pengaturan HP untuk menyalakannya." dan tombol "Buka pengaturan" |
| Lokasi perkiraan saja (Android 12, iOS 14) | — | Dipakai apa adanya dengan akurasinya; minta lokasi akurat satu kali | — |
| Kamera | "Kamera dipakai untuk memotret bukti harga." | "Unggah galeri" tetap bisa dipakai | "Izin kamera dimatikan. Buka pengaturan HP untuk menyalakannya." |
| Notifikasi | "Kami memberi tahu tugas baru dan harga yang ditolak." | Aplikasi tetap lengkap | Tidak ditanya lagi |

Galeri memakai pemilih foto sistem, jadi tidak butuh izin penyimpanan.

### 11.2 Lokasi

- GPS dicari sejak Input terbuka; titik berumur ≤ 60 detik boleh dipakai ulang untuk pasar yang sama, seperti di prototipe.
- Dalam atau luar area dihitung SDK dengan `radius_m` dari acuan dan aturan yang sama dengan server.
- "Simulasi" punya dua arti yang harus dipisah: di prototipe, titik contoh saat GPS gagal; di aplikasi, **hanya** lokasi tiruan yang dilaporkan sistem operasi. Titik contoh hanya ada di build `dev` (KD12).

### 11.3 Foto

| Langkah | Aturan |
| ------- | ------ |
| Ambil | Kamera belakang atau galeri; JPEG, PNG, WebP. HEIC dari galeri iPhone diubah ke JPEG (Usulan) |
| Kompres | Putar tegak, sisi terpanjang 1.280 px, JPEG kualitas 0,8, turun 0,1 sampai 0,4 selama masih > 900 KB, tanpa EXIF. Di luar isolate UI |
| Simpan | Berkas di folder pribadi akun, path-nya di SQLite. Bukan blob di DB, supaya antrean tetap kecil |
| Kirim | Setelah harganya, satu per satu, kunci `<local_id>:foto` |
| Hapus | Setelah server menyatakan tersimpan, atau petugas mengetuk "Hapus foto" |

## 12. Microcopy dan galat [DIREVISI]

### 12.1 Toast

| Kejadian | Copy | Jenis |
| -------- | ---- | ----- |
| Simpan luring | "Tersimpan di HP · dikirim otomatis saat online" | gelap |
| Server menerima | "Harga terkirim · menunggu validasi" | ok |
| Sinyal kembali | "Sinyal kembali · sinkron otomatis berjalan" | data |
| Antrean habis | "Semua data terkirim" | ok |
| Sinkron saat luring | "Belum ada sinyal. Data tetap aman di HP." | gelap |
| Harga kosong | "Masukkan harga dulu" | salah |
| Foto siap | "Foto siap · dikompres 0,42 MB" | ok |
| Format foto | "Format harus JPEG, PNG, atau WebP" | salah |
| Ulangi foto saat luring | "Butuh sinyal untuk mengunggah foto" | gelap |

Toast lain ada di §7 pada aksinya. Toast tidak pernah menjadi satu-satunya tempat informasi yang masih dibutuhkan petugas.

### 12.2 Kode galat API

Teks dan aksi dihasilkan dari `x-kode-galat`; tabel ini memetakannya ke tempat di layar. "Teks kontrak" berarti dipakai persis.

| Kode | Pesan | Tempat dan aksi |
| ---- | ----- | --------------- |
| `VALIDASI_GAGAL`, `ATURAN_TIDAK_TERPENUHI` | Teks kontrak | Inline di kolom dari `details`, atau toast |
| `HEADER_WAJIB`, `METODE_TIDAK_DIDUKUNG`, `FORMAT_TIDAK_DIDUKUNG` | "Aplikasi bermasalah. Perbarui aplikasi." | Toast; dicatat sebagai cacat aplikasi |
| `TOKEN_TIDAK_VALID`, `IZIN_BERUBAH` | Teks kontrak | SDK refresh sekali; gagal → Masuk, antrean utuh |
| `KREDENSIAL_SALAH` | "Email atau kata sandi salah." | Inline di Masuk, guncang |
| `AKUN_TERKUNCI` | "Akun terkunci sementara karena terlalu banyak percobaan." | Inline, hitung mundur `Retry-After` |
| `MFA_KODE_SALAH` | "Kode salah. Coba kode terbaru." | Kotak OTP, guncang |
| `MFA_KEDALUWARSA` | "Waktu verifikasi habis. Masuk lagi." | Kembali ke Masuk |
| `GOOGLE_DITOLAK`, `AKUN_TIDAK_TERDAFTAR`, `SSO_NONAKTIF` | Teks kontrak | Inline di Masuk |
| `WAJIB_GANTI_PASSWORD`, `WAJIB_SETUP_MFA` | Teks kontrak | Layar kewajiban §7.17 |
| `TIDAK_BERIZIN`, `TIDAK_DITEMUKAN` | Teks kontrak | Kartu galat di layar itu |
| `KONFLIK` | "Data sudah berubah. Muat ulang lalu coba lagi." | Data dimuat ulang |
| `VERSI_BERUBAH`* | "Harga ini sudah berubah. Lihat versi terbaru." | Versi terbaru dimuat, petugas memilih lagi |
| `HARGA_KONFLIK` | Teks kontrak | Pil "Perlu dicek", kartu di Riwayat |
| `BUKAN_KONFLIK`* | "Konflik ini sudah selesai." | Status terbaru dimuat |
| `ENTRI_TERKUNCI` | "Harga sudah divalidasi, jadi tidak bisa diubah." | Status terbaru dimuat |
| `KUNCI_DIPAKAI_ULANG` | "Kiriman ini bentrok dengan kiriman lain. Catat ulang harganya." | Antrean: Ditolak, "Catat ulang" |
| `ACUAN_TIDAK_AKTIF`, `TUGAS_TIDAK_COCOK`, `TIPE_BELUM_DIDUKUNG` | Teks kontrak | Antrean: Ditolak; acuan atau tugas dimuat ulang |
| `WAKTU_MASA_DEPAN` | "Jam HP lebih cepat dari waktu sebenarnya. Perbaiki jam HP." | Antrean: Ditolak, bisa dikirim lagi |
| `KOORDINAT_DI_LUAR_ACEH` | "Lokasi berada di luar Aceh. Periksa GPS." | Antrean: Ditolak, ambil lokasi ulang |
| `KODE_ETIK_BELUM`, `KODE_ETIK_VERSI_LAMA` | Teks kontrak | Entri kembali Menunggu; kode etik dibuka |
| `FOTO_TERLALU_BESAR`, `FOTO_FORMAT`, `FOTO_RUSAK` | Teks kontrak | "Foto gagal", ambil ulang; harga tidak tersentuh |
| `BODY_TERLALU_BESAR` | Teks kontrak | SDK membagi batch; tidak sampai ke layar |
| `NAMA_TIDAK_VALID`, `TELEPON_TIDAK_VALID` | Teks kontrak | Inline di Edit profil |
| `PASSWORD_LAMA_SALAH`, `PASSWORD_SALAH`, `PASSWORD_LEMAH`, `PASSWORD_SAMA` | Teks kontrak | Inline di kolom sandi, guncang |
| `TAUTAN_TIDAK_BERLAKU` | Teks kontrak | Masuk |
| `MFA_SUDAH_AKTIF`, `MFA_BELUM_AKTIF`, `MFA_BELUM_DISIAPKAN`, `MFA_DIWAJIBKAN` | Teks kontrak | Status 2FA dimuat ulang |
| `SESI_SEDANG_DIPAKAI` | "Ini HP yang sedang dipakai. Gunakan tombol Keluar." | Toast |
| `VERSI_KEDALUWARSA` | "Aplikasi perlu diperbarui." | Perbarui Aplikasi, antrean utuh |
| `TERLALU_BANYAK_PERMINTAAN` | Teks kontrak | Antrean diam sampai `Retry-After`; tombol: hitung mundur |
| `KESALAHAN_SERVER`, `LAYANAN_TIDAK_TERSEDIA`, `WAKTU_HABIS` | Teks kontrak | Antrean mengulang sendiri; layar data: "Coba lagi" |

\* Belum ada di `x-kode-galat`; ditambahkan di [tasks-app/00](tasks-app/00-kontrak-galat-server.md).

## 13. Aksesibilitas dan responsif [DIREVISI]

- **Kontras** ≥ 4,5:1 untuk teks dan ≥ 3:1 untuk ikon serta batas yang bermakna. Koreksi desain di §4.1.
- **Sentuh:** elemen tampak ≥ 44 px sesuai desain, kecuali tombol kecil (34–40 px: "Mulai isi", "Ganti", "Cabut", chip). Area sentuh semuanya 48 dp lewat bantalan tak terlihat.
- **Ukuran teks:** layar Input utuh tanpa scroll sampai 130%. Layar lain tetap terbaca dan menggulir sampai 200%. Di Input, teks ≥ 20 px (nominal, keypad) tidak ikut membesar; di atas 130% keypad mulai ciut dan isi boleh menggulir (KD19).
- **Pembaca layar:** setiap ikon tanpa teks berlabel, status menyebut katanya, toast dan hasil sinkron diumumkan, urutan fokus mengikuti urutan visual, sheet mengurung fokus.
- **Warna** tidak pernah menjadi satu-satunya pembeda.
- **Lebar:** 360×740 sampai 430×932 adalah ukuran uji. Isi, nav, sheet, dan keypad paling lebar 448 px di tengah. Rilis 1 hanya potret (Usulan).
- **Area aman** sistem dihitung dari perangkat; angka 52 px di desain adalah bilah status prototipe.
- Waktu ditampilkan dalam WIB. "Hari ini" dan "Kemarin" dihitung saat dibaca, tidak disimpan.

## 14. Pemetaan teknis Flutter dan SDK [DIREVISI]

Pola aplikasinya mengikuti panduan resmi Flutter: MVVM dengan lapisan UI (view, view model) dan lapisan data (repository, service).
Pola SDK-nya hexagonal, sama dengan server. Titik temunya: SDK adalah *service* tunggal di mata Flutter.

```mermaid
flowchart TB
  subgraph D["Dart: mobile/app"]
    V["View<br/>widget tanpa logika"] --> VM["View model<br/>Riverpod Notifier"]
    VM --> R["Repository<br/>per fitur"]
    R --> G["SDK yang dihasilkan<br/>flutter_rust_bridge"]
    N["Service perangkat: kamera, GPS,<br/>Keychain/Keystore, push, Google"]
    R --> N
  end
  subgraph RS["Rust: mobile/sdk"]
    F["garda-sdk-ffi<br/>perakitan, tanpa aturan"] --> AD["garda-sdk-adapters<br/>reqwest, SQLite, jam"]
    F --> C["garda-sdk<br/>domain, use case, port"]
    AD --> C
  end
  G --> F
  C -. "port TokenVault" .-> N
  AD -- "HTTPS /v1" --> API["api-mobile"]
```

### 14.1 Pembagian tugas

| Rust (SDK) | Dart / native |
| ---------- | ------------- |
| Semua HTTP ke `api-mobile`, header, TLS | View, view model, navigasi, tema, teks |
| Access token, refresh satu jalur, akhir sesi | Menyimpan refresh token dan kunci DB di Keychain/Keystore atas permintaan SDK |
| Antrean, urutan kirim, ulang, konflik | Kamera, kompresi foto, GPS, deteksi lokasi tiruan |
| Cache, ETag, waktu data | WorkManager dan BGTaskScheduler yang hanya memanggil `syncNow()` |
| Jarak ke pasar, pembanding median, validasi input awal | Google Sign-In, token FCM, biometrik |
| Memetakan galat ke tindakan | Menampilkan tindakan itu |

Pengecualian jaringan di luar SDK hanya Google Sign-In, Firebase, dan pelapor crash (K6). Paket Dart lain untuk HTTP dilarang lewat
pemeriksaan di §15.

### 14.2 Susunan kode dan penamaan [DIREVISI]

Folder `lib/` mengikuti [aplikasi contoh resmi Flutter](https://github.com/flutter/samples/tree/main/compass_app/app) (Compass) dari
panduan arsitekturnya. Nama mengikuti [Effective Dart](https://dart.dev/effective-dart/style) dan
[Rust API Guidelines](https://rust-lang.github.io/api-guidelines/naming.html).

```text
mobile/
  app/                                Flutter
    lib/
      main.dart  main_staging.dart  main_development.dart
      config/                         app_config.dart, dependencies.dart, assets.dart
      routing/                        router.dart, routes.dart
      data/
        repositories/<fitur>/         <nama>_repository.dart; satu-satunya jalan view model ke data
        services/sdk/                 sdk_service.dart dan generated/ (jembatan SDK); satu-satunya yang mengimpornya
        services/device/              <nama>_service.dart: photo, location, token_vault, push, background_sync, biometric
      domain/models/                  model tampilan yang tidak datang dari SDK
      ui/
        core/themes/                  token §4 dan gerak §9 sebagai ThemeExtension
        core/ui/                      komponen §8, tanpa pengetahuan fitur
        <fitur>/view_models/          <layar>_viewmodel.dart
        <fitur>/widgets/              <layar>_screen.dart dan widget milik layar itu
      utils/
    assets/fonts/                     empat keluarga huruf dan lisensinya
    test/                             meniru susunan lib/; golden di test/ui/**/goldens/
    testing/fakes/                    tiruan repository dan service
    integration_test/
  sdk/                                workspace Cargo sendiri, Cargo.lock sendiri
    crates/garda-sdk/src/
      domain/                         error.rs, secret.rs
      application/ports/              transport, storage, token_vault, clock, random_source
      application/usecases/           satu berkas per use case, mis. check_app_version.rs
      application/api_client.rs       satu jalur untuk semua permintaan
      contract/                       types.rs, error_codes.rs (hasil generate)
    crates/garda-sdk-adapters/src/    transport.rs, storage/, system.rs
    crates/garda-sdk-ffi/src/         api/ (yang terlihat dari Dart), composition.rs
    tools/contract-codegen/           alat generate; tidak ikut ke aplikasi
```

`<fitur>`: `startup`, `auth`, `tasks`, `price_entry`, `history`, `conflict`, `sync`, `profile`, `security`, `code_of_conduct`.

| Yang dinamai | Aturan | Contoh |
| ------------ | ------ | ------ |
| Bahasa | Nama dan komentar kode berbahasa Inggris. Teks untuk pengguna berbahasa Indonesia | `priceEntryViewModel`, "Simpan harga" |
| Folder | Menurut fungsinya, bukan bahasa atau alatnya | `mobile/sdk`, bukan nama bahasanya |
| Berkas dan folder | `snake_case` | `price_entry_screen.dart`, `open_storage.rs` |
| Tipe | `UpperCamelCase`, akhirannya menurut lapisan | `PriceEntryScreen`, `PriceEntryViewModel`, `PriceRepository`, `LocationService` |
| Variabel dan fungsi | Dart `lowerCamelCase`, Rust `snake_case`; kata utuh, bukan satu huruf | `retryAfterSeconds`, `retry_after_seconds` |
| Konstanta | Dart `lowerCamelCase`, Rust `SCREAMING_SNAKE_CASE` | `maxAttempts`, `MAX_ATTEMPTS` |
| Boolean | Diawali `is`, `has`, atau `can` | `isFromCache`, `is_update_required` |
| Satuan | Ditulis di nama bila tipenya tidak menyebutkannya | `max_response_bytes` |
| Provider | Nama kelas ditambah `Provider` | `priceEntryViewModelProvider` |
| Use case | Kata kerja dan objek, dijalankan dengan `execute` | `CheckAppVersion`, `OpenStorage` |
| Tiruan | Diawali `Fake` | `FakeTransport`, `FakePriceRepository` |
| Tes | Berkas berakhiran `_test.dart`; nama tes menyebut perilakunya | `a_redirect_is_not_followed` |

Nama dari kontrak (`harga`, `HARGA_KONFLIK`, `/v1/lapangan/tugas`) tidak diterjemahkan di `contract/` dan di JSON. Terjemahannya terjadi sekali,
di SDK, dengan padanan ini:

| Kontrak | Kode | Kontrak | Kode |
| ------- | ---- | ------- | ---- |
| harga, entri | `Price`, `PriceEntry` | kode etik | `CodeOfConduct` |
| tugas | `Task` | acuan | `ReferenceData` |
| pasar, komoditas | `Market`, `Commodity` | konflik | `Conflict` |
| petugas, akun | `Officer`, `Account` | kinerja | `Performance` |
| antrean, sinkron | `SyncQueue`, `sync` | perangkat, sesi | `Device`, `Session` |
| masuk, keluar | `signIn`, `signOut` | sandi, 2FA | `Password`, `TwoFactor` |

Tiga crate dipakai supaya arah dependensi dijaga compiler: `garda-sdk` tidak bisa memakai `reqwest` atau SQLite karena tidak ada di
`Cargo.toml`-nya. Sketsa memakai dua crate (K2).

### 14.3 Aturan arsitektur

| #   | Aturan | Penjaga |
| --- | ------ | ------- |
| R1  | `ui/*/widgets` tidak mengimpor `data/`; view model hanya mengimpor `data/repositories` dan `domain/` | `scripts/app/check_imports.py` di `make app/check` |
| R2  | Tipe SDK hanya dipakai di `data/`, dan hanya `data/services` yang mengimpor plugin perangkat. `domain/` dan `ui/` tidak mengenal keduanya | Sama |
| R3  | Fitur tidak saling mengimpor; yang dipakai bersama pindah ke `ui/core/` atau `data/` | Sama |
| R4  | `garda-sdk` bebas I/O | `Cargo.toml` dan `cargo tree` |
| R5  | `garda-sdk-ffi` hanya merakit dan mengubah tipe | Tinjauan; tanpa cabang aturan bisnis |
| R6  | `mobile/sdk` tanpa dependensi `path` ke luar `mobile/`; crate server tidak merujuk `mobile/` | `xtask check-arch` |
| R7  | Tipe kontrak dihasilkan dari `openapi/mobile.json`, tidak ditulis tangan | CI menghasilkan ulang dan membandingkan |
| R8  | Tidak ada `unwrap()`, `expect()`, atau panic di jalur produksi SDK | Clippy `deny` |

### 14.4 Teknologi [DIREVISI]

Versi dicek 27 Des 2026 dan dikunci di lockfile. Mesin pengembangan memakai Flutter 3.44.8 dan Dart 3.12.2.

| Kebutuhan | Pilihan | Alasan |
| --------- | ------- | ------ |
| Jembatan | `flutter_rust_bridge` 2.13 | Async, `Stream`, dan callback Dart dari Rust |
| State dan DI | `flutter_riverpod` 3.5 | View model bisa dites tanpa widget; satu alat untuk state dan DI |
| Navigasi | `go_router` 18 | Tautan `https` dan penjaga sesi di satu tempat |
| HTTP di Rust | `reqwest` 0.13 dengan `rustls` | Satu tumpukan TLS di kedua platform |
| Penyimpanan di Rust | `rusqlite` 0.44 dengan SQLCipher | Antrean transaksional, terenkripsi (K3) |
| Tipe kontrak | `typify` atas `components.schemas` | Kontraknya OpenAPI 3.1. Kecocokannya dibuktikan di tahap 0 |
| Rahasia | `flutter_secure_storage` 11 | Keychain dan Keystore |
| Latar | `workmanager` 0.10 | WorkManager dan BGTaskScheduler |
| Foto, lokasi, biometrik | `image_picker` 1.2, `geolocator` 14, `local_auth` 3 | Desain memakai kamera sistem dan galeri, jadi paket `camera` tidak perlu |
| **[BARU]** Kompresi foto | `flutter_image_compress` 2.5 | Berjalan di kode native, di luar isolate UI |
| **[BARU]** Ikon | `lucide_icons_flutter` 4.0 | Ikon desain |
| **[BARU]** Gerak | Animasi bawaan Flutter, dibungkus di `ui/core/ui/motion.dart` | §9; tidak perlu paket tambahan |
| **[BARU]** QR 2FA | `qr_flutter` 4.1 | Rilis terakhir 2023; kecil dan mudah diganti bila bermasalah |
| **[BARU]** Buka peta, autentikator, pengaturan | `url_launcher` 6.3 | Hanya skema yang diizinkan |
| Push, tautan | `firebase_messaging` 17, `app_links` 7 | §18 |

`drift` disebut di dokumen desain, tetapi tidak dipakai: antrean dan cache disimpan SDK di Rust (KD20). Dart hanya menerima `Stream` dari SDK.

### 14.5 Router dan state [BARU]

| Rute | Isi | Pola |
| ---- | --- | ---- |
| `/sign-in`, `/sign-in/verify` | §7.1, §7.2 | Penuh |
| `/tasks`, `/price-entry`, `/history`, `/profile` | Tab | `StatefulShellRoute` dengan `FloatingNav` |
| `/sync`, `/conflicts/:id` | §7.10, §7.13 | Push di atas nav |
| `/profile/edit`, `/profile/password`, `/profile/two-factor`, `/profile/two-factor/setup`, `/profile/app-lock`, `/profile/devices`, `/profile/sign-in-history`, `/profile/code-of-conduct` | §7.15 | Push di atas nav |
| `/update-required`, `/initial-sync`, `/reset-password`, `/activation` | §7.17 | Penuh |

- Rute di atas adalah rute di dalam aplikasi. Alamat halaman web dari tautan email (`/reset-password`, `/aktivasi`) milik server dan dipetakan ke rute ini.
- Penjaga sesi berada di `redirect` `go_router`: wajib perbarui, lalu sesi, lalu kunci aplikasi, lalu kewajiban sandi dan 2FA.
- Sheet bukan rute; dibuka view lewat `GlBottomSheet` dan statusnya milik view model. Notifikasi membuka rute tab, lalu meminta sheet.
- Satu `Notifier` per layar. `SyncPill`, badge, banner, hero, dan sheet Keluar membaca satu provider antrean, supaya angkanya tidak pernah berbeda.
- Isian Input (harga, foto, lokasi) hidup di view model selama aplikasi berjalan, jadi tidak hilang saat berpindah tab.

### 14.6 Port dan use case

Satu use case = satu tipe dengan `execute`. Port keluar: `Transport`, `LocalStorage`, `TokenVault`, `Clock`, `RandomSource`. Semuanya punya
tiruan, jadi alur masuk, refresh, dan sinkron dites dengan `cargo test` tanpa ponsel.

Permukaan ke Dart, per kasus pakai dan bukan per endpoint:

```rust
// Bentuk usulan; tipe galat dan hasil di §14.7. Di Dart namanya menjadi lowerCamelCase.
pub async fn start(config: SdkConfig, vault: DartTokenVault) -> Result<StartupState, SdkException>;
pub async fn sign_in(email: String, password: String) -> Result<SignInResult, SdkException>;  // SignedIn | TwoFactorRequired
pub async fn start_google_sign_in() -> Result<GoogleSignInChallenge, SdkException>;                  // nonce, state
pub async fn sign_in_with_google(id_token: String, state: String) -> Result<SignInResult, SdkException>;
pub async fn sign_out(discard_queue: bool) -> Result<(), SdkException>;

pub async fn save_price(entry: NewPriceEntry) -> Result<QueuedEntry, SdkException>;           // tidak menunggu jaringan
pub async fn sync_now(trigger: SyncTrigger) -> Result<SyncSummary, SdkException>;             // layar dan tugas latar
pub fn watch_sync_queue(sink: StreamSink<Vec<QueuedEntry>>);
pub fn watch_session(sink: StreamSink<SessionState>);

pub async fn my_tasks(force_refresh: bool) -> Result<Timestamped<Vec<Task>>, SdkException>;   // cache, lalu ETag
```

Tipe yang keluar ke Dart adalah model tampilan milik SDK, bukan DTO kontrak. Perubahan nama field di server berhenti di SDK. Access token
tidak pernah keluar ke Dart. Refresh token hanya lewat port `TokenVault`. Objek Rust yang berat tidak disalin: foto dikirim sebagai path.

### 14.7 Galat

`x-kode-galat` di kontrak sudah memuat teks dan aksi untuk setiap kode. SDK menghasilkan petanya dari sana.

| Aksi | Perilaku |
| ---- | -------- |
| `REFRESH` | SDK memperbarui sesi sekali, lalu mengulang. Tidak sampai ke layar kecuali refresh ditolak |
| `ULANGI` | Ditunda sesuai `Retry-After`, atau backoff dengan acak. Hanya untuk `GET` dan permintaan yang aman diulang |
| `BUKA_LAYAR` | Dart membuka layar sesuai `layar` |
| `TAMPILKAN` | Teks dari kontrak |

Kode yang tidak dikenal memakai status HTTP-nya dan pesan umum, sehingga server boleh menambah kode. `request_id` ditampilkan di
rincian galat untuk dukungan. Teks galat mentah tidak ditampilkan.

### 14.8 Sesi

- Refresh satu jalur: banyak 401 bersamaan menghasilkan satu `auth/refresh`. Token baru disimpan ke `TokenVault` **sebelum** dipakai.
- Jaringan putus saat refresh: token lama disimpan dan dicoba lagi. Server mengembalikan pengganti yang sama selama belum dipakai.
- Refresh ditolak: sesi berakhir, layar Masuk dibuka, **antrean tetap ada**.
- Antrean, cache, dan foto terikat ke ID akun. Akun lain di ponsel yang sama tidak melihat atau mengirimnya.
- Sinkron dari layar dan dari latar tidak berjalan bersamaan: satu kunci di proses, ditambah kunci berbatas waktu di SQLite bila ternyata
  berjalan di proses terpisah.

### 14.9 Antrean [DIREVISI]

```mermaid
stateDiagram-v2
  [*] --> Pending
  Pending --> Sending
  Sending --> Pending: jaringan, 429, 5xx, aplikasi mati
  Sending --> PhotoPending: tersimpan, ada foto
  Sending --> Done: tersimpan, tanpa foto
  Sending --> Conflict: 409 HARGA_KONFLIK
  Conflict --> Pending: ubah harga atau catatan
  Conflict --> Done: diputuskan di tempat lain
  Sending --> Rejected: 4xx lain
  Rejected --> Pending: diperbaiki petugas
  PhotoPending --> Done: foto tersimpan
```

Keadaan ini adalah `EntryState`: `pending` (menunggu), `sending` (mengirim), `photoPending` (foto menunggu), `done` (selesai), `conflict` (konflik), dan
`rejected` (ditolak). Label untuk petugas ada di §10.2.

Satu putaran sinkron, berurutan:

1. Kirim persetujuan kode etik yang menunggu. Tanpa ini semua harga dijawab `KODE_ETIK_BELUM`.
2. `sync/cek` untuk entri yang tertinggal di `sending`.
3. `sync/batch`, paling banyak 50 item dan 256 KB, `dicatat_pada` terlama dulu, dengan `online_at`.
4. Ubah harga dan catatan konflik.
5. Foto, satu per satu. Kunci `<local_id>:foto`. Menghormati pilihan "foto hanya Wi-Fi".
6. Tandai tugas selesai.

Aturan:

- `local_id` adalah UUID yang dibuat saat Simpan dan tidak pernah berubah, juga saat diulang.
- Gangguan jaringan tidak mengurangi jatah percobaan. Hanya jawaban server yang menghentikan entri.
- **[BARU]** Jeda ulang 2, 4, 8 detik dan seterusnya, paling lama 5 menit, dengan acak. `Retry-After` didahulukan. Sinyal yang kembali mengulang dari 2 detik.
- **[BARU]** Jawaban 4xx selain 408, 409, dan 429 menghentikan entri; tidak diulang otomatis.
- **[BARU]** Harga tidak menunggu foto. Entri dikirim menurut `dicatat_pada` terlama; foto menyusul setelah semua harga di putaran itu.
- **[BARU]** Antrean hanya dihapus oleh `sign_out(discard_queue: true)` dari "Keluar tanpa sinkron" atau oleh "Hapus data di ponsel ini". Sesi habis, ganti akun, dan pembaruan aplikasi tidak menghapusnya.
- `KODE_ETIK_BELUM` bukan penolakan tetap: entri kembali ke `pending` dan layar kode etik dibuka.
- Foto lokal dihapus setelah server menyatakan tersimpan. Foto yang belum terkirim tidak pernah dihapus otomatis.
- Penyimpanan ponsel penuh: Simpan gagal dengan pesan jelas, tidak setengah tersimpan.
- Skema SQLite punya nomor versi. Migrasi yang gagal tidak menghapus berkas lama.

## 15. Kriteria penerimaan dan rencana uji [DIREVISI]

| Lapis | Isi | Kapan |
| ----- | --- | ----- |
| Domain dan use case SDK | `cargo test` dengan port tiruan; mesin antrean diuji properti: urutan gagal acak tidak menghilangkan atau menggandakan entri | Setiap perubahan |
| Kontrak | SDK terhadap kontainer `api-mobile` sungguhan; 45 endpoint terpakai atau dikecualikan tertulis; tipe dihasilkan ulang tanpa selisih | Setiap perubahan |
| View model | Repository tiruan, tanpa widget | Setiap perubahan |
| Widget | Semua state di §7, teks 130% (Input) dan 200% (lainnya), kurangi gerakan | Setiap perubahan |
| **[BARU]** Golden | Setiap varian komponen §8; ke-16 layar pada 360×740, 390×844, 430×932; Input juga pada mode ringkas dan teks 130% | Setiap perubahan |
| **[BARU]** Kontras dan sentuh | `meetsGuideline` untuk kontras teks, target sentuh, dan label | Setiap perubahan |
| Ujung ke ujung | `integration_test` di Android dan iOS terhadap staging | Sebelum rilis |
| Keamanan | Pemeriksaan otomatis di §16, lalu daftar uji MASTG untuk profil yang dipilih | Sebelum rilis |
| Lapangan | Ponsel nyata di jaringan operator dan pasar | Sebelum rilis |

Target `make` baru memakai awalan `app/`, karena `mobile/*` sudah dipakai untuk server: `app/check`, `app/contract`, `app/rilis`.

### 15.1 Kriteria terima utama

| ID  | Perilaku |
| --- | -------- |
| L1  | Mode pesawat: 20 harga dengan foto tersimpan. Aplikasi dimatikan paksa dan dibuka lagi: semuanya masih ada |
| L2  | Sinyal putus setelah server menyimpan tetapi sebelum balasan sampai: setelah sinkron ulang, satu entri per `local_id` |
| L3  | Dua ponsel mencatat harga berbeda untuk pasar dan komoditas yang sama: ponsel kedua masuk Konflik dan bisa menyelesaikannya |
| L4  | Foto gagal terus: harganya tetap terkirim dan tidak dikirim ulang |
| L5  | Sesi dicabut dari web saat antrean berisi: diminta masuk lagi, lalu antrean terkirim |
| L6  | Akun lain masuk di ponsel yang sama: antrean akun pertama tidak terlihat dan tidak terkirim |
| L7  | 20 permintaan bersamaan dengan token kedaluwarsa: satu refresh |
| L8  | Versi di bawah minimum: layar Perbarui, antrean utuh |
| L9  | Kode etik baru aktif saat antrean berisi: disetujui, lalu semua harga terkirim tanpa diketik ulang |
| L10 | Kode TOTP yang sudah dipakai ditolak dengan pesan yang jelas |
| L11 | Aplikasi diperbarui dari versi sebelumnya dengan antrean berisi: tidak ada yang hilang |
| L12 | Penyimpanan ponsel penuh: Simpan gagal jelas, entri lama tetap utuh |
| **[BARU]** L13 | Input pada 360×740 dengan navigasi tiga tombol dan teks 100%: tidak ada yang bisa digulir atau tertutup keypad |
| **[BARU]** L14 | "Keluar tanpa sinkron" menghapus antrean akun itu saja; "Sinkron dulu, lalu keluar" tidak kehilangan satu entri pun |
| **[BARU]** L15 | Angka di pil, badge, hero, dan sheet Keluar selalu sama |
| **[BARU]** L16 | Kurangi gerakan aktif: tidak ada animasi, semua alur tetap selesai |

### 15.2 Checklist QA per layar [BARU]

Untuk setiap layar di §7: semua state tampil dengan copy persis; setiap tombol menghasilkan yang tertulis; luring dan sinyal putus di tengah aksi; TalkBack dan VoiceOver; 360×740 dan 430×932; tombol dan gestur kembali sistem; ketuk ganda.

| Uji luring | Cara | Diharapkan |
| ---------- | ---- | ---------- |
| Mode pesawat | 20 harga dengan foto, matikan paksa, buka | L1 |
| Putus di tengah sinkron | Matikan jaringan setelah batch pertama | Yang terjawab selesai, sisanya "Menunggu", tanpa ganda |
| Ditutup paksa saat mengirim | Hentikan proses di "Mengirim" | `sync/cek` memulihkan saat dibuka |
| Wi-Fi tanpa internet | Hotspot tanpa data | Pil "Offline", bukan "Mengirim" terus |
| Foto hanya Wi-Fi | Data seluler | Harga terkirim, foto "Tunggu Wi-Fi" |
| Waktu input | 5 petugas, 10 harga, stopwatch | Median ≤ 20 detik per harga |

## 16. Keamanan

### 16.1 Tingkat yang dituju

Acuan: **OWASP MASVS 2.1.0** (24 kontrol) dengan profil uji MASTG, dan **OWASP Mobile Top 10 2024**. Usulan (K4): **MAS-L1 dan MAS-P**
penuh, ditambah kontrol tingkat **L2** untuk penyimpanan dan autentikasi. **MAS-R** hanya sebagian, karena keputusan izin, harga, dan
wilayah semuanya di server; aplikasi yang dimodifikasi tidak mendapat hak lebih.

### 16.2 Ancaman utama

| #   | Ancaman | Penanganan |
| --- | ------- | ---------- |
| A1  | Ponsel hilang atau dipinjam | Kunci aplikasi, token di Keychain/Keystore, DB terenkripsi, cabut sesi dari web atau ponsel lain |
| A2  | Jaringan pasar atau Wi-Fi umum disadap | TLS wajib, tanpa HTTP, sertifikat tidak sah selalu ditolak |
| A3  | Refresh token dicuri | Rotasi dan deteksi pemakaian ulang di server; satu pemakaian ganda mencabut sesi |
| A4  | Petugas memalsukan lokasi atau waktu | Tandai lokasi tiruan, kirim akurasi, server memeriksa radius dan jam. Tidak bisa dicegah sepenuhnya di ponsel |
| A5  | Aplikasi tiruan atau dimodifikasi | Penandatanganan toko, tanpa rahasia di aplikasi, izin diputuskan server |
| A6  | Paket pihak ketiga berbahaya | Lockfile, `cargo deny`, pemeriksaan paket Dart, SBOM |
| A7  | Tautan jahat membuka aplikasi | Hanya App Links/Universal Links terverifikasi, parameter divalidasi |
| A8  | Data bocor lewat log, cadangan, tangkapan layar, atau notifikasi | §16.4 STORAGE-2 dan PLATFORM-3 |

### 16.3 OWASP Mobile Top 10 2024

| Risiko | Kebutuhan di aplikasi ini |
| ------ | ------------------------- |
| M1 Improper Credential Usage | Tidak ada kunci, sandi, atau secret OAuth di aplikasi. ID klien Google dan konfigurasi Firebase memang publik, jadi dibatasi per paket dan sertifikat. Sandi tidak disimpan |
| M2 Inadequate Supply Chain Security | Lockfile di-commit; `cargo deny` dan pemindai kerentanan paket Dart di CI; SBOM CycloneDX per rilis; kunci tanda tangan di luar repo |
| M3 Insecure Authentication/Authorization | Semua izin diputuskan server. Menu hanya tampilan. Biometrik membuka aplikasi, bukan menggantikan token |
| M4 Insufficient Input/Output Validation | Tipe domain memvalidasi harga, teks, dan koordinat; semua SQL berparameter; tautan dan data push divalidasi sebelum dipakai |
| M5 Insecure Communication | Hanya HTTPS, TLS 1.2 ke atas, HTTP diblokir di manifest dan ATS; SDK menolak URL selain `https` di build rilis |
| M6 Inadequate Privacy Controls | Lokasi hanya saat mencatat, tanpa izin latar; log dan crash tanpa data pribadi; §17 |
| M7 Insufficient Binary Protections | `--obfuscate`, simbol Rust dibuang dari paket dan disimpan terpisah; hasil diperiksa atas string rahasia |
| M8 Security Misconfiguration | `debuggable=false`, cadangan mati, komponen tidak diekspor kecuali perlu, izin minimum, tanpa menu debug di rilis |
| M9 Insecure Data Storage | Token di Keychain/Keystore, SQLite terenkripsi, foto di folder pribadi, tanpa penyimpanan bersama |
| M10 Insufficient Cryptography | Hanya pustaka teruji; kunci acak 256 bit dari sistem; tidak ada algoritma buatan sendiri |

### 16.4 OWASP MASVS 2.1.0 [DIREVISI]

| Kontrol | Kebutuhan | Bukti |
| ------- | --------- | ----- |
| STORAGE-1 | Refresh token dan kunci DB di Keystore/Keychain, `first_unlock_this_device` di iOS supaya sinkron latar jalan dan tidak pindah lewat cadangan. SQLite dienkripsi | Salin folder aplikasi dari perangkat uji; token dan harga tidak terbaca |
| STORAGE-2 | Tidak ada token, sandi, kode, email, koordinat, atau harga di log, crash, papan klip, saran keyboard, dan cadangan. **[DIREVISI]** Papan klip dikecualikan untuk dua tombol salin 2FA, dengan syarat di KD9. `allowBackup=false`; berkas dikecualikan dari iCloud | Tes log dengan nilai penanda; periksa isi cadangan |
| CRYPTO-1 | AES-256 lewat SQLCipher, TLS lewat `rustls` | `cargo deny` dan tinjauan |
| CRYPTO-2 | Kunci DB dibuat di ponsel, satu per akun, dihapus saat data akun dihapus | Tes: tanpa kunci, DB tidak bisa dibuka |
| AUTH-1 | Kontrak sesi server: rotasi, 2FA, Google dengan `nonce` dan `state` sekali pakai | Alur M1–M12 di task 10 dijalankan dari SDK |
| AUTH-2 | **[DIREVISI]** Kunci aplikasi dengan biometrik, cadangannya PIN perangkat. Pilihan: saat aplikasi ditinggalkan, 1 menit (bawaan), atau 5 menit; tidak ada yang lebih lama. Opsional; wajib bila antrean berisi (K5, KD2, KD3) | Tes perangkat |
| AUTH-3 | Matikan 2FA, kode cadangan, dan ganti sandi meminta sandi lagi. Server sudah mewajibkannya | Tes kontrak |
| NETWORK-1 | HTTPS saja; validasi sertifikat tidak bisa dimatikan, juga lewat konfigurasi | Uji dengan proxy dan sertifikat tidak sah: tidak ada permintaan yang keluar |
| NETWORK-2 | Pinning **tidak** dipakai di rilis 1 (K7) | Dicatat sebagai pengecualian yang diterima |
| PLATFORM-1 | Hanya aktivitas utama yang diekspor. Tautan `https` terverifikasi; tanpa skema `gardalapangan://`. Notifikasi dibuka dari datanya di dalam aplikasi | Periksa manifest; kirim intent dan tautan asing |
| PLATFORM-2 | Tidak ada WebView. Kode etik digambar sebagai teks | Pemeriksaan dependensi |
| PLATFORM-3 | Masuk, Verifikasi, Ganti kata sandi, Verifikasi 2 langkah, dan Atur autentikator memakai `FLAG_SECURE`; iOS menutup pratinjau aplikasi. Isi sandi tersembunyi | Tes perangkat |
| CODE-1 | Android 9 dan iOS 15 minimum; `targetSdk` 36 | Konfigurasi build |
| CODE-2 | Wajib perbarui lewat 426 dan `app/version` | Tes dengan versi lama |
| CODE-3 | Tidak ada kerentanan yang diketahui saat rilis; pengecualian tertulis dengan batas waktu | Pemindaian CI |
| CODE-4 | Balasan server, tautan, dan push dianggap tidak tepercaya; tipe ketat, batas ukuran, tidak ada panic | Tes properti dan fuzz pengurai SDK |
| RESILIENCE-1 | Root atau jailbreak: beri tahu petugas dan catat, tidak memblokir. Banyak petugas memakai ponsel sendiri | Tes di emulator ber-root |
| RESILIENCE-2 | Tanda tangan toko. Play Integrity dan App Attest tidak masuk rilis 1; perlu dukungan server | Pengecualian |
| RESILIENCE-3 | Obfuscation Dart, simbol dibuang | Periksa isi paket |
| RESILIENCE-4 | Tidak dibangun | Pengecualian |
| PRIVACY-1 | Izin diminta saat dipakai: kamera saat foto, lokasi saat mencatat, notifikasi setelah masuk. Aplikasi tetap bisa dipakai bila notifikasi ditolak | Tes perangkat |
| PRIVACY-2 | `X-Device-Id` adalah UUID acak per pemasangan, bukan ID iklan atau nomor perangkat | Tinjauan |
| PRIVACY-3 | Kebijakan privasi di aplikasi dan formulir data toko sesuai isi §17 | Tinjauan |
| PRIVACY-4 | Petugas bisa melihat datanya, keluar, dan menghapus data di ponsel. Permintaan hapus akun ke pengelola | Tes dan prosedur |

Dua batas yang perlu diketahui. Aturan jaringan bawaan Android (`network_security_config`) belum tentu berlaku untuk TLS di Rust, jadi
penolakan sertifikat buatan pengguna diuji sendiri di tahap 0. Sandi sempat menjadi `String` di Dart dan tidak bisa dihapus dari memori
secara pasti; SDK mengosongkan salinannya, dan layar tidak menyimpannya.

## 17. Privasi

| Data | Di ponsel | Dikirim ke | Lama di ponsel |
| ---- | --------- | ---------- | -------------- |
| Harga, pasar, waktu | SQLite terenkripsi | `api-mobile` | Sampai terkirim, lalu cache riwayat |
| Lokasi saat mencatat | SQLite terenkripsi | `api-mobile` | Sampai terkirim |
| Foto bukti | Folder pribadi aplikasi | `api-mobile` | Dihapus setelah tersimpan di server |
| Nama, email, telepon | Cache profil | `api-mobile` | Sampai data akun dihapus |
| Token push | — | `api-mobile`, Firebase | Sampai keluar |
| Laporan crash | Sementara | Pelapor crash (K6) | — |

**[BARU]** "Buka di peta ↗" mengirim koordinat ke aplikasi peta pilihan petugas, hanya setelah diketuk. Peta mini tidak memanggil layanan mana pun.

Foto asli disimpan server apa adanya, termasuk EXIF. Aplikasi memutar foto ke posisi tegak lalu membuang EXIF saat kompresi, karena lokasi sudah dikirim terpisah.
Pemrosesan data petugas perlu ditinjau terhadap UU 27/2022 tentang Pelindungan Data Pribadi oleh pihak yang berwenang; PRD ini bukan
nasihat hukum.

## 18. Notifikasi dan latar

- Token didaftarkan setelah masuk dan saat berganti. Keluar menghapus token, lalu mencabut sesi.
- Isi push hanya `type` dan `id`. Aplikasi mengambil rinciannya lewat SDK, dan mengabaikan `id` yang bukan milik akun (404).
- Peristiwa yang sama bisa datang dua kali; aplikasi menampilkannya sekali.
- Tautan hanya dibaca `DeepLinkRouter`; tautan bawaan Flutter dimatikan karena akan menaruh token di riwayat navigasi.
- Alamat situs ada di `config/<flavor>.json`; nilai Firebase dan Google di `config/<flavor>.local.json`, di luar git.
- Tugas latar hanya memanggil `syncNow()`, saat ada jaringan, dan berhenti rapi bila waktunya habis.

## 19. Build dan rilis

- Android: AAB untuk `arm64-v8a`, `armeabi-v7a`, dan `x86_64`. NDK r28 ke atas, karena Play mewajibkan dukungan halaman memori 16 KB dan
  pustaka Rust adalah kode native. `targetSdk` 36 diwajibkan Play sejak 31 Agustus 2026.
- iOS: arm64 untuk perangkat, ditambah simulator.
- Tiga rasa: `dev`, `staging`, `prod`, dengan ID paket berbeda. Alamat API ditetapkan saat build, tidak bisa diubah pengguna.
  Staging: `https://api-mobile.gardainflasi.id`. Host produksi belum ditentukan.
- Rilis bertahap di Play dan TestFlight. Tag `mobile-vX.Y.Z`, terpisah dari server. `make mobile/rilis` mengunci kontrak pada rilis pertama.
- Kunci tanda tangan dan kunci unggah di penyimpanan rahasia CI, bukan di repo. Simbol Dart dan Rust disimpan per rilis untuk membaca crash.

## 20. Tahap [DIREVISI]

Setiap tahap selesai bila kriterianya lulus, dan tahap 0 serta 2 berhenti untuk ditinjau.

| Tahap | Isi | Selesai bila |
| ----- | --- | ------------ |
| 0. Pembuktian | Proyek kosong di Android dan iOS: masuk, refresh, satu harga luring terkirim dari tugas latar, SQLCipher, proxy ditolak | Daftar di bawah terjawab dengan hasil ukur. **Berhenti untuk ditinjau** |
| 1. Fondasi | Tiga crate, tipe kontrak, galat, sesi; token, gerak, dan komponen §4, §8, §9; router, `TokenVault`; F1 dan F2 tanpa Google | L7, L8, L10, L16 |
| 2. Irisan pertama | F3, F4, F5, F6, F7: dari tugas, catat luring, sampai terkirim dengan foto | L1, L2, L4, L9, L12, L13, L15. **Berhenti untuk ditinjau**; hasilnya contoh fitur lain |
| 3. Fitur petugas | F8, F9, F12 | L3, L5, L6 |
| 4. Akun dan push | F10, F11, F13, Google, kunci aplikasi | L14; uji dengan Firebase dan OAuth asli |
| 5. Rilis | Pengerasan §16, uji MASTG, uji lapangan, toko | L11 dan semua kontrol §16.4 punya bukti atau pengecualian |

Yang harus dibuktikan di tahap 0, karena belum pernah dicoba di proyek ini:

- Callback `TokenVault` bekerja saat SDK dipanggil dari isolate latar, juga saat layar iPhone terkunci.
- Layar dan tugas latar memakai satu SDK atau dua; bila dua, kunci di SQLite cukup.
- Sertifikat buatan pengguna ditolak oleh TLS di Rust pada kedua platform.
- `typify` menerima semua skema `openapi/mobile.json`.
- Tambahan ukuran, waktu mulai, dan pustaka native 16 KB sesuai §1 dan §19.

Bila gagal dan tidak ada jalan keluar yang wajar, SDK ditulis dalam Dart di belakang repository yang sama. `api-mobile` dan layar tidak berubah.

## 21. Risiko

| Risiko | Penanganan |
| ------ | ---------- |
| iOS menunda tugas latar berjam-jam | Sinkron saat dibuka; tampilkan jumlah yang menunggu; ingatkan lewat notifikasi lokal |
| Crash melintasi Dart dan Rust sulit dilacak | Simbol per rilis; panic di Rust ditangkap di batas FFI dan menjadi galat |
| Pembuat ponsel Android mematikan tugas latar | Sama seperti iOS; uji di merek yang dipakai petugas |
| Ponsel rusak sebelum antrean terkirim | Data itu hilang, karena cadangan sengaja dimatikan. Aplikasi mendorong sinkron begitu ada sinyal |
| Cloudflare menantang IP operator | Matikan tantangan untuk host mobile; uji di jaringan operator |
| Kontrak berubah setelah rilis | `make mobile/periksa` menolak perubahan yang merusak setelah `make mobile/rilis` |
| **[BARU]** Input tidak muat di ponsel kecil atau teks besar | Mode ringkas §7.5, golden di setiap perubahan, keypad ciut sebagai cadangan |
| **[BARU]** Layar tanpa desain (§7.17) dibangun berbeda-beda | Hanya komponen §8; minta desainnya sebelum tahap 1 selesai |

## 22. Keputusan

K1–K8 disetujui pemilik proyek pada 27 Des 2026 sesuai kolom Usulan. K9 belum dijawab.

| #   | Pertanyaan | Usulan | Akibat |
| --- | ---------- | ------ | ------ |
| K1  | Pimpinan dan analis ikut rilis 1? Pada 26 Des Anda memutuskan ketiganya masuk v1 | Rilis 2 | 45 endpoint yang ada hanya untuk petugas. Memasukkannya sekarang menunggu kontrak baru di server |
| K2  | Tiga crate SDK, bukan dua | Ya | Arah dependensi dijaga compiler |
| K3  | SQLite dienkripsi dengan SQLCipher | Ya, bila lolos tahap 0 | Build silang lebih rumit. Cadangannya: mengandalkan sandbox sistem, dengan risiko A1 lebih besar |
| K4  | Tingkat keamanan L1 + P + sebagian L2 | Ya | L2 penuh menuntut pinning; R penuh menuntut pertahanan anti-modifikasi |
| K5  | Kunci aplikasi wajib saat antrean berisi (rinciannya kini di KD2) | Ya | Satu langkah lagi saat membuka aplikasi |
| K6  | Pelapor crash | Firebase Crashlytics, dengan penyaringan | Firebase sudah diperlukan untuk push. Data crash keluar ke pihak ketiga |
| K7  | Tanpa certificate pinning di rilis 1 | Ya | Sertifikat tepi dikelola Cloudflare dan bisa berganti; pin yang salah memutus semua petugas sampai mereka memperbarui aplikasi |
| K8  | Login Google di iOS | Android dulu; iOS menyusul | Pedoman App Store 4.8 meminta pilihan masuk setara. Perlu Sign in with Apple di server, atau kepastian bahwa pengecualiannya berlaku |
| K9  | Nama dan ID paket | Belum ada usulan | Dibutuhkan untuk OAuth, Firebase, dan App Links |

Yang harus disiapkan pemilik proyek: akun Play Console dan Apple Developer, ID paket dan sertifikat (K9), klien OAuth Google, proyek
Firebase dan kunci APNs, kebijakan privasi, serta ponsel uji Android kelas bawah dan iPhone.

## 23. Konflik desain dan PRD [BARU]

PRD ini ditulis dengan kolom Usulan sebagai pegangan. Bila keputusannya lain, hanya bagian yang dirujuk yang berubah.

### 23.1 Menunggu pemilik proyek

| #    | Desain | PRD atau server | Usulan |
| ---- | ------ | --------------- | ------ |
| KD1  | Sandi ≥ 12 karakter, angka **atau** simbol | Server: 8 karakter sampai 72 byte, huruf besar, kecil, **dan angka** | Aplikasi meminta 12 karakter dan angka; syarat ketiga menjadi "Mengandung angka". Tanpa ini, sandi bersimbol tanpa angka tercentang hijau lalu ditolak server. Web tetap menerima 8 sampai aturannya disamakan |
| KD2  | Kunci sidik jari bebas dimatikan | K5: wajib bila antrean berisi | Sakelar terkunci selama ada antrean, dengan "Tidak bisa dimatikan selama masih ada entri di HP". "Saat aplikasi ditutup" diartikan begitu aplikasi ditinggalkan |
| KD3  | "Gagal 3 kali, masuk dengan kata sandi" | Sandi hanya bisa diperiksa server; di pasar tanpa sinyal petugas terkunci dari aplikasinya | Setelah 3 kali gagal, minta PIN atau pola ponsel. Copy: "Gagal 3 kali, pakai PIN HP." |
| KD7  | Kode cadangan selalu terlihat, yang terpakai dicoret | Server hanya menyimpan hash dan mengembalikan jumlah sisanya | Daftar tampil sekali saat dibuat, setelah itu hanya "8 dari 10 tersisa". Menyimpan kode di ponsel melemahkan 2FA |
| KD9  | "Salin semua" dan salin kunci rahasia | STORAGE-2: tidak ada kode di papan klip | Izinkan dua tombol itu, ditandai sensitif, dan papan klip dikosongkan setelah 60 detik bila isinya masih sama |
| KD10 | "Pindah ke HP baru" tanpa mematikan 2FA | Tidak ada endpoint; `mfa/setup` menjawab `MFA_SUDAH_AKTIF` | Rilis 1: tombol menjalankan nonaktifkan dengan sandi, lalu atur ulang. Bila `mfa_wajib`, tombol disembunyikan dan petugas diarahkan ke koordinator. Endpoint penggantian menyusul bila dibutuhkan |
| KD26 | Tujuh layar tidak digambar (§7.17) | Dibutuhkan alur bisnis | Dibangun dari komponen yang ada; desainnya menyusul |
| KD27 | Harga ditolak hanya menampilkan alasan | Petugas harus bisa mencatat ulang | Tombol "Catat ulang" di Detail kiriman |

### 23.2 Diselesaikan menurut aturan PRD

| #    | Desain | Yang dipakai | Alasan | Pemutus bila keberatan |
| ---- | ------ | ------------ | ------ | ---------------------- |
| KD4  | "Buka dengan sidik jari" selalu ada di Masuk | Hanya bila sesi masih tersimpan dan terkunci | Biometrik membuka token, bukan menggantikan masuk | Keamanan |
| KD6  | Toast "Harga terkirim" langsung saat ditekan | Setelah server menjawab, paling lama ditunggu 3 detik | Status jujur | Produk |
| KD8  | "Buat kode baru" sekali ketuk | Meminta kata sandi | Server mewajibkannya (AUTH-3) | Keamanan |
| KD11 | Geofence 350 m | `radius_m` tiap pasar dari acuan | Radius adalah data server, 400–600 m di acuan saat ini | Admin data |
| KD12 | Tanpa GPS, dipakai titik di sekitar pusat pasar | Koordinat kosong | Titik karangan memalsukan bukti lokasi | Produk |
| KD13 | "simpan untuk mengganti" tanpa syarat | `PATCH`, hanya sebelum diputuskan, dengan alasan wajib 3–500 karakter. SDK mengisi "Diganti petugas dari layar Input", atau catatan konflik bila ada | Aturan server; desain tidak punya kolom alasan | Produk |
| KD14 | Catatan konflik boleh kosong | Wajib 1–500 karakter | Aturan server | Produk |
| KD15 | "Tautan atur ulang dikirim ke …" | "Bila email terdaftar, …" | Tidak membocorkan email mana yang terdaftar | Keamanan |
| KD16 | Deep link `gardalapangan://` | Dibuka dari data push | Skema khusus bisa diklaim aplikasi lain | Keamanan |
| KD17 | Input muat di 390×844 | Mode ringkas untuk layar pendek | Ukuran asli menutupi 17 px pada 360×740 | Desain |
| KD18 | Beberapa teks 2,15–4,49:1 | Warna diganti (§4.1) | Kontras 4,5:1, juga diminta dokumen desain | Desain |
| KD19 | Teks sampai 130% | Input 130%, layar lain 200% | WCAG 1.4.4 | Desain |
| KD20 | `drift` | SQLite di SDK Rust | Keputusan pemilik proyek: SDK Rust, Flutter menampilkan data | Teknis |
| KD21 | "sejak 3 Nov 2026", "kata sandi salah (1 dari 5)", masuk dengan "sidik jari", "Android 14", bar "Entri terkirim", harga checklist dari ponsel lain | Dihilangkan, atau diganti yang ada | Tidak ada di kontrak API | Produk, bila server perlu ditambah |
| KD22 | Persona Android 10 ke atas | Minimum Android 9 | Cakupan lebih luas tidak merugikan desain | Teknis |
| KD23 | Google di semua ponsel | Android dulu | K8 | Pemilik proyek |
| KD25 | Mode gelap fase 2 | Sama; PRD lama diubah | Desain gelap belum ada | — |
| KD28 | Riwayat tanpa filter status | Push `HARGA_DITOLAK` membuka "Di server" dengan chip "Ditolak" yang bisa dilepas (Usulan) | Satu push bisa mewakili beberapa entri | Desain |
| KD5  | "Keluar tanpa sinkron" menghapus entri | Sama dengan desain | Desain disepakati 27 Des 2026. Hanya lewat tombol merah itu, setelah jumlahnya disebut; foto yang belum terunggah ikut dihitung | Pemilik proyek |
| KD24 | "HTTP 409" dan "Tinjau sebelum dikirim" | Sama dengan desain | Desain disepakati 27 Des 2026. Catatan: harganya sebenarnya sudah tersimpan di server sebagai `KONFLIK`; kalimat bisa diperbaiki kapan saja tanpa mengubah alur | Pemilik proyek |

### 23.3 Pertanyaan terbuka

1. K9: nama dan ID paket.
2. Delapan konflik di §23.1. Pada bagian itu desain tidak bisa diikuti persis karena batas server atau keamanan.
3. Apakah teks Usulan di §7, §10, dan §11, terutama copy izin, disetujui?

## 24. Perbedaan dengan dokumen lama

| Dokumen lama | Sekarang |
| ------------ | -------- |
| `arch/api-mobile.md` §7: kode `UNAUTHORIZED`, `PERMISSIONS_CHANGED`, dan lainnya | Kode di `x-kode-galat`, mis. `TOKEN_TIDAK_VALID`, `IZIN_BERUBAH` |
| Sketsa: konflik dikirim ulang dengan "pertahankan versi saya" | `PATCH` harga atau `POST` catatan (D2, D4) |
| Sketsa: `masuk_google(id_token, nonce)` | `mobile/mulai` memberi `state` dan `nonce`; SDK mengirim `id_token` dan `state` |
| Sketsa: dua crate SDK | Tiga crate (K2) |
| Task 14: `gardalapangan://` untuk notifikasi | Dibuka dari data push di dalam aplikasi; skema tidak didaftarkan |

**Perlu diperbaiki di server sebelum tahap 1:** `VERSI_BERUBAH` dan `BUKAN_KONFLIK` dikirim server (`http-mobile/src/harga/errors.rs`), tetapi tidak
ada di `x-kode-galat`. SDK yang dihasilkan dari daftar itu tidak tahu tindakannya. `KUNCI_DIPAKAI_ULANG` juga tercatat 409, padahal dikirim 422. Dikerjakan di
[tasks-app/00](tasks-app/00-kontrak-galat-server.md).

## 25. Rujukan

- [OWASP MASVS](https://github.com/OWASP/masvs/releases/tag/v2.1.0) dan [OWASP Mobile Top 10 2024](https://owasp.org/www-project-mobile-top-10/2023-risks/)
- [Panduan arsitektur Flutter](https://docs.flutter.dev/app-architecture/guide)
- [flutter_rust_bridge](https://cjycode.com/flutter_rust_bridge/)
- [Target API Google Play](https://developer.android.com/google/play/requirements/target-sdk) dan [halaman memori 16 KB](https://developer.android.com/guide/practices/page-sizes)
- [Pedoman App Store 4.8](https://developer.apple.com/app-store/review/guidelines/)

## 26. Changelog

### Revisi 2, 27 Des 2026

| Bagian | Perubahan | Alasan (layar desain) |
| ------ | --------- | --------------------- |
| Audit | Baru | Diminta prompt penyesuaian |
| §1 | Digabung dengan Tujuan; tiga ukuran pengalaman ditambahkan | 04 Input Harga, 05 Pusat Sinkronisasi |
| §2 | Persona ditambahkan; tabel fitur dipindah ke §2.1 dan merujuk §7; mode gelap keluar dari rilis 1 | Semua |
| §3 | Baru | Prinsip di dokumen desain |
| §4 | Menggantikan §9 lama; token sendiri, bukan token web | Semua; tinta status lebih gelap demi kontras |
| §5, §6 | Baru; alur utama lama diperinci | Prototipe |
| §7 | Baru: 16 layar dan sheet, ditambah daftar layar tanpa desain | 01–08i dan prototipe |
| §8, §9 | Baru | Prototipe |
| §10 | Lima status lama diganti pil desain dan pemetaannya ke SDK | 02, 05, 06 |
| §11 | Baru; foto 2.048 → 1.280 px | 04, sheet Foto dan Lokasi |
| §12 | Baru; kode galat dipetakan ke tempat di layar | 01, 07 |
| §13 | Teks 200% → 130% khusus Input; sentuh 48 dp menjadi area, bukan ukuran tampak | 04 |
| §14 | §5 dan §6 lama; ditambah router, state, paket antarmuka, jeda ulang, aturan hapus antrean | Prototipe; aturan antrean di spesifikasi |
| §15 | §11 lama; ditambah golden, checklist QA, L13–L16 | 04, 08i |
| §16 | §7 lama; AUTH-2, STORAGE-2, dan PLATFORM-3 disesuaikan | 08c, 08d, 08e |
| §17–§22, §24, §25 | §8, §10, §12, §15, §16, §14, §13, §17 lama; hanya nomor dan rujukan, kecuali yang bertanda | — |
| §23 | Baru | Aturan "jangan ubah diam-diam" |

**Dihapus**

| Yang dihapus | Alasan |
| ------------ | ------ |
| "Bawaannya antrean disimpan untuk akun itu" saat keluar | Diganti "Keluar tanpa sinkron" (08i, KD5) |
| "Status jujur. Lima status di layar" | Diganti §10.2 (05, 06) |
| Tema gelap di rilis 1 dan pengujiannya | Tidak ada desainnya (KD25) |
| Paket `camera` | Desain memakai kamera sistem dan galeri (sheet Foto) |
| Layar Perjalanan data dan Kinerja sebagai layar tersendiri | Menjadi bagian Detail kiriman (06) dan Profil (08) |
| Panel "Mode demo · simulasikan sinyal" di prototipe | Alat peraga, bukan fitur |

### Revisi 3, 27 Des 2026

| Bagian | Perubahan | Alasan |
| ------ | --------- | ------ |
| Kepala | `Mobile App.html` ditetapkan sebagai hasil akhir; gambar acuan ditambahkan | Arahan pemilik proyek |
| §4.2, §4.3 | Kerapatan judul, huruf besar, bayangan kartu utama, garis berwarna | Prototipe |
| §7.2, §7.5–§7.7, §7.12, §7.13, §7.15h | Koreksi setelah prototipe dijalankan: letak tombol Verifikasi, tombol simpan ikut ciut, rincian peta mini, bidang tanpa foto, placeholder | Gambar di `tasks-app/acuan` |
| §20 | Tugas (F4) pindah ke tahap 2 | Alur desain kembali ke sheet Detail tugas setelah simpan |
| §23 | KD5 dan KD24 selesai: mengikuti desain | Desain disepakati |

### Revisi 1, 27 Des 2026

PRD pertama; K1–K8 disetujui.

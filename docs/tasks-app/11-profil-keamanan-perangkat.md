# 11 — Profil, keamanan, dan perangkat

**Tahap:** 4 · **Fitur:** F10, F11 · **Bergantung pada:** 04 · **Desain:** PRD §7.14, §7.15 · **Keputusan:** K5, KD2, KD3, KD7, KD9, KD10 · **Server:** [11](../tasks-mobile/11-profil-dan-2fa.md), [12](../tasks-mobile/12-perangkat-dan-riwayat-login.md)

**Gambar:** [14-profil](acuan/14-profil.png), [15c-2fa](acuan/15c-2fa.png), [15c-2fa-nonaktifkan](acuan/15c-2fa-nonaktifkan.png) dan layar statis 08a–08g

## Layar dan alur

| Layar | Aksi | Endpoint |
| ----- | ---- | -------- |
| Profil | Lihat; ubah nama dan telepon | `GET /v1/auth/me`, `PATCH /v1/auth/me` |
| Keamanan | Ganti sandi | `POST /v1/auth/change-password` |
| Keamanan | Aktifkan 2FA | `POST /v1/auth/mfa/setup`, `POST /v1/auth/mfa/verify` |
| Keamanan | Matikan 2FA, kode cadangan baru | `POST /v1/auth/mfa/disable`, `POST /v1/auth/mfa/backup-codes` |
| Perangkat | Daftar sesi, keluarkan satu atau semua yang lain | `GET /v1/auth/sessions`, `DELETE /v1/auth/sessions/{id}`, `POST /v1/auth/sessions/revoke-others` |
| Perangkat | Keluar dari semua perangkat | `POST /v1/auth/logout-all` |
| Riwayat Login, Aktivitas | Daftar berkursor | `GET /v1/auth/me/riwayat-sesi`, `GET /v1/auth/me/aktivitas` |
| Kunci Aplikasi | Aktifkan, buka dengan biometrik atau PIN | Lokal |

Hanya Profil yang terbaca saat luring.

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: use case | `load_profile.rs`, `update_profile.rs`, `set_up_two_factor.rs`, `confirm_two_factor.rs`, `disable_two_factor.rs`, `create_backup_codes.rs`, `load_sessions.rs`, `revoke_session.rs`, `revoke_other_sessions.rs`, `sign_out_everywhere.rs`, `load_sign_in_history.rs`, `load_activity.rs`, `erase_local_data.rs` | Nama berkas dalam `UpperCamelCase` |
| App: repository | `profile/profile_repository.dart`, `security/two_factor_repository.dart`, `security/session_repository.dart` | `ProfileRepository`, `TwoFactorRepository`, `SessionRepository` |
| App: service | `services/device/biometric_service.dart`, `clipboard_service.dart` | `BiometricService`, `ClipboardService` |
| App: layar | `ui/profile/widgets/edit_profile_screen.dart`; `ui/security/widgets/`: `change_password`, `two_factor`, `two_factor_setup`, `devices`, `sign_in_history`, `activity`, `app_lock`, masing-masing `_screen.dart` dengan `_viewmodel.dart` | `EditProfileScreen`, `ChangePasswordScreen`, `DevicesScreen`, `AppLockScreen`, … |

## Task

- [x] SDK: `mfa/verify` mengembalikan sesi baru; token lama diganti di `TokenVault` sebelum layar berikutnya.
- [ ] Aplikasi: 2FA di ponsel yang sama tidak bisa memindai QR. Tawarkan buka aplikasi autentikator lewat `otpauth_url` dan salin rahasia
      dengan penanda isi sensitif; papan klip dikosongkan setelah 60 detik bila isinya masih sama. "Salin semua" kode cadangan sama (KD9).
- [x] Aplikasi: QR digambar dari `otpauth_url`; `qr_svg` tidak dipakai.
- [x] Aplikasi: "Buat kode baru" dan "Nonaktifkan" meminta sandi lewat sheet yang sama (KD8). "Pindah ke HP baru" menjalankan nonaktifkan lalu atur ulang;
      disembunyikan bila `mfa_wajib` (KD10).
- [x] Aplikasi: kode cadangan 2 kolom tampil sekali setelah dibuat; setelah itu hanya "8 dari 10 tersisa" (KD7).
- [x] Aplikasi: matikan 2FA disembunyikan bila `mfa_wajib`.
- [x] Aplikasi: sesi `lokasi_baru` ditandai; sesi ini tidak bisa dikeluarkan dari daftar (`SESI_SEDANG_DIPAKAI`).
- [x] Kunci aplikasi: saat ditinggalkan, 1 menit (bawaan), atau 5 menit. Sakelar tidak bisa dimatikan selama antrean berisi (KD2). Sinkron latar tetap jalan.
- [ ] Tiga kali gagal biometrik: PIN atau pola ponsel, bukan kata sandi (KD3).
- [x] Riwayat login memakai data yang ada saja; "(1 dari 5)" dan "sidik jari" tidak ditampilkan (KD21).
- [x] Kunci aplikasi di ponsel tanpa PIN: jelaskan dan arahkan ke pengaturan ponsel; pencatatan tidak dihalangi.
- [x] "Hapus data di ponsel ini": hapus DB, kunci, foto, dan token akun, setelah peringatan bila antrean berisi.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| K1  | 2FA diaktifkan, keluar, lalu masuk lagi dengan kode baru berhasil |
| K2  | Sesi dicabut dari web saat antrean berisi: diminta masuk lagi, lalu antrean terkirim (L5) |
| K3  | Aplikasi kembali setelah waktu yang dipilih: isi tidak terlihat sebelum kunci dibuka, juga di pratinjau aplikasi |
| K4  | Setelah "Hapus data", tidak ada berkas atau kunci akun yang tersisa |
| K5  | Kode cadangan dan rahasia 2FA tidak bisa ditangkap layar di Android |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| K1 | `two_factor_a_revoked_session_and_erasing` terhadap `api-mobile` sungguhan: aktif, keluar, masuk lagi dengan kode baru |
| K2 | Tes yang sama: sesi dicabut dari sesi lain saat satu harga menunggu, masuk lagi, harga terkirim |
| K3 | `app_lock_test.dart`: terkunci setelah waktu yang dipilih, tidak sebelumnya, lalu kembali ke layar semula. **Pratinjau aplikasi menunggu ponsel** |
| K4 | Tes server yang sama: tidak ada berkas dan kunci akun yang tersisa; `nothing_of_the_account_stays_on_the_phone` |
| K5 | `FLAG_SECURE` dipasang di layar 2FA dan lolos kompilasi. **Menunggu ponsel Android** |

- Dua task belum dicentang karena bagian ponselnya belum terbukti: papan klip yang dikosongkan setelah 60 detik, dan tiga kali gagal lalu PIN.
- Biometrik tidak tersedia, dibatalkan, atau penyimpanan kunci rusak: aplikasi tetap terkunci dengan jalan masuk memakai kata sandi. Antrean tidak disentuh.
- Aplikasi tidak bisa mengetahui sidik jari baru yang ditambahkan di ponsel. Menambahkannya butuh PIN ponsel, dan PIN itu memang bisa membuka aplikasi.
- Sesi terkunci tetap bisa masuk dengan kata sandi, 2FA, atau "Lupa kata sandi".

### Uji di ponsel, Android dan iPhone

| No | Langkah | Harus terjadi |
| -- | ------- | ------------- |
| P1 | Kunci aktif, tinggalkan 1 menit, buka lagi | Minta sidik jari atau wajah; isi tidak sempat terlihat |
| P2 | Buka daftar aplikasi terakhir saat Beranda tampil | Isi tertutup |
| P3 | Tangkap layar di layar 2FA dan kode cadangan (Android) | Ditolak |
| P4 | Gagal tiga kali | Ditawari PIN atau pola ponsel |
| P5 | Batalkan permintaan sidik jari | Layar Masuk dengan tombol "Buka dengan sidik jari"; tidak ada galat |
| P6 | Hapus semua sidik jari di pengaturan, buka aplikasi | Tombol menjadi "Buka dengan PIN HP" |
| P7 | Hapus PIN ponsel, buka aplikasi | Tidak mogok; bisa masuk dengan kata sandi; antrean utuh |
| P8 | Salin kode rahasia 2FA, tunggu lebih dari 60 detik, tempel | Kosong; bila sudah menyalin teks lain, teks itu tetap ada |
| P9 | Buka aplikasi autentikator dari layar atur 2FA | Akun terisi sendiri |
| P10 | Ambil foto dan minta izin lokasi saat kunci "Saat ditinggalkan" | Tidak terkunci di tengah pencatatan |
| P11 | Antrean berisi, matikan sakelar kunci | Tidak bisa; alasannya tampil |
| P12 | "Hapus data di ponsel ini" saat luring | Kembali ke layar Masuk; masuk lagi memuat data dari awal |

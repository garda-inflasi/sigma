# 04 — Masuk dan sesi

**Tahap:** 1 · **Fitur:** F2 · **Bergantung pada:** 03b · **Desain:** PRD §7.1, §7.2, §7.16, §7.17 · **Server:** [task 10](../tasks-mobile/10-masuk-dan-sesi.md)

**Gambar:** [01-masuk-galat](acuan/01-masuk-galat.png), [02-verifikasi](acuan/02-verifikasi.png)

## Layar dan alur

| Layar | Aksi | Endpoint |
| ----- | ---- | -------- |
| Masuk | Email dan sandi | `POST /v1/auth/login` |
| Verifikasi 2 Langkah | Kode atau kode cadangan | `POST /v1/auth/mfa/validate` |
| Lupa Sandi | Minta tautan | `POST /v1/auth/forgot-password` |
| Atur Ulang Sandi | Dari tautan email | `POST /v1/auth/reset-password` |
| Aktivasi | Dari undangan | `POST /v1/auth/aktivasi` |
| Ganti Sandi wajib | `wajib_ganti_password` | `POST /v1/auth/change-password` |
| Aktifkan 2FA wajib | `wajib_setup_mfa` | `POST /v1/auth/mfa/setup`, `POST /v1/auth/mfa/verify` |
| Keluar | HP ini | `POST /v1/auth/logout` |

Semua butuh jaringan. Tombol Google baru muncul di [12](12-push-tautan-dan-google.md).

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/session.rs` | `Session`, `SignInResult`, `RequiredAction` |
| SDK: use case | `sign_in.rs`, `verify_two_factor.rs`, `request_password_reset.rs`, `reset_password.rs`, `activate_account.rs`, `change_password.rs`, `restore_session.rs`, `sign_out.rs`, `sign_out_everywhere.rs`, `set_up_two_factor.rs`, `confirm_two_factor.rs` | Nama berkas dalam `UpperCamelCase` |
| SDK: sesi | `application/session_manager.rs` | `SessionManager`: token, refresh satu jalur, pencabutan tertunda |
| App: repository | `auth/auth_repository.dart`, `device/device_privacy_repository.dart` | `AuthRepository`, `DevicePrivacyRepository` |
| App: layar | `ui/auth/`: `sign_in`, `two_factor`, `forgot_password`, `reset_password`, `activation`, `required_password`, `required_two_factor`, masing-masing `_screen.dart` dan `_viewmodel.dart`; `widgets/sign_out_sheet.dart` | `SignInScreen`, `SignInViewModel`, …, `SignOutSheet` |

## Task

**SDK**

- [x] Use case `SignIn`, `VerifyTwoFactor`, `RequestPasswordReset`, `ResetPassword`, `ActivateAccount`, `ChangePassword`, `SignOut`, `RestoreSession`.
- [x] `SignInResult`: `SignedIn`, `TwoFactorRequired`, atau `ActionRequired` (ganti sandi, aktifkan 2FA). Dua yang terakhir membatasi layar lain.
- [x] Refresh satu jalur sesuai PRD §14.8. Token baru masuk `TokenVault` sebelum dipakai; `refresh_token: null` di balasan berarti token lama tetap dipakai.
- [x] `mfa_token` hanya di memori, dengan batas waktu dari `expires_in`.
- [x] Keluar bekerja tanpa jaringan: token lokal dihapus, pencabutan dikirim saat ada sinyal. Antrean tetap, kecuali petugas memilih "Keluar tanpa sinkron" (KD5).
- [x] Sandi dan kode dikosongkan dari memori Rust setelah dipakai.

**Aplikasi**

- [x] Layar di atas, dengan isi otomatis pengelola sandi dan kode sekali pakai dari sistem.
- [x] `FLAG_SECURE` dan penutup pratinjau iOS di layar sandi dan 2FA.
- [x] Terkunci (423) menampilkan hitung mundur dari `Retry-After`.
- [x] Lupa sandi selalu menjawab "Bila email terdaftar, tautan atur ulang sudah dikirim." (KD15).
- [x] Galat inline dengan guncangan; copy persis PRD §7.1 dan §12.2.
- [x] "Buka dengan sidik jari" hanya tampil bila sesi tersimpan dan terkunci (KD4). Perilakunya selesai di [11](11-profil-keamanan-perangkat.md).
- [x] Tombol "Verifikasi" menempel di bawah layar dan naik bersama keyboard.
- [x] "Pakai kode cadangan" mengganti kotak OTP dengan satu kolom teks.
- [x] Sandi baru: 12 karakter, huruf besar dan kecil, angka (KD1). Syarat dan meter yang sama dipakai di atur ulang, aktivasi, dan ganti sandi.
- [x] Sheet Keluar sesuai PRD §7.16. Bagian antreannya diselesaikan di [07](07-antrean-dan-sinkronisasi.md).

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| M1  | 20 permintaan bersamaan dengan token kedaluwarsa: satu refresh (L7) |
| M2  | Balasan refresh hilang, lalu diulang: sesi tetap hidup |
| M3  | Aplikasi dimatikan tepat setelah refresh: token baru sudah tersimpan |
| M4  | Refresh ditolak: layar Masuk, antrean tetap; masuk lagi dengan akun yang sama melanjutkannya |
| M5  | Kode TOTP yang sudah dipakai ditolak dengan pesan yang jelas (L10) |
| M6  | Akun 2FA tidak bisa membuka layar lain sebelum kode benar |
| M7  | Akun wajib ganti sandi hanya bisa mengganti sandi atau keluar |
| M8  | Sandi dan token tidak ada di log, papan klip, atau pratinjau aplikasi |

## Catatan

Staging belum punya SMTP, jadi email reset dan undangan belum bisa diuji di sana.

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| M1 | `session_manager/tests.rs`: 20 permintaan, satu refresh; juga saat hanya server yang tahu tokennya habis |
| M2 | Tiga balasan refresh hilang berturut-turut, lalu diulang: sesi hidup dengan token yang benar |
| M3 | Bila `TokenVault` gagal menyimpan, token baru tidak dipakai, jadi token lama masih berlaku. Mematikan aplikasi di ponsel sungguhan belum diuji |
| M4 | Sesi berakhir, kunci basis data dan berkas akun tetap, masuk lagi memakai berkas yang sama. Halaman login Wi-Fi yang menjawab 401 tidak mengakhiri sesi |
| M5, M6, M7 | Tes SDK dan `auth_screens_test.dart` |
| M8 | `logs_have_no_secrets.rs` mencakup masuk, atur ulang, dan aktivasi; tes widget memastikan layar rahasia ditandai pribadi. Tangkapan layar dan pratinjau di ponsel fisik **belum** diuji |

- Keluar selalu mencatat pencabutan di `TokenVault` lebih dulu, lalu mengirimnya; jadi jalur online dan luring sama, dan pencabutan yang gagal dikirim saat aplikasi dibuka lagi.
- Bila kunci basis data hilang (Keystore terhapus), berkas lama disisihkan sebagai `.unreadable` saat masuk dan petugas diberi tahu. Tanpa ini akun itu tidak akan pernah bisa masuk lagi di ponsel tersebut.
- Sandi di memori Rust dikosongkan, termasuk isi permintaan. Salinan di memori Dart dan pustaka HTTP tidak bisa dikosongkan dari sini.
- Layar 2FA wajib dan salin rahasia (KD9: ditandai sensitif, hilang setelah 60 detik) dibuat di sini karena akun wajib 2FA tidak bisa bekerja tanpanya; 11 memakainya lagi.
- Tautan email membuka `/reset-password?token=` dan `/activation?token=`; menerimanya dari luar aplikasi ada di 12.
- Tab Profil sementara hanya berisi tombol Keluar sampai 10 dan 11.
- Versi aplikasi menjadi 1.0.0: staging mewajibkan minimal 0.9.0.

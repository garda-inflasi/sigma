# 11 — Profil, kata sandi, dan 2FA

**Tahap:** 3 · **Endpoint:** 12–18 · **Bergantung pada:** 10

## Layar dan alur

| Layar                            | Aksi                            | Endpoint                                     | Saat luring |
| -------------------------------- | ------------------------------- | -------------------------------------------- | ----------- |
| Profil                           | Muat profil                     | `GET /v1/auth/me`                            | Cache       |
| Edit profil                      | Simpan nama dan telepon         | `PATCH /v1/auth/me`                          | Tidak bisa  |
| Ganti kata sandi, gerbang wajib  | Perbarui                        | `POST /v1/auth/change-password`              | Tidak bisa  |
| Atur autentikator, gerbang wajib | QR lalu kode pertama            | `POST /v1/auth/mfa/setup`, `/verify`         | Tidak bisa  |
| Verifikasi 2 langkah             | Kode cadangan baru, nonaktifkan | `POST /v1/auth/mfa/backup-codes`, `/disable` | Tidak bisa  |

## Keadaan sekarang

| Spesifikasi                                              | Kode                                                             |
| -------------------------------------------------------- | ---------------------------------------------------------------- |
| `me`: `kabupaten`, `izin[]`, `kode_etik_versi_disetujui` | `kabupaten_kode`; izin di luar `data`; versi kode etik tidak ada |
| `password_lama`, `password_baru`                         | `old_password`, `new_password`                                   |
| `mfa/verify` → `backup_codes[10]`                        | Ada, ditambah token baru karena sesi diganti                     |
| `mfa/disable` 204                                        | 200                                                              |
| `otpauth_url`                                            | `otpauth_uri`                                                    |
| Telepon salah: 422                                       | 400                                                              |

## Kontrak

- `GET /auth/me` → `id`, `nama`, `email`, `telepon`, `peran {kode, label}`, `kabupaten {kode, nama}`, `lembaga`, `izin[]`, `mfa_aktif`,
  `mfa_wajib`, `kode_cadangan_tersisa`, `wajib_ganti_password`, `wajib_setup_mfa`, `kode_etik_versi_disetujui`.
- `PATCH /auth/me` `{nama?, telepon?}` → profil terbaru. Telepon kosong menghapus nomor. 422 `TELEPON_TIDAK_VALID`, `NAMA_TIDAK_VALID`.
- `change-password` → sesi baru untuk HP ini. 422 `PASSWORD_LAMA_SALAH`, `PASSWORD_LEMAH`, `PASSWORD_SAMA`.
- `mfa/setup` → `qr_svg`, `secret`, `otpauth_url`. 409 `MFA_SUDAH_AKTIF`.
- `mfa/verify` `{code}` → `backup_codes[10]` dan sesi baru. 422 `MFA_KODE_SALAH`.
- `mfa/backup-codes` `{password}` → `backup_codes[10]`. `mfa/disable` `{password}` → 204; 422 `MFA_DIWAJIBKAN` bila akun mewajibkannya.

Konfirmasi kata sandi yang salah dijawab 422, **bukan 401**: aplikasi menganggap 401 sebagai token kedaluwarsa, lalu me-refresh dan
mengulang.

## Task

- [x] Use case `ProfilSaya`, `UbahProfil`, `GantiSandi`, `SiapkanMfa`, `AktifkanMfa`, `KodeCadanganBaru`, `NonaktifkanMfa`; web
      memakainya juga.
- [x] `izin[]` diambil dari basis data saat itu, sama dengan yang dipakai pemeriksaan rute.
- [x] `PATCH` menolak field lain seperti `peran` atau `email` dengan 400, bukan mengabaikannya.
- [x] Ganti sandi dan aktivasi 2FA mencabut sesi lain dan mengirim token baru. Bila balasannya hilang, token lama sudah tidak berlaku;
      aplikasi harus masuk ulang. Tulis perilaku ini di OpenAPI.
- [x] Percobaan konfirmasi sandi dan kode 2FA dibatasi per pengguna.
- [x] Kode TOTP yang sudah dipakai tidak bisa dipakai lagi dalam jendela yang sama; periksa `mfa_langkah_terakhir` juga dipakai saat
      aktivasi.
- [x] Balasan yang memuat `secret` dan `backup_codes` memakai `Cache-Control: no-store` dan tidak masuk log.
- [x] Setiap perubahan diaudit seperti di web.

## Kriteria terima

| ID  | Perilaku                                                                             |
| --- | ------------------------------------------------------------------------------------ |
| U1  | Izin di `me` sama dengan izin yang ditegakkan rute, juga setelah peran diubah admin  |
| U2  | Telepon mengikuti aturan web: `+62`, 8–13 digit, tidak diawali 0                     |
| U3  | Ganti sandi: HP ini tetap masuk dengan token baru, perangkat lain keluar             |
| U4  | Sandi konfirmasi salah: 422, tidak ada yang berubah, dan percobaan berulang dibatasi |
| U5  | 2FA belum aktif sampai kode pertama benar; mengulang `setup` mengganti rahasia lama  |
| U6  | Kode cadangan baru membuat semua kode lama tidak berlaku                             |
| U7  | Akun wajib 2FA tidak bisa menonaktifkannya                                           |
| U8  | Akun yang wajib ganti sandi bisa menyelesaikannya dari gerbang tanpa rute lain       |
| U9  | Tes profil dan MFA web lulus tanpa diubah                                            |

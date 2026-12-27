# 12 — Perangkat dan riwayat login

**Tahap:** 3 · **Endpoint:** 19–23 · **Bergantung pada:** 10

## Layar dan alur

| Layar              | Aksi                        | Endpoint                                                                | Saat luring |
| ------------------ | --------------------------- | ----------------------------------------------------------------------- | ----------- |
| Perangkat dan sesi | Daftar, badge "Lokasi baru" | `GET /v1/auth/sessions`                                                 | Tidak bisa  |
| Perangkat dan sesi | Cabut satu, cabut lainnya   | `DELETE /v1/auth/sessions/{id}`, `POST /v1/auth/sessions/revoke-others` | Tidak bisa  |
| Riwayat login      | Tab Login                   | `GET /v1/auth/me/riwayat-sesi`                                          | Cache       |
| Riwayat login      | Tab Aktivitas               | `GET /v1/auth/me/aktivitas`                                             | Cache       |

## Keadaan sekarang

- Sesi menyimpan IP, user agent, dan waktu. Tidak ada sistem operasi, versi aplikasi, kota, atau tanda lokasi baru. IP dikirim utuh.
- Adapter GeoIP ada dan butuh berkas basis data (`GEOIP_DB_PATH`). Tanpa berkas itu kota tidak diketahui.
- `riwayat-sesi` berisi **daftar sesi**, bukan kejadian `MASUK`, `GAGAL`, `KELUAR`, `REFRESH`.
- Login gagal hanya dihitung per hash email di `kunci_login`; tabel `login_attempts` ada tetapi tidak pernah diisi. Kejadian `GAGAL`
  belum punya sumber data.

## Kontrak

| Endpoint                            | Balasan                                                                                                      |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `GET /auth/sessions`                | `[{id, perangkat, os, versi_app, klien: WEB\|MOBILE, kota, ip_mask, terakhir_aktif, saat_ini, lokasi_baru}]` |
| `DELETE /auth/sessions/{id}`        | 204; sesi ini sendiri 409 `SESI_SEDANG_DIPAKAI`                                                              |
| `POST /auth/sessions/revoke-others` | `{dicabut}`                                                                                                  |
| `GET /auth/me/riwayat-sesi`         | `[{waktu, jenis, metode, perangkat, kota}]`, kursor                                                          |
| `GET /auth/me/aktivitas`            | `[{waktu, aksi, ringkasan}]`, kursor                                                                         |

`browser_app` dari spesifikasi diisi nama peramban untuk sesi web dan `Garda Lapangan` untuk mobile. `kota` bernilai `null` bila GeoIP
tidak tersedia.

## Task

- [x] Migrasi `refresh_tokens`: `perangkat_id`, `perangkat_nama`, `platform`, `versi_app`, `kota`. Nilai ikut dipindah saat rotasi.
- [x] Kota dicari saat sesi dibuat, bukan setiap kali daftar dibuka.
- [x] `lokasi_baru`: kota sesi belum pernah muncul di sesi lain milik pengguna itu dalam 90 hari. Tanpa kota nilainya `false`.
- [x] Login gagal dicatat ke `login_attempts` dengan `user_id` hanya bila email terdaftar, tanpa mengubah jawaban atau waktu
      jawabnya. Pembersihan berkala tabel ini sudah ada di worker.
- [x] Riwayat login digabung dari audit (`LOGIN`, `SSO_LOGIN`, `LOGOUT`, `REVOKE_SESSION`, `TOKEN_REUSE`) dan `login_attempts`.
- [x] `REFRESH` ditampilkan paling banyak satu per sesi, dari waktu terakhir dipakai. Mencatat setiap refresh berarti satu baris tiap 15
      menit per ponsel.
- [x] `ringkasan` aktivitas berupa kalimat Indonesia per jenis aksi. Aksi tanpa kalimat memakai teks umum, bukan nama kode.
- [x] `ip_mask` memakai `mask_ip_partial` dari kernel.
- [x] Bentuk `sessions` dan `riwayat-sesi` di web tidak berubah.

## Kriteria terima

| ID  | Perilaku                                                                                                    |
| --- | ----------------------------------------------------------------------------------------------------------- |
| V1  | Sesi web dan mobile muncul di satu daftar, dan sesi ini bertanda `saat_ini`                                 |
| V2  | Sesi yang dicabut langsung ditolak di permintaan berikutnya, dan refresh-nya gagal                          |
| V3  | Mencabut sesi milik orang lain: 404                                                                         |
| V4  | Keluar dari perangkat lain mengembalikan jumlahnya dan mempertahankan HP ini                                |
| V5  | Login gagal muncul di riwayat pemilik akun; untuk email tak terdaftar tidak ada catatan dan jawabannya sama |
| V6  | Kursor tidak mengulang atau melewatkan kejadian bila dua kejadian berwaktu sama                             |
| V7  | Tanpa berkas GeoIP semua rute tetap 200 dengan `kota: null`                                                 |
| V8  | IP utuh tidak pernah muncul di balasan mobile                                                               |

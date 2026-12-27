# 10 — Masuk dan sesi

**Tahap:** 3 · **Endpoint:** 1–11 · **Bergantung pada:** 01 · **Keputusan:** D6, D7, P2

## Layar dan alur

| Layar                | Aksi                          | Endpoint                                                                                              |
| -------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------- |
| Splash               | Pulihkan sesi                 | `POST /v1/auth/refresh`                                                                               |
| Masuk                | Email dan kata sandi          | `POST /v1/auth/login`                                                                                 |
| Masuk                | Masuk dengan Google           | `GET /v1/auth/sso/status`, `POST /v1/auth/sso/google/mobile/mulai`, `POST /v1/auth/sso/google/mobile` |
| Masuk                | Lupa kata sandi, tautan reset | `POST /v1/auth/forgot-password`, `POST /v1/auth/reset-password`                                       |
| Masuk                | Aktifkan kode undangan        | `POST /v1/auth/aktivasi`                                                                              |
| Verifikasi 2 langkah | Kode atau kode cadangan       | `POST /v1/auth/mfa/validate`                                                                          |
| Keluar               | HP ini, semua perangkat       | `POST /v1/auth/logout`, `POST /v1/auth/logout-all`                                                    |

Hanya refresh yang punya jalur luring: aplikasi masuk dengan data cache dan mencoba lagi nanti. Biometrik sepenuhnya lokal.

```mermaid
sequenceDiagram
  participant A as Aplikasi
  participant M as api-mobile
  A->>M: login
  alt 2FA aktif
    M-->>A: mfa_required, mfa_token
    A->>M: mfa/validate
  end
  M-->>A: access_token, refresh_token, wajib_ganti_password, wajib_setup_mfa
  opt salah satu wajib
    A->>M: change-password atau mfa/setup (rute lain dijawab 403)
  end
```

## Keadaan sekarang

| Spesifikasi                                         | Kode                                                                    |
| --------------------------------------------------- | ----------------------------------------------------------------------- |
| `wajib_setup_mfa`                                   | `mfa_setup_diwajibkan`                                                  |
| Body `device` saat login                            | Tidak dibaca                                                            |
| Aktivasi mengembalikan token; field `kode_undangan` | Hanya pesan sukses; field `token`                                       |
| Lupa kata sandi 202, reset 204, keluar 204          | 200 dengan pesan                                                        |
| `backup_code` terpisah dari `code`                  | Satu field `code` untuk keduanya                                        |
| `POST /logout` dengan `refresh_token`               | Memakai access token; tanpa access token yang berlaku tidak bisa keluar |
| Google `authorize`/`callback`                       | 404 di mobile; penggantinya sudah dibangun (D7)                         |
| `sso/status` → `{google}`                           | `{enabled, provider}` tanpa amplop                                      |

Sudah sesuai: penguncian login per email, pesan galat seragam, sesi 30 hari, rotasi, deteksi pencurian, token web dan mobile saling
menolak.

## Task

- [x] Port dan use case di context `identity`: `Masuk`, `ValidasiMfa`, `MasukGoogle`, `Aktivasi`, `MintaReset`, `ResetSandi`,
      `PerbaruiSesi`, `Keluar`, `KeluarSemua`. Aturan yang sekarang ada di `auth.rs` dan `sesi.rs` pindah ke sini; web memakainya juga.
- [x] Satu DTO sesi untuk login, MFA, Google, dan aktivasi. Saat 2FA diperlukan, `access_token` dan `refresh_token` **tidak dikirim**;
      contoh spesifikasi mengirim keduanya, dan itu akan melewati 2FA.
- [x] Aktivasi langsung menerbitkan sesi, dengan 2FA dan gerbang akun tetap berlaku.
- [x] `mfa/validate` menerima tepat satu dari `code` atau `backup_code`. Kode cadangan sekali pakai.
- [x] `POST /auth/logout`: terima `refresh_token` sebagai bukti bila access token sudah kedaluwarsa. Tanpa token yang dikenal tetap
      204, supaya aplikasi selalu bisa keluar.
- [x] Keluar dan pencabutan sesi juga menghapus token push sesi itu (task 14).
- [x] Lupa kata sandi selalu 202 dengan waktu jawab yang setara untuk email terdaftar dan tidak; email dikirim setelah jawaban.
- [x] Tautan email reset dan undangan membuka aplikasi bila terpasang dan web bila tidak. Memakai tautan `https` yang sama, bukan skema
      `gardalapangan://`, karena skema khusus bisa didaftarkan aplikasi lain. Berkas asosiasi domain disediakan web.
- [x] `device`, `X-Device-Id`, dan `X-App-Version` disimpan di sesi untuk task 12.
- [x] Refresh tidak kena batas laju per IP yang ketat, karena banyak ponsel berbagi IP operator.
- [x] Log tidak memuat token, `id_token`, kode, atau email utuh.

## Kriteria terima

| ID  | Perilaku                                                                                                                           |
| --- | ---------------------------------------------------------------------------------------------------------------------------------- |
| M1  | Email tidak terdaftar dan sandi salah: jawaban sama, 401 `KREDENSIAL_SALAH`                                                        |
| M2  | Lima kali gagal: 423 dengan `Retry-After`, juga saat sandi berikutnya benar                                                        |
| M3  | Akun 2FA tidak menerima token apa pun sebelum kode benar                                                                           |
| M4  | Akun wajib ganti sandi atau setup 2FA hanya bisa memakai rute penyelesaiannya; lainnya 403                                         |
| M5  | Balasan refresh hilang, lalu diulang: pengganti yang sama. Pengganti sudah dipakai, token lama muncul lagi: seluruh sesi dicabut   |
| M6  | 20 refresh bersamaan dengan token yang sama tidak mengeluarkan pengguna                                                            |
| M7  | Reset kata sandi mencabut semua sesi web dan mobile                                                                                |
| M8  | Kode undangan dan token reset hanya berlaku sekali                                                                                 |
| M9  | Google: nonce, tujuan, penerbit, masa berlaku, atau email tak terverifikasi yang salah ditolak; akun tak terdaftar tidak dibuatkan |
| M10 | Keluar dengan access token kedaluwarsa tetap mencabut sesi                                                                         |
| M11 | Akun nonaktif tidak bisa login maupun refresh                                                                                      |
| M12 | Semua tes auth web lulus tanpa diubah                                                                                              |

## Catatan

Perlu disiapkan pemilik proyek: client OAuth Google untuk Android dan iOS. Login Google juga membuat App Store meminta pilihan masuk
setara di iOS; periksa pedoman 4.8 sebelum layar Masuk dikunci.

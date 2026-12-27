# 01 — Kontrak HTTP dan versi aplikasi

**Tahap:** 0 · **Endpoint:** 43 · **Bergantung pada:** 00 · **Keputusan:** D1, D8

## Layar dan alur

| Layar  | Aksi               | Endpoint               | Saat luring                         |
| ------ | ------------------ | ---------------------- | ----------------------------------- |
| Splash | Cek versi minimum  | `GET /v1/app/version`  | Pakai hasil terakhir                |
| Semua  | Versi terlalu lama | 426 dari rute mana pun | Layar blokir dengan tombol ke store |

## Keadaan sekarang

- Sukses `{code, message, data}` dengan bentuk yang berbeda-beda; galat `problem+json`.
- Lapisan luar (`http-core`: batas body, laju, auth, izin, timeout, panic) dan gerbang 404 menulis `problem+json` sendiri. Mengubah
  handler saja tidak cukup untuk menyeragamkan galat.
- Pembatas laju hanya tahu boleh atau tidak, dihitung per IP, dan tidak mengirim sisa jatah.
- Belum ada pemeriksaan versi aplikasi.

## Kontrak

```json
{ "data": {}, "meta": { "request_id": "…" } }
{ "error": { "code": "VALIDASI_GAGAL", "message": "…", "details": { "field": "harga" }, "request_id": "…" } }
```

| HTTP          | `code`                                                                                       | Asal                                  |
| ------------- | -------------------------------------------------------------------------------------------- | ------------------------------------- |
| 400           | `VALIDASI_GAGAL`, `HEADER_WAJIB`                                                             | Bentuk input salah                    |
| 401           | `TOKEN_TIDAK_VALID`, `IZIN_BERUBAH`, `KREDENSIAL_SALAH`, `MFA_KODE_SALAH`, `MFA_KEDALUWARSA` | Auth                                  |
| 403           | `TIDAK_BERIZIN`, `WAJIB_GANTI_PASSWORD`, `WAJIB_SETUP_MFA`                                   | Izin dan gerbang akun                 |
| 404           | `TIDAK_DITEMUKAN`                                                                            | Termasuk milik orang lain             |
| 409, 422      | Kode per fitur, mis. `HARGA_KONFLIK`, `KODE_ETIK_BELUM`                                      | Aturan bisnis                         |
| 413, 415      | `FOTO_TERLALU_BESAR` atau `BODY_TERLALU_BESAR`, `FOTO_FORMAT`                                | Unggahan                              |
| 423           | `AKUN_TERKUNCI`                                                                              | Dengan `Retry-After`                  |
| 426           | `VERSI_KEDALUWARSA`                                                                          | `details`: `min_version`, `store_url` |
| 429           | `TERLALU_BANYAK_PERMINTAAN`                                                                  | Dengan `Retry-After`                  |
| 500, 503, 504 | `KESALAHAN_SERVER`, `LAYANAN_TIDAK_TERSEDIA`, `WAKTU_HABIS`                                  | Tanpa rincian internal                |

`GET /v1/app/version?platform=android|ios` (publik) → `min_version`, `latest_version`, `force_update`, `store_url`, `pesan`.
`force_update` benar bila `X-App-Version` di bawah `min_version`. `store_url` bernilai `null` selama aplikasi belum ada di toko.

**Kesepakatan dengan tim Flutter**

- OS minimum: Android 9.0 (minSdk 28) dan iOS 15.0.
- **Wajib perbarui** (426 atau `force_update: true`): hanya untuk perubahan yang merusak. Tampilkan `pesan`, blokir layar lain, dan jangan
  hapus antrean luring.
- **Disarankan perbarui:** `latest_version` lebih baru daripada yang terpasang dan `force_update` salah. Tawarkan dengan tombol "Nanti";
  petugas tetap bisa bekerja. Bandingkan per angka, bukan sebagai teks (`1.10.0` lebih baru daripada `1.9.0`).
- `store_url: null`: sembunyikan tombol "Perbarui" dan tampilkan `pesan`. Tautannya bisa diisi lewat env tanpa merilis ulang server.

## Task

**Amplop dan galat**

- [x] `http-core`: cara menulis galat menjadi opsi tumpukan. Bawaannya tetap `problem+json`, sehingga web dan admin tidak berubah.
- [x] `http-mobile`: penulis galat untuk bentuk di atas, dipakai seluruh lapisan, gerbang 404, dan 405.
- [x] Pemetaan `ProblemCode` ke `code` mobile dengan `match` tanpa wildcard.
- [x] Tipe balasan `Data<T>` dan `Halaman<T>` (`data`, `next_cursor`), serta extractor JSON, query, path, dan multipart dengan
      penolakan yang seragam.
- [x] Rute yang masih diambil dari `http-api` tetap memakai bentuk web untuk balasan suksesnya. Jangan membungkusnya otomatis;
      rute itu belum menjadi bagian kontrak SDK.

**Header dan versi**

- [x] Baca `X-App-Version`, `X-Platform`, `X-Device-Id`, `Accept-Language` menjadi satu tipe `KlienApp` untuk handler dan log.
- [x] `X-App-Version` dan `X-Platform` wajib di semua rute kecuali `/v1/app/version`; tanpa itu 400 `HEADER_WAJIB`. Bentuk
      `X-Device-Id` divalidasi sebagai UUID.
- [x] Lapis 426 dipasang sebelum auth dan batas laju. `/v1/app/version` dan logout dikecualikan.
- [x] Versi minimum, versi terbaru, tautan store, dan pesan per platform dibaca dari env, divalidasi saat start, dan masuk
      `env.example` serta compose. Tanpa nilai, tidak ada versi yang diblokir.
- [x] Perbandingan versi numerik per bagian (`1.10.0` lebih baru daripada `1.9.0`).

**Batas laju**

- [x] `X-RateLimit-Remaining` di balasan rute yang dibatasi.
- [x] Batas kedua per pengguna setelah autentikasi. Batas per IP di mobile dilonggarkan, kecuali login; ukurannya konfigurasi.
- [x] Redis mati: tetap memakai hitungan di memori seperti sekarang.

**OpenAPI**

- [x] `utoipa` untuk DTO mobile dan subcommand `api-mobile openapi` → `openapi/mobile.json`. Isinya hanya rute yang sudah pindah.
- [x] Tes: himpunan rute di `openapi/mobile.json` sama dengan rute milik `http-mobile`, beserta mode auth dan izinnya.

## Kriteria terima

| ID  | Perilaku                                                                                                     |
| --- | ------------------------------------------------------------------------------------------------------------ |
| K1  | 400, 401, 403, 404, 405, 413, 429, 500, dan 504 memakai bentuk galat yang sama, dari lapisan mana pun        |
| K2  | Bentuk galat `api` web dan admin tidak berubah                                                               |
| K3  | Versi di bawah minimum dijawab 426 walau token juga salah; versi minimum tepat diterima                      |
| K4  | `/v1/app/version` menjawab untuk aplikasi yang diblokir                                                      |
| K5  | Dua pengguna di IP yang sama tidak saling menghabiskan jatah pengguna; percobaan login tetap dibatasi per IP |
| K6  | Galat internal tidak memuat teks SQL, path, atau nama layanan; `request_id` ada di balasan dan log           |
| K7  | `openapi/mobile.json` yang usang menggagalkan `make mobile/periksa`                                          |

## Catatan

- Aplikasi yang kena 426 tidak boleh menghapus antrean luringnya. Tulis ini di deskripsi OpenAPI.
- `X-Device-Id` dikirim klien dan bisa dipalsukan. Pakai untuk tampilan dan token push, jangan untuk keputusan izin.

# 15 — Uji menyeluruh dan rilis

**Tahap:** 5 · **Endpoint:** semua · **Bergantung pada:** semua · **Acuan:** PRD §9, arch §8

## Tujuan

Membuktikan alur petugas dari awal sampai akhir terhadap kontainer sungguhan, lalu memasangnya di staging dengan urutan yang aman.

## Uji alur

Dijalankan terhadap kontainer `api-mobile` dengan basis data sementara, bukan DB dev: `scripts/uji/alur_mobile.py` (± 1 menit).
Skrip membuat PostgreSQL, Redis, penyimpanan foto, `api`, dan `worker` sendiri, lalu menghapusnya.

- [x] **Hari kerja:** login + 2FA → acuan, tugas, kode etik → 10 harga luring → sinkron → foto → tugas selesai → validator di web
      memvalidasi dan menolak → petugas melihat hasilnya.
- [x] **Sinyal putus:** koneksi diputus sebelum, di tengah, dan sesudah server menyimpan, untuk refresh, harga, batch, dan foto.
- [x] **Aplikasi dimatikan:** saat status "Mengirim", lalu dipulihkan dengan `sync/cek`.
- [x] **Konflik:** dua petugas, diselesaikan lewat catatan dan lewat ubah harga.
- [x] **Jam HP salah:** maju 1 hari ditolak dengan pesan jelas; mundur 1 hari diterima dan tercatat beda waktunya.
- [x] **Keamanan:** setiap rute untuk tanpa token, token web, token kedaluwarsa, tanpa izin, milik orang lain, dan versi app lama.
- [x] **Web tidak terganggu:** tes Rust `api`, tes web, dan e2e yang menyangkut harga serta masuk.
      E2E 26 Des 2026: masuk, sesi, penguncian, profil, undangan, detail, dan harga lulus. Tiga tes
      `logout-offline.spec.ts` sempat gagal karena bug lama di form input web: kode etik dimuat ulang di setiap render, sehingga
      centang petugas ditimpa dan `/lapangan/kode-etik` tetap dipanggil setelah keluar. Bug itu sudah diperbaiki.

## Beban dan ketahanan

`scripts/uji/beban_mobile.py` (± 1 menit). Hasil 26 Des 2026 di MacBook (Docker 12 inti), 516.142 entri, 200 petugas, 200 pasar,
kontainer 256 MB. Angka staging bisa berbeda dan diukur terpisah.

Staging, 2026-12-27, 2 inti, satu pengirim berurutan, tabel entri nyaris kosong: p95 di server ≤ 10 ms untuk `POST /lapangan/harga`
(60 permintaan) dan ≤ 5 ms untuk acuan, tugas, dan riwayat (masing-masing 40). Beban bersamaan belum diukur di staging.

| Beban                                    | Hasil                                                                                                   |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| 40 petugas tanpa jeda, harga satuan      | 1.303 per detik; p95 di server ≤ 50 ms, di klien 39 ms                                                  |
| 200 petugas x 50 harga pada detik yang sama | 10.000 harga dalam 7,0 detik, tidak ada yang hilang atau ditolak sementara; p95 per petugas 6,8 detik |
| 24 foto 12 megapiksel bersamaan          | Semua diterima dalam 0,8 detik; puncak memori 175 MB                                                    |
| Dampak ke web (`GET /v1/harga`)          | p95 39 ms tanpa beban, 48 sampai 53 ms selama beban                                                     |

Batas laju dilonggarkan selama pengukuran. Batas per IP (`MOBILE_RATE_LIMIT_IP_PER_MENIT`) bawaannya 12.000 per menit, kira-kira 200
petugas x 60 permintaan di balik satu IP operator (CGNAT); satu batch dihitung satu. Batas per akun tetap 300 per menit dan menghitung
tiap harga dalam batch. Tidak ada batas per perangkat, karena `X-Device-Id` ditulis aplikasi dan mudah diganti.

Percobaan masuk, 2FA, dan reset sandi punya hitungan sendiri, terpisah dari web: `MOBILE_RATE_LIMIT_MASUK_PER_MENIT`, bawaan 60 per
IP. Masuk dengan 2FA memakai 2, jadi 30 petugas per menit di balik satu IP. Akun tetap terkunci setelah 5 sandi salah.

Redis mati: permintaan pertama menunggu paling lama 250 ms, berikutnya langsung memakai cadangan sampai Redis kembali. Batas laju
lalu dihitung per proses, pencabutan sesi dibaca dari basis data, dan pencabutan selama itu dikirim ke Redis begitu pulih. Pantau
`redis_up`, `redis_putus_total`, dan `redis_cadangan_total`.

- [x] Data uji mendekati jumlah nyata sebelum mengukur; tabel entri di dev kosong, sehingga ukuran di sana tidak berarti.
- [x] Sasaran spesifikasi: p95 `POST /lapangan/harga` di bawah 400 ms di sisi server.
- [x] Banyak petugas menyinkron bersamaan setelah sinyal kembali; pantau pool basis data, memori (batas 256 MB), dan dampak ke web.
- [x] Unggah foto bersamaan sampai batas decode; kontainer tidak dimatikan karena memori.
- [x] Redis mati, penyimpanan foto mati, dan basis data mati: jawaban sesuai kontrak dan pulih sendiri.

## Pemantauan

- [x] Metrik: laju dan latensi per rute, hasil sinkron per jenis, waktu dari `dicatat_pada` ke diterima, sebaran `X-App-Version`, push
      terkirim dan gagal.
- [x] Log berisi `request_id`, ID pengguna, dan versi app; tanpa token, email, koordinat, atau harga.
- [x] Sasaran "99% entri luring tersinkron kurang dari 5 menit setelah online" bisa diukur bila aplikasi mengirim `online_at` di
      `sync/batch`: bagian `mobile_sync_online_seconds_bucket{le="300"}` dari `mobile_sync_online_seconds_count`. Tercapai atau tidaknya
      baru diketahui dari ponsel nyata.

## Pemasangan di staging

Setiap langkah menunggu persetujuan pemilik proyek.

- [x] Backup basis data, lalu buktikan bisa dipulihkan. 2026-12-27: `verify-restore.sh`, 136 tabel tanpa selisih, pulih dalam 33 detik.
- [x] Urutan: migrasi (lewat `api`) → `worker` → `api` → `api-mobile`. Worker mendahului pengirim peristiwa (task 14).
      `make deploy` kini menjalankan urutan itu sendiri dan berhenti bila worker baru tidak sehat (`make deploy/uji`).
      2026-12-27, rilis `v20261227-015230`: migrasi 162–166, `worker` menyala 14 detik sebelum `api` dan `api-mobile`.
- [x] `KONFLIK` tidak bisa dihapus dari enum. Rollback berarti kembali ke image lama; uji bahwa image lama membaca entri `KONFLIK`
      tanpa galat. Dicoba lokal dengan `CITRA_API_LAMA` dan `CITRA_MOBILE_LAMA` di `alur_mobile.py`.
- [ ] Env baru: versi app, FCM, Google mobile, `PUSH_JAM_TENANG`, `FOTO_RETENSI_HARI`, batas laju. Periksa `env.example`, compose, dan VM sama.
      Terpasang di staging: versi minimum `0.9.0` dan retensi 365 hari; batas laju dan jam tenang memakai bawaan. Menunggu FCM, Google,
      tautan toko, dan ID paket.
- [ ] Host publik: DNS, `MOBILE_HOST`, dan tantangan peramban Cloudflare dimatikan untuk host itu.
      2026-12-27: `api-mobile.gardainflasi.id` aktif lewat Cloudflare dan Caddy; versi app 200, ETag lalu 304, foto 6 dan 12 MB dijawab
      413, tanpa tantangan untuk user-agent Dart, okhttp, dan reqwest. Tersisa: pastikan aturannya di dasbor Cloudflare, karena
      IP operator seluler bisa diperlakukan lain.
- [ ] Uji asap dari ponsel nyata di jaringan operator. Sisi server sudah diuji lewat tunnel SSH ke staging: foto ke S3 di bawah
      `lapangan/foto/`, foto miring, tolak > 5 MB, konflik dua petugas, sinkron ulang, 2FA, dan ETag. Median harga belum, karena
      belum ada harga tervalidasi.

## Siap dipakai tim Flutter

- [x] `openapi/mobile.json` memuat 45 endpoint (dengan pengganti Google di D7), contoh, dan semua `code` galat.
- [x] Setiap `code` punya teks UI dan aksi klien: ulangi, refresh, buka layar, atau tampilkan. Ada di
      `components.x-kode-galat`; tes gagal bila kode di sumber dan daftarnya berbeda.
- [x] Akun uji per peran di staging dan data tugas contoh: `scripts/uji/akun-staging.sh naik` (dan `turun` setelah selesai).
- [x] Pemeriksa kompatibilitas: setelah rilis pertama, menghapus atau mengubah arti field di `openapi/mobile.json` menggagalkan
      `make mobile/periksa`. Jalankan `make mobile/rilis` saat rilis pertama; sebelum itu tidak ada pembandingnya. Arti field yang
      berubah tanpa mengubah tipenya tidak bisa terdeteksi.

## Kriteria terima

| ID  | Perilaku                                                                        |
| --- | ------------------------------------------------------------------------------- |
| L1  | Alur hari kerja lulus otomatis terhadap image yang akan dirilis                 |
| L2  | Tidak ada entri hilang atau ganda di seluruh skenario sinyal putus              |
| L3  | Ke-45 endpoint punya tes 401, 403 atau 404, dan sukses                          |
| L4  | Hasil beban dilaporkan dengan angka nyata, termasuk bila sasaran tidak tercapai |
| L5  | Rollback ke image sebelumnya pernah dicoba dan berhasil                         |

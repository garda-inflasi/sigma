# Pola `api-mobile`

Status: keputusan 26 Des 2026; sebagian sudah dibangun, lihat catatan di §8. Susunan kode di §2 akan diganti bertahap menurut
[prd-api-mobile.md](../prd-api-mobile.md) setelah PRD itu disetujui.

## 1. Ringkasan keputusan

| Hal                | Pola                                                                                                              |
| ------------------ | ----------------------------------------------------------------------------------------------------------------- |
| Bentuk             | Biner Rust kedua, `apps/api-mobile`, dengan image dan kontainer sendiri                                           |
| Logika bisnis      | Dipakai ulang dari `http-api`, `contexts/*`, dan `postgres-primary`; tidak disalin dan tidak lewat proxy ke `api` |
| Rute | Semua fitur `/v1` web dengan kebijakan yang sama, tanpa rute admin; yang lain dijawab 404 |
| Path               | Tetap `/v1/*`, sama dengan `api`                                                                                  |
| Alamat publik      | Host sendiri, mis. `api-mobile.gardainflasi.id`                                                                   |
| Auth               | Bearer saja, tanpa cookie, CSRF, atau BFF; tabel sesi sama dengan web                                             |
| Kontrak            | `packages/contracts/openapi.yaml`, disaring menjadi `openapi/mobile.json`                                         |
| SDK | Inti Rust di `mobile/rust`, dipanggil Flutter lewat `flutter_rust_bridge`; workspace Cargo sendiri |
| Repo | Satu repo; semua milik mobile di `mobile/`, tanpa kode bersama dengan server (§7) |
| Migrasi basis data | Tetap hanya dijalankan `api`                                                                                      |

```text
Flutter ─► SDK Rust ─────────► Cloudflare ─► Caddy
                                              ├─ api-mobile.gardainflasi.id ─► garda-api-mobile:8080 ─┐
Browser ─────────────────────► Cloudflare ─► Caddy                                                    ├─► PostgreSQL, Redis, R2
                                              └─ app.gardainflasi.id ─► garda-web / garda-api:8080 ───┘
```

Alternatif yang tidak dipilih:

- **Flutter langsung ke `api`.** Paling murah, tetapi 230 operasi (termasuk admin) ikut terbuka untuk klien mobile, dan
  deploy atau gangguan di web ikut mengenai mobile.
- **BFF yang meneruskan ke `api`.** Menambah satu lompatan dan satu titik gagal tanpa memisahkan apa pun: bila `api`
  mati, mobile ikut mati.

Pemisahan kontainer hanya memisahkan proses, deploy, dan batas sumber daya. PostgreSQL dan Redis tetap dipakai bersama.

## 2. Susunan kode

```text
apps/
  api/                      main.rs + rute admin; memakai http-wiring
  api-mobile/               main.rs: serve | healthcheck | openapi
crates/adapters/
  http-core/                (ada) 9 lapis: IP, request id, batas body, header, CORS, laju, auth, CSRF, izin
  http-api/                 (ada) handler /v1/*
  http-admin/               (ada) TIDAK boleh ditautkan ke api-mobile
  http-wiring/              BARU  perakitan bersama, dipindah dari apps/api
  http-mobile/              BARU  gerbang 404 + rute yang memang khusus mobile
packages/
  contracts/openapi.yaml    (ada) sumber kontrak
openapi/mobile.json         BARU  hasil saring, di-commit; satu-satunya jembatan ke mobile
mobile/                     BARU  aplikasi dan SDK, lihat §7
```

### `http-wiring`

Bagian ini sekarang ada di `apps/api/src/{lib,main,ops}.rs` dan akan terduplikasi bila tidak dipindah:

- pembukaan pool, Redis, S3, dan adapter lain menjadi `G1LiveDeps`;
- `bearer_auth`: verifikasi JWT, sesi dicabut, impersonasi, dan izin terkini;
- pembatas laju, `StackConfig`, `audit_impersonated_change`, dan server ops `:9090`.

Pemindahan ini PR refactor tersendiri tanpa perubahan perilaku; tes `apps/api/tests` menjadi penjaganya.
`G1LiveDeps` sudah ditandai usang, tetapi seluruh handler masih memakainya. `api-mobile` ikut memakainya dan pindah
bersama `api` saat task refactor 16 dikerjakan, bukan mendahului.

### `http-mobile`

Router dan kebijakan `http_api` dipakai seluruhnya, ditambah masuk dengan Google versi mobile. Rute admin tidak ikut, dan
rute yang hanya berarti di web didaftarkan di `HANYA_WEB`. Izin, batas body, dan timeout dengan begitu tetap satu sumber.

Gerbang di lapis terluar menjawab 404 untuk rute tanpa kebijakan. Di `http-core/src/stack.rs`, lapis 7 dan 9 hanya
memeriksa rute yang punya kebijakan; tanpa gerbang, rute yang lupa didaftarkan lolos ke handler tanpa autentikasi.

Path tetap `/v1/*` karena aturan wajib ganti sandi, wajib MFA, dan larangan selama impersonasi
(`identity/src/policy.rs`) mencocokkan path persis. Awalan seperti `/mobile/v1` akan melewati aturan itu.

Handler baru hanya ditulis di `http-mobile` bila bentuknya memang berbeda untuk mobile. Aturan bisnis baru tetap di
`crates/contexts/*`.

### Batas yang ditegakkan `xtask check-arch`

| Crate         | Dilarang                         |
| ------------- | -------------------------------- |
| `http-mobile` | `http-admin`, `pg-app`, `pg-ml`  |
| `api-mobile`  | `http-admin`, `ml-core`, `pg-ml` |
| `http-api`    | tambah `http-mobile`             |

## 3. Cakupan rute awal

Pemakai v1: petugas lapangan, pimpinan, dan analis. Rincian layar tetap diputuskan PRD.

| Kelompok                           | Rute                                                                                                | Usulan                                                      |
| ---------------------------------- | --------------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| Masuk dan sesi                     | `/v1/auth/login`, `refresh`, `logout`, `logout-all`, `forgot-password`, `mfa/validate`, `sessions*` | v1                                                          |
| Akun wajib                         | `/v1/auth/me`, `change-password`, `mfa/setup`, `mfa/verify`                                         | v1; tanpa ini akun yang wajib ganti sandi atau MFA terkunci |
| Lapangan                           | seluruh 10 operasi `/v1/lapangan/*`                                                                 | v1                                                          |
| Harga sendiri                      | `GET /v1/harga/saya`, `GET /v1/harga/{id}/riwayat`                                                  | v1                                                          |
| Pantauan (baca) | `/v1/ews`, `/v1/dashboard/operasional/*`, `/v1/dashboard/eksekutif`, `/v1/harga`, `/v1/prediksi` | v1, untuk pimpinan dan analis |
| Baru di server | masuk dengan Google versi mobile, daftar/hapus perangkat push | v1, lihat §5 |
| Validasi, intervensi, cold storage | `/v1/harga/bulk`, `/v1/intervensi*`, `/v1/cold-storage*`                                            | menunggu PRD                                                |
| Tidak dibuka                       | `/admin/v1/*`, impersonasi, impor data, crawler, kendali ML, sumber data                            | —                                                           |

Menu ditentukan izin dari `GET /v1/auth/me`, bukan nama peran. Mahasiswa misalnya tidak punya `dashboard.operasional`,
sedangkan peran pimpinan tidak punya `harga.input`.

## 4. Yang harus dibereskan sebelum mobile memakainya

Ditemukan dengan membaca kode; hanya nomor 10 yang sudah dicoba.

| #   | Temuan                                                                                                      | Akibat                                                                        | Pola perbaikan                                                                                                      |
| --- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| 1   | `POST /v1/lapangan/harga/{id}/foto` tidak memeriksa pemilik entri (`save_lampiran_foto`)                    | Pemegang `harga.input` bisa menempelkan foto ke entri orang lain              | Periksa pemilik/cakupan di transaksi yang sama; di luar cakupan 404. **Berlaku juga untuk `api` yang sedang jalan** |
| 2   | Endpoint foto membaca body mentah, sedangkan web mengirim `multipart/form-data`                             | Foto dari web ditolak 415                                                     | Tetapkan body mentah `image/*` di kontrak; perbaiki klien web bila `/lapangan` dibuka lagi                          |
| 3   | Unggah foto tidak idempoten                                                                                 | Kirim ulang saat sinyal putus menggandakan lampiran                           | Unik `(entri_id, checksum)`; ulangan menjawab lampiran yang sama                                                    |
| 4   | Refresh token yang diulang dalam 10 detik dijawab tanpa `refresh_token`; setelah itu seluruh sesi dicabut   | Satu respons refresh yang hilang di jaringan membuat petugas keluar paksa     | Lihat §5                                                                                                            |
| 5   | Umur refresh token 24 jam (`REFRESH_TTL_HOURS` dan tiga literal `24` di `auth.rs`)                          | Petugas yang luring lebih dari sehari harus masuk ulang                       | Umur sesi menjadi konfigurasi per biner                                                                             |
| 6   | Batas laju dihitung per IP, termasuk `UserOrIp`, karena lapis laju berjalan sebelum auth. Login 10/menit/IP | Banyak ponsel di balik satu IP operator atau kampus saling menghabiskan jatah | Batas IP dilonggarkan di mobile, ditambah batas per pengguna setelah auth. Penguncian per email (5 gagal) tetap     |
| 7   | Balasan login tidak memuat `mfa_setup_diwajibkan`, padahal kontrak menjanjikannya                           | SDK tidak tahu harus membuka layar MFA sebelum kena 403                       | Tambahkan di balasan login                                                                                          |
| 8   | `api` tidak membaca `DB_MAX_CONNECTIONS`; pool selalu 10 (`PgConfig::new`)                                  | Ukuran pool per kontainer tidak bisa diatur dari compose                      | Baca env di `http-wiring`                                                                                           |
| 9   | `STRICT_PROD_CHECK` mewajibkan `ADMIN_CLIENT_KEY`                                                           | `api-mobile` terpaksa memegang kunci admin                                    | Wajibkan hanya untuk biner `api`                                                                                    |
| 10 | `HEAD` ke rute `GET` tidak punya kebijakan di `RouteTable`, sedangkan axum tetap menjalankannya. Sudah dicoba pada tumpukan `http-core` | Autentikasi, izin, dan batas laju terlewati. Body tidak terkirim, tetapi handler yang tidak memeriksa pemanggil sendiri tetap berjalan. **Berlaku juga untuk `api` yang sedang jalan** | `RouteTable::lookup` memperlakukan `HEAD` sebagai `GET`; di mobile sudah tertutup gerbang |

## 5. Autentikasi mobile

- `Authorization: Bearer`; access token 15 menit, sama dengan web. Token disimpan di Keychain/Keystore oleh aplikasi.
- Sesi mobile masuk tabel `refresh_tokens` yang sama, jadi muncul di daftar perangkat dan bisa dicabut dari web.
- **Refresh tahan sinyal putus.** Token pengganti diturunkan server dari token lama (HMAC dengan kunci server), bukan
  acak. Selama pengganti belum pernah dipakai, pengulangan token lama mengembalikan pengganti yang sama. Bila pengganti
  sudah dipakai lalu token lama muncul lagi, itu tetap dianggap pencurian dan sesi dicabut. Konsekuensinya jendela
  pengulangan lebih panjang daripada 10 detik; perlu disetujui bersama umur sesi.
- **Umur sesi 30 hari** sejak refresh terakhir, hanya untuk sesi mobile; web tetap 24 jam. Sesi menyimpan jenis klien
  supaya token mobile yang di-refresh lewat `api` tidak berubah umur, dan sebaliknya.
- **Masuk dengan Google.** Alur web memakai satu `redirect_uri` dan client secret, jadi tidak dipakai ulang. Di mobile,
  SDK Google di perangkat memberi `id_token`; endpoint baru memverifikasinya (tanda tangan, `aud`, `nonce`,
  `hosted_domain`), lalu mengikuti jalur yang sama dengan web: akun harus sudah terdaftar, dan MFA tetap berlaku.
  Pemeriksaan JWKS di `sso-oidc` dipisah menjadi fungsi yang dipakai kedua alur. Butuh client OAuth Android dan iOS.
- **Push.** `langganan_push` khusus Web Push. Mobile butuh tabel perangkat (pengguna, sesi, platform, token), adapter FCM
  yang juga menjangkau iOS lewat APNs, dan pengirim di `worker`. Token perangkat dihapus saat keluar, sesi dicabut, atau
  FCM menyatakannya tidak berlaku. Isi notifikasi cukup jenis dan ID; rinciannya diambil lewat API agar izin tetap diperiksa.
- **iOS.** App Store mensyaratkan pilihan masuk setara (mis. Sign in with Apple) bagi aplikasi yang memakai login pihak
  ketiga, dengan beberapa pengecualian. Periksa pedoman 4.8 sebelum desain layar masuk dikunci.

## 6. Kontrak

Keadaan sekarang:

| Berkas                                                    | Operasi                                   | Bisa untuk SDK?                                     |
| --------------------------------------------------------- | ----------------------------------------- | --------------------------------------------------- |
| `openapi/apiv2.json` + `admin.json` (dari kode)           | 230                                       | Tidak: tanpa skema, body, dan `operationId`         |
| `packages/contracts/openapi.yaml` (tulisan tangan, 3.0.3) | 174, semua ber-`operationId`, 170 bertipe | Ya, tetapi hanya 143 yang cocok dengan rute di kode |

Untuk lapangan, lima operasi belum ada di YAML: unggah dan unduh foto, baca dan setujui kode etik, serta kinerja.

Pola:

1. Operasi mobile di `openapi.yaml` diberi `x-klien: [mobile]`. Hanya bagian ini yang wajib selaras dulu; sisanya tidak
   ikut dibereskan.
2. Skrip menyaringnya beserta skema yang dirujuk menjadi `openapi/mobile.json`.
3. Tes 1: himpunan operasi `openapi/mobile.json` ada di router mobile.
4. Tes 2: balasan nyata tiap rute mobile divalidasi terhadap skemanya, memakai `scripts/uji/rust.sh`. Handler menyusun
   balasan dengan `serde_json::Value`, jadi kompiler tidak menjaga bentuknya; tes inilah penjaganya.

Aplikasi yang sudah terpasang tidak bisa dipaksa ikut deploy. Di `/v1` hanya boleh menambah field atau rute; menghapus
atau mengubah arti berarti `/v2`. SDK mengirim versi aplikasi di header, supaya versi terlalu lama bisa diminta memperbarui.

## 7. Mobile di satu repo, SDK Rust

```text
mobile/
  app/                      Flutter: UI, kamera, GPS, Keychain/Keystore, Google, push, jadwal latar
    rust_builder/           lem build flutter_rust_bridge
  rust/                     workspace Cargo SENDIRI: Cargo.toml, Cargo.lock, rust-toolchain.toml
    crates/garda-sdk/       Rust murni: HTTP, sesi, galat, sinkronisasi; dites dengan cargo test
    crates/garda-sdk-ffi/   lapisan tipis flutter_rust_bridge, tanpa logika
```

### Kenapa satu repo

Kontrak, `api-mobile`, dan SDK berubah dalam satu commit, dan tes bisa menjalankan SDK terhadap server versi yang sama.
Repo terpisah baru lebih baik bila tim mobile berbeda organisasi atau tidak boleh melihat kode server. Karena `mobile/`
berdiri sendiri, memindahkannya kelak cukup dengan `git subtree split`.

### Pagar pemisah

| Yang dipisah | Cara |
| --- | --- |
| Kode | `mobile/rust` dilarang punya dependensi `path` ke luar `mobile/`, dan crate server dilarang merujuk `mobile/`. Dijaga `xtask check-arch` |
| Kontrak | Hanya `openapi/mobile.json` yang menyeberang. Tipe Rust di SDK dihasilkan darinya, bukan diambil dari crate server |
| Dependensi | `Cargo.lock` sendiri; akar memakai `exclude = ["mobile"]`. Tanpa ini mobile ikut masuk build semua Dockerfile Rust |
| Toolchain | `mobile/rust/rust-toolchain.toml` sendiri, karena Cargo dan rustup mewarisi berkas dari folder induk |
| Build image | `mobile/` masuk `.dockerignore`. Jangan di `packages/`: folder itu disalin utuh ke image web dan masuk workspace pnpm |
| Deploy | Server lewat `scripts/deploy`; `sync-source.sh` menyalin folder satu per satu, jadi `mobile/` tidak terkirim ke VM. Aplikasi lewat Play Store/App Store dengan target `make mobile/*` |
| Versi | Tag sendiri, mis. `mobile-v1.0.0`; rilis server dan aplikasi tidak saling menunggu |

Fungsi yang tampak sama, seperti pemeriksaan rentang harga, sengaja tidak dibagi. Server adalah penentu; aplikasi hanya
membantu pengisian, dan nilainya diambil dari `/v1/lapangan/acuan`. Aplikasi yang terpasang selalu lebih tua daripada server,
jadi kode bersama tidak menjamin keduanya sama.

### Pembagian Rust dan Dart

| Rust | Dart / native |
| --- | --- |
| HTTP dan TLS, refresh satu jalur, pemetaan galat | UI, navigasi, state layar |
| Antrean luring (SQLite), idempotensi, konflik, unggah foto | Kamera, kompresi foto, GPS |
| Cache data acuan dan ETag | Penyimpanan token di Keychain/Keystore, diberikan ke Rust lewat callback |
| | Google Sign-In, token FCM, WorkManager/BGTaskScheduler yang memanggil `sinkronkan()` |

Permukaan FFI dijaga kecil: fungsi per kasus pakai (`masuk`, `kirim_harga`, `sinkronkan`), bukan satu fungsi per endpoint.

Imbalannya: antrean dan sesi bisa dites tanpa emulator dan berperilaku sama di Android dan iOS. Biayanya: kompilasi silang
untuk tiap arsitektur, ukuran aplikasi bertambah, dan pelacakan crash melintasi dua bahasa. Karena itu uji dulu dengan
percobaan kecil di perangkat Android dan iOS: masuk, refresh, satu entri luring yang terkirim dari latar belakang. Bila
gagal atau terlalu berat, `garda-sdk` diganti klien Dart tanpa mengubah `api-mobile`.

| Balasan                                              | Perilaku SDK                                                                                       |
| ---------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| 401 `UNAUTHORIZED`, `PERMISSIONS_CHANGED`            | Refresh satu kali (semua permintaan menunggu refresh yang sama), lalu ulangi                       |
| Refresh ditolak 401                                  | Sesi berakhir; **antrean luring tidak dihapus**                                                    |
| Refresh gagal karena jaringan                        | Token lama disimpan, coba lagi nanti                                                               |
| 403 `PASSWORD_CHANGE_REQUIRED`, `MFA_SETUP_REQUIRED` | Galat bertipe; aplikasi membuka layar yang sesuai                                                  |
| 409 dengan `data.versi_server`                       | Hasil `Konflik`, bukan galat; kirim ulang dengan `pertahankan: true` bila petugas memilih versinya |
| 423, 429                                             | Tunggu sesuai `Retry-After`                                                                        |
| 503, 504, putus                                      | Boleh diulang hanya untuk GET atau yang punya `Idempotency-Key`                                    |

Kontrak sinkronisasi mengikuti PWA: `Idempotency-Key` = ID lokal entri, foto menyusul setelah entri mendapat ID, dan
data acuan disegarkan dengan ETag. `Idempotency-Key` diwajibkan SDK, karena server saat ini tidak menolak bila kosong.

## 8. Kontainer dan deploy

| Hal                         | Nilai                                                                                                          |
| --------------------------- | -------------------------------------------------------------------------------------------------------------- |
| Dockerfile                  | `docker/api-mobile.Dockerfile`, mengikuti `api.Dockerfile`                                                     |
| Layanan / kontainer / image | `api-mobile` / `garda-api-mobile` / `garda-api-mobile`                                                         |
| Port                        | `8080` aplikasi, `9090` ops; tidak dipublikasikan ke host                                                      |
| Pengerasan                  | sama dengan `api`: `read_only`, `cap_drop: ALL`, `no-new-privileges`, uid 10001                                |
| Batas awal                  | `mem_limit: 192m`, `cpus: 0.5`, pool DB 8; ukur di staging sebelum dianggap final                              |
| Rahasia                     | `JWT_SECRET`, `AES_KEY`, `DB_APP_*`, `REDIS_*`, `S3_*`, `SMTP_*`. Tanpa `ADMIN_CLIENT_KEY` dan kunci Anthropic |

Tempat yang harus ikut berubah. Baris pertama menggagalkan build layanan lain bila terlewat:

- **Semua Dockerfile Rust** (`api`, `worker`, `ml`, `crawler`): menyalin `apps/*` satu per satu, sehingga anggota
  workspace baru tanpa `COPY` menggagalkan build keempatnya. Hal yang sama di `scripts/deploy/sync-source.sh`.
- **`BACKUP_PENULIS`** di `scripts/backup/garda_backup.py`: daftar kontainer penulis basis data.
- `docker/compose.yaml`, `compose.prod.yaml`, `compose.gateway.yaml`.
- `scripts/deploy/`: `deploy.sh`, `build-local.sh`, `save-images.sh`, `remote-deploy.sh` (tanpa memicu migrasi),
  `rollback.sh`, `logs.sh`.
- `docker/Caddyfile` dan `scripts/deploy/sync-caddy.sh`: blok situs baru, `X-Forwarded-For` ditimpa seperti situs utama.
- Cloudflare: DNS untuk host baru, dan tantangan browser dimatikan di host itu karena aplikasi tidak bisa menjawabnya.

Host sendiri dipilih, bukan `/api/mobile` di `app.gardainflasi.id`, karena alamat ini tertanam di aplikasi yang sudah
terpasang dan aturan Cloudflare-nya berbeda dari web.

> **Keadaan 26 Des 2026.** Tahap 0, 1, 2, 4, bagian Google dari 4a, dan skrip deploy sudah dibangun; lihat
> [api-mobile-sketsa.md](api-mobile-sketsa.md) §2. Atas keputusan pengguna cakupannya semua fitur `/v1` web tanpa admin,
> bukan allowlist kecil. Kontrak (`openapi/mobile.json`), batas laju per pengguna, dan push FCM menyusul lewat
> [tasks-mobile](../tasks-mobile/README.md). Belum: SDK (3a) dan host publik.

## 9. Urutan kerja

| Tahap | Isi                                                                                         | Menunggu PRD? |
| ----- | ------------------------------------------------------------------------------------------- | ------------- |
| 0     | Perbaikan foto (temuan 1 dan 3), balasan login (7), dan `HEAD` (10)                                       | Tidak         |
| 1     | Pindahkan perakitan ke `http-wiring`, termasuk temuan 8 dan 9; `api` tidak berubah perilaku | Tidak         |
| 2     | `http-mobile` + `apps/api-mobile` + kontainer lokal, dengan rute v1                         | Daftar rute   |
| 3     | Kontrak mobile dan dua tes kontrak | Daftar rute |
| 3a    | Percobaan SDK Rust di Android dan iOS, lalu SDK penuh | Tidak untuk percobaannya |
| 4     | Sesi mobile 30 hari dan batas laju (temuan 4, 5, 6) | Tidak |
| 4a    | Masuk dengan Google versi mobile; perangkat push dan pengirim FCM | Jenis notifikasi |
| 5     | Skrip deploy, DNS, Caddy, staging                                                           | Nama host     |

Selesai bila: `cargo xtask check-arch` lulus, rute admin dan tak dikenal dijawab 404, kedua tes kontrak lulus, dan SDK
menjalankan masuk → ambil acuan → kirim harga → foto → putus di tengah refresh → lanjut, terhadap kontainer lokal.

## 10. Keputusan dan yang masih terbuka

Diputuskan 26 Des 2026: pemakai v1 petugas lapangan, pimpinan, dan analis; sesi 30 hari; push dan masuk dengan Google ikut
v1; Android dan iOS; SDK ditulis dalam Rust.

Disetujui: satu repo dengan susunan §7. Sketsa kode, alur, dan tabelnya ada di [api-mobile-sketsa.md](api-mobile-sketsa.md).

Untuk PRD:

1. Apakah pimpinan hanya memantau, atau juga memutus persetujuan intervensi dari ponsel?
2. Kejadian apa saja yang memicu push: EWS, tugas baru, entri ditolak, persetujuan menunggu?
3. Layar pimpinan dan analis mana yang masuk v1?

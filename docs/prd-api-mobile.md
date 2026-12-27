# PRD `api-mobile`

| Atribut  | Nilai                                                                                                                                                                                                                                                          |
| -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Status   | Draf, menunggu persetujuan §11. Kode belum ditulis untuk PRD ini                                                                                                                                                                                               |
| Tanggal  | 26 Des 2026                                                                                                                                                                                                                                                    |
| Dasar    | Branch `feat/api-mobile` (belum di-push) , DB dev, dan pola "modular monolith + hexagonal" dari pemilik proyek                                                                                                                                                |
| Hubungan | Untuk susunan kode, PRD ini menggantikan [arch/api-mobile.md](arch/api-mobile.md) §2 dan ADR-04 di [prd-refactor-rust-architecture.md](prd-refactor-rust-architecture.md). Keputusan sesi, Google, push, SDK, dan deploy di `arch/api-mobile.md` tetap berlaku |

> **Diperbarui 26 Des 2026.** Spesifikasi endpoint Garda Lapangan datang setelah PRD ini. Pekerjaannya dipecah di
> [tasks-mobile/](tasks-mobile/README.md). Untuk 45 endpoint petugas lapangan, keputusan di
> [README §3 dan §4](tasks-mobile/README.md) menggantikan §6 (H4, H5), §7, serta K1, K5, K6, dan K8 di sini, dan urutan tahap di
> README menggantikan §5 dan §10.

## 1. Ringkasan

`api-mobile` adalah API untuk aplikasi Flutter (Android dan iOS) Garda Inflasi, diakses lewat SDK Rust. Fiturnya sama dengan
API web, tanpa rute admin, dengan pemeriksaan keamanan yang sama.

Biner, kontainer, dan loginnya sudah dibangun, tetapi ia menjalankan handler web apa adanya. PRD ini mengubah isinya ke pola
baru: aturan bisnis pindah ke use case per context, dan web serta mobile menjadi dua pintu ke use case yang sama. Pemindahan
dilakukan per context; rute yang belum dipindah tetap berjalan seperti sekarang.

## 2. Konteks proyek

| Isian           | Nilai                                                                                                      |
| --------------- | ---------------------------------------------------------------------------------------------------------- |
| Prefix crate    | Tidak ada. Repo memakai nama polos (`kernel`, `harga`), jadi dipertahankan                                 |
| Kondisi repo    | Sudah ada kode; migrasi bertahap                                                                           |
| Bounded context | 17 crate di `crates/contexts/`; yang dipakai mobile ada di §5                                              |
| Fitur pertama   | Petugas mengirim harga dan melihat kirimannya sendiri                                                      |
| Binary          | `api` (web + admin), `api-mobile`, `worker`; `ml` dan `crawler` tidak disentuh                             |
| Autentikasi     | JWT Bearer dengan tujuan `garda-mobile`, refresh token 30 hari, MFA, Google; izin per rute dari basis data |
| Infra           | PostgreSQL 16, Redis, S3/R2, Valhalla, layanan ML                                                          |
| Modul opsional  | Tidak ada yang baru. Worker dan admin API sudah ada; outbox dan gRPC tidak dibangun                        |
| Bahasa          | Dokumen Indonesia; komentar kode Inggris, mengikuti kode yang ada                                          |

## 3. Pengguna

Menu aplikasi dibentuk dari izin di `GET /v1/auth/me`, bukan dari nama peran.

| Kelompok           | Peran                        | Kebutuhan utama di ponsel                                        |
| ------------------ | ---------------------------- | ---------------------------------------------------------------- |
| Petugas            | `OPS_MAHASISWA`              | Lihat tugas, catat harga saat luring, foto bukti, status kiriman |
| Koordinator        | `OPS_KOORDINATOR`            | Semua di atas, validasi harga, kinerja tim, akui peringatan      |
| Pimpinan           | `STRATEGIS_*`                | Dashboard, peringatan, prediksi, persetujuan intervensi          |
| Analis dan manajer | `MANAJER_*`, `OPS_AGREGATOR` | Pantauan; tindakan sesuai izin masing-masing                     |

`ADMIN_SISTEM` boleh masuk, tetapi rute admin tidak ada di biner ini.

## 4. Tujuan dan batas

**Tujuan**

1. Setiap fitur `/v1` web dapat dipakai dari ponsel dengan izin, cakupan wilayah, dan audit yang sama.
2. Satu aturan bisnis ditulis sekali, dipakai web dan mobile.
3. Balasan mobile bertipe dan terdokumentasi, sehingga tipe SDK bisa dihasilkan.
4. Kontrak web tidak berubah selama pemindahan.

**Di luar cakupan**

- Rute admin, dan login Google versi web.
- Aplikasi Flutter dan SDK; keduanya mendapat PRD sendiri setelah kontrak tahap 1 disetujui.
- Pemindahan `ml`, `crawler`, dan `http-admin` ke pola baru.
- Fitur baru yang belum ada di web, kecuali disetujui di §11.

## 5. Cakupan fitur per context

Jumlah operasi dihitung dari `openapi/apiv2.json` (197). Dua rute Google web diganti dua rute Google mobile, jadi totalnya
tetap 197.

| Tahap | Context                                                                       | Operasi | Isi                                                                   |
| ----- | ----------------------------------------------------------------------------- | ------- | --------------------------------------------------------------------- |
| 1     | `harga` (2 operasi)                                                           | 2       | Kirim harga, kiriman saya                                             |
| 2     | `lapangan`, sisa `harga`                                                      | 19      | Tugas, acuan luring, foto, kode etik, kinerja, validasi dan publikasi |
| 3     | `identity`                                                                    | 23      | Login, refresh, MFA, Google, perangkat, profil                        |
| 4     | `ews`                                                                         | 12      | Peringatan, akui dan eskalasi, preferensi notifikasi                  |
| 5     | `dashboard`, `prediksi`, `kpi`, `siklus`, indikator                           | 32      | Pantauan pimpinan dan analis                                          |
| 6     | `intervensi`, `policy-brief`, `cold-storage`, `spasial`, `kalender`, `master` | 81      | Persetujuan, brief, stok, peta, kalender, data acuan                  |
| 7     | Sumber data, ML, impor, crawler, impersonasi, JWKS, inflasi                   | 28      | Alat kerja analis dan pendukung                                       |

Urutan mengikuti manfaat di lapangan. Halaman lapangan di web sudah ditutup menunggu aplikasi ini, jadi tahap 1 dan 2
didahulukan. Sebelum tahap 3, login tetap berfungsi lewat kode yang sudah ada.

## 6. Irisan pertama: kirim dan lihat harga

**Cerita.** Sebagai petugas, saya mencatat harga di pasar walau tanpa sinyal, lalu tahu apakah kiriman saya diterima.

| Rute                      | Izin          | Hasil                                                       |
| ------------------------- | ------------- | ----------------------------------------------------------- |
| `POST /v1/lapangan/harga` | `harga.input` | 201 tersimpan, 200 kiriman ulang, 409 bentrok               |
| `GET /v1/harga/saya`      | `harga.input` | Kiriman pemanggil, terbaru dulu, halaman `cursor` + `limit` |

**Aturan yang dipertahankan**

- Harga 1 sampai 100.000.000 rupiah; tipe `PRODUSEN` atau `KONSUMEN`; kualitas `PREMIUM`, `MEDIUM`, atau `ASALAN`.
- `lat` dan `lng` diisi berdua atau kosong berdua, dan harus berada di wilayah Aceh.
- Waktu catat paling jauh 5 menit di masa depan.
- Skor anomali, deviasi, dan geofence dihitung server dan menandai entri; tidak menolak kiriman.
- Bentrok: petugas lain mencatat harga berbeda untuk pasar, komoditas, dan tipe yang sama dalam ±3 jam.
- Entri yang cocok otomatis menambah kemajuan tugas petugas.

**Yang berubah**

- `Idempotency-Key` wajib di mobile. Server sekarang menerima kiriman tanpa kunci.
- Pemeriksaan bentrok dikunci per pasar, komoditas, dan tipe. Sekarang dua kiriman bersamaan dapat sama-sama lolos.

**Kriteria terima**

| ID  | Perilaku                                                                                                                              |
| --- | ------------------------------------------------------------------------------------------------------------------------------------- |
| H1  | Kiriman valid menjawab 201 dengan ID dan status `DIAJUKAN`; entri, riwayat status, dan audit tersimpan bersama atau tidak sama sekali |
| H2  | Kunci yang sama dikirim ulang, termasuk bersamaan, menghasilkan satu entri; ulangan menjawab 200 dengan ID yang sama                  |
| H3  | Tanpa `Idempotency-Key` dijawab 400                                                                                                   |
| H4  | Bentrok dijawab 409 `HARGA_BENTROK` beserta versi server; `pertahankan: true` menyimpan dengan tanda bentrok                          |
| H5  | Dua petugas mengirim harga berbeda bersamaan: tepat satu tersimpan, yang lain 409                                                     |
| H6  | Nilai di luar batas dijawab 400 dengan nama field                                                                                     |
| H7  | Tanpa token 401; tanpa izin 403; token web ditolak                                                                                    |
| H8  | `GET /v1/harga/saya` tidak pernah memuat entri orang lain; `limit` paling besar 100                                                   |
| H9  | Tes API web untuk kedua fungsi ini tetap lulus tanpa diubah                                                                           |
| H10 | Basis data mati dijawab 503, bukan 500                                                                                                |

## 7. Kontrak HTTP mobile

Belum ada aplikasi terpasang, jadi bentuknya masih bebas ditetapkan sekali. Usulan:

- Path tetap `/v1/*`. Aturan wajib ganti sandi, wajib MFA, dan larangan impersonasi mencocokkan path persis.
- Balasan sukses berisi datanya langsung, tanpa amplop `{code, data}` seperti web.
- Galat selalu `application/problem+json` dengan `code` stabil, termasuk 409 yang di web berbentuk lain.
- Balasan dan body memakai DTO bertipe, `snake_case`, waktu RFC 3339 UTC. ID angka dikirim sebagai string, seperti sekarang.
- Milik orang lain dijawab 404. `HEAD` mengikuti kebijakan `GET`.
- OpenAPI dihasilkan dari DTO ke `openapi/mobile.json` dan menjadi satu-satunya sumber tipe SDK.
- Setelah aplikasi rilis, `/v1` hanya boleh bertambah.

Balasan sebuah rute berubah sekali, saat contextnya dipindah. SDK hanya boleh memakai rute yang sudah ada di
`openapi/mobile.json`.

## 8. Arsitektur

### 8.1 Keadaan sekarang terhadap pola

| Pola                                     | Sekarang                                                                                                                     |
| ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| R4: `http-<app>` tidak saling bergantung | `http-mobile` bergantung pada `http-api`                                                                                     |
| Use case di context, SQL di adapter      | Aturan kirim harga menyatu dengan SQL di `postgres-primary/src/harga_ops.rs`; port context umumnya tidak dipakai             |
| Perakitan lewat `Arc<dyn Port>`          | `G1LiveDeps` berisi `Option`; lupa merakit baru ketahuan saat 503                                                            |
| DTO bertipe                              | Handler menyusun `serde_json::Value`                                                                                         |
| SQL dicek saat kompilasi                 | Tidak ada `query!` dan `.sqlx/`                                                                                              |
| Sudah sesuai                             | `RoutePolicy` + `matchit`, tumpukan 9 lapis, problem+json, `kernel` murni, `http-admin` terpisah, guard transitif di `xtask` |

### 8.2 Sasaran

```text
apps/api ────────► http-api, http-admin ─┐
                                         ├─► contexts/<nama> ─► kernel
apps/api-mobile ─► http-mobile ──────────┘        ▲
      │                                           │ port keluar
      └─► http-wiring, runtime          pg-app, redis, object-store, …
```

Isi context yang dipindah, dicontohkan `harga`:

```text
crates/contexts/harga/src/
  domain/                 HargaRupiah, Lokasi, aturan validasi dan bentrok (murni)
  application/error.rs    HargaError, RepoError
  application/ports/      inbound: KirimHarga, HargaSaya · outbound: HargaUnitOfWork, HargaTx, HargaQueries
  application/usecases/   satu file per use case, HargaDeps, build()
  testing.rs              port di memori
crates/pg-app/src/repos/harga.rs           PgAppTx, query, klasifikasi galat
crates/adapters/http-mobile/src/harga/     route + handler, dto, errors
apps/api-mobile/src/wiring.rs              harga_use_cases(...)
```

### 8.3 Cara memindahkan satu context

1. Tes perilaku web yang ada dijadikan pagar; yang kurang ditambah lebih dulu.
2. Aturan pindah ke domain dan use case; SQL pindah ke `pg-app`.
3. Handler web memanggil use case baru dengan balasan lama. SQL lama dihapus di tahap yang sama, supaya tidak ada dua versi.
4. `http-mobile` mendapat handler dan DTO sendiri; rute itu tidak lagi diambil dari `http-api`.
5. Tes, OpenAPI, guard, lalu berhenti untuk ditinjau.

Selama masa pindah, `http-mobile → http-api` dicatat sebagai satu pengecualian R4. Pengecualian dihapus di akhir tahap 7.

### 8.4 Penyesuaian terhadap pola

Aturan lain diikuti apa adanya. Yang ini bertabrakan dengan repo dan butuh persetujuan:

| Pola                            | Usulan                                                                                    | Alasan                                                                                       |
| ------------------------------- | ----------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Crate `time`                    | Tetap `chrono`                                                                            | Dipakai seluruh kernel dan context; dua pustaka waktu menambah konversi                      |
| ID UUID v7                      | Entitas lama tetap `BIGINT` buatan DB, dibungkus `Id<Marker>`                             | Skema dan kontrak web sudah memakainya. UUID v7 untuk entitas baru                           |
| `usecases/mod.rs`               | `usecases.rs` + folder                                                                    | Lint repo melarang `mod.rs`                                                                  |
| `scripts/check-architecture.sh` | Perluas `cargo xtask check-arch` dengan R1–R7 dan self-test                               | Guard transitif sudah ada di sana                                                            |
| `postgres-<db>` baru            | Isi `pg-app`                                                                              | Dibuat untuk ini dan belum dipakai siapa pun. `postgres-primary` menyusut seiring pemindahan |
| `migrations/<db>`, tanpa Down   | Tetap `db/migrations` dengan goose                                                        | Dipakai semua layanan dan skrip deploy                                                       |
| Config `figment`                | Tetap env lewat `runtime`                                                                 | `api` dan `worker` memakainya; mengganti keduanya bukan bagian PRD ini                       |
| `justfile`                      | Target di `Makefile`                                                                      | Repo sudah memakai Makefile                                                                  |
| Lint `unwrap_used`, R7          | Ketat untuk context dan modul yang dipindah; kode lama didaftar dan hanya boleh berkurang | Menyalakan sekaligus menggagalkan seluruh repo                                               |

`crates/domain` adalah sisa refactor sebelumnya yang sebagian masih dipakai. Tidak ditambah isinya; bagian yang contextnya
dipindah ikut dilebur ke `crates/contexts`.

## 9. Kebutuhan non-fungsional

| Hal         | Syarat                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------ |
| Keamanan    | Kebijakan rute mobile sama dengan web, dibuktikan tes per rute; rute admin dan tak dikenal 404; tanpa `ADMIN_CLIENT_KEY` |
| Kerahasiaan | Log dan notifikasi tanpa token, email, harga, atau nama                                                                  |
| Ketahanan   | Redis mati tidak mematikan layanan; satu balasan refresh yang hilang tidak mengeluarkan pengguna                         |
| Batas laju  | Ditambah per pengguna setelah autentikasi. Batas per IP saja merugikan ponsel di balik IP operator yang sama             |
| Sumber daya | Batas sekarang 256 MB dan 0,5 CPU; diukur di staging sebelum dianggap final                                              |
| Data lama   | Balasan pantauan memuat waktu datanya, supaya aplikasi bisa menandai data luring                                         |
| Deploy      | Migrasi hanya dijalankan `api`; `api-mobile` memeriksa versi skema di `/readyz`                                          |

## 10. Tahap dan syarat selesai

| Tahap             | Hasil                                                                                                                                |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| 0. Fondasi        | R1–R7 dan self-test di `xtask`, `.sqlx/`, extractor dan problem+json dengan data tambahan, OpenAPI mobile, satu perintah pemeriksaan |
| 1. Irisan pertama | §6 lengkap, lalu **berhenti untuk ditinjau**                                                                                         |
| 2–7               | Per context sesuai §5; ditinjau di tiap akhir tahap                                                                                  |

Sebuah tahap selesai bila:

- setiap kriteria terima punya tes yang menyebut perilakunya;
- format, clippy `-D warnings`, tes, `sqlx prepare --check`, guard, dan `cargo deny` lulus;
- `openapi/mobile.json` sama dengan hasil generate;
- tes API web lulus tanpa diubah;
- laporan memuat berkas yang berubah, hasil nyata setiap perintah, asumsi, dan sisa pekerjaan.

Repo belum punya CI. Tahap 0 menyediakan perintah lokalnya; memasang CI memerlukan keputusan terpisah.

## 11. Keputusan yang diperlukan

**Menentukan desain, perlu dijawab sebelum tahap 0**

| #   | Pertanyaan                                                    | Usulan                                                                       |
| --- | ------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| K1  | Bentuk balasan mobile: baru (§7) atau sama persis dengan web? | Baru. Belum ada aplikasi yang harus dijaga, dan SDK mendapat tipe yang jelas |
| K2  | Setuju dengan penyesuaian di §8.4?                            | Ya                                                                           |
| K3  | Fitur pertama: kirim dan lihat harga?                         | Ya                                                                           |

**Celah produk yang ditemukan; dijawab sebelum tahapnya**

| #   | Keadaan sekarang                                                                                                    | Usulan                                                          | Tahap |
| --- | ------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | ----- |
| K4  | Tidak ada fitur untuk membuat tugas lapangan. Tabel tugas di dev kosong, jadi layar tugas akan kosong               | Koordinator membuat tugas dari web, memakai izin `tugas.kelola` | 2     |
| K5  | Entri yang dikembalikan ke `DRAF` tidak bisa diperbaiki; petugas hanya bisa mengajukannya lagi apa adanya           | Petugas boleh mengubah entri miliknya selama `DRAF`             | 2     |
| K6  | Persetujuan kode etik dicatat, tetapi server tetap menerima harga tanpa persetujuan                                 | Tolak kiriman sampai versi aktif disetujui                      | 2     |
| K7  | Notifikasi peringatan hanya untuk pemegang `ews.akui`. Pimpinan tidak punya izin itu, jadi tidak pernah menerimanya | Penerima cukup `ews.lihat`, atas pilihan sendiri                | 4     |
| K8  | Kejadian apa yang mengirim push selain peringatan?                                                                  | Tugas baru dan entri ditolak; ditambah lainnya bila perlu       | 4     |

## 12. Risiko

| Risiko                                                                                        | Penanganan                                                                     |
| --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| Memindah aturan harga mengubah perilaku web                                                   | H9; pindah dan hapus SQL lama di tahap yang sama                               |
| Pemindahan berhenti di tengah dan meninggalkan dua pola, seperti `crates/domain` dan `pg-app` | Tiap tahap berdiri sendiri dan bisa dirilis; pengecualian R4 tercatat di guard |
| Balasan rute berubah saat dipindah                                                            | SDK hanya memakai `openapi/mobile.json`                                        |
| Dokumentasi kedua pola membingungkan                                                          | PRD ini menjadi acuan susunan kode                                             |

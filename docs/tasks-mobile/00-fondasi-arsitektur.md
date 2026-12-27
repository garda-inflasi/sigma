# 00 — Fondasi arsitektur

**Tahap:** 0 · **Endpoint:** — · **Bergantung pada:** — · **Acuan:** PRD §8, §10

## Tujuan

Pagar dan alat yang dipakai semua fitur sudah berjalan sebelum aturan bisnis pertama dipindah. Tidak ada perilaku API yang
berubah.

## Keadaan sekarang

- `cargo xtask check-arch` sudah menelusuri dependensi transitif, tetapi belum memuat R1–R7 lengkap.
- `crates/pg-app` ada (382 baris) dan belum dipakai siapa pun.
- Tidak ada `query!` dan `.sqlx/`. Tidak ada CI.
- `http-mobile` bergantung pada `http-api`.

## Task

**Guard**

- [x] R1–R3: `kernel` dan `contexts/*` bebas dari `tokio`, `sqlx`, `redis`, `axum`, `tower`, `hyper`, `reqwest`, `rustls`,
      serta dari adapter, `runtime`, `apps`, dan `testkit`. Periksa dulu pelanggaran yang sudah ada dan laporkan.
- [x] R4: `http-<app>` tidak saling bergantung. Catat `http-mobile → http-api` sebagai satu pengecualian bernama.
- [x] R5: `api-mobile` tidak memuat `http-admin`, `ml-core`, `pg-ml` (sudah ada, pertahankan).
- [x] R6: `testkit` tidak dipakai sebagai dependensi normal.
- [x] R7: tidak ada `SELECT *`, `SELECT alias.*`, `RETURNING *`. Pelanggaran lama masuk daftar yang hanya boleh berkurang.
- [x] Self-test: tiap aturan diberi satu pelanggaran buatan dan guard harus gagal.

**Basis data**

- [x] Putuskan pemisahan `pg-app` dan `postgres-primary`: `pg-app` memakai pool yang sama, dirakit dari `http-wiring`.
- [x] `PgAppTx` membungkus satu transaksi; di-drop tanpa commit berarti rollback.
- [x] Satu fungsi klasifikasi `sqlx::Error`: gangguan koneksi dan SQLSTATE `08*`, `53*`, `57P*`, `57014`, `40001`, `40P01`
      menjadi `Unavailable` (503); sisanya `Internal` (500).
- [x] Pencatatan audit yang ada (`audit_tx`) dapat dipakai dari `PgAppTx`, dengan rantai hash yang sama.
- [x] `sqlx` dengan data luring `.sqlx/`. `SQLX_OFFLINE=true` harus berlaku juga di semua Dockerfile Rust, karena build image tidak
      punya basis data.

**Kernel dan lint**

- [x] `Id<Marker>` untuk ID `BIGINT` lama (JSON berupa string desimal) dan untuk UUID.
- [x] `ValidationError { field, violation }`.
- [x] Lint `unwrap_used` dan `expect_used` aktif untuk crate context yang dipindah dan modul baru.

**Perintah pemeriksaan**

- [x] `make mobile/periksa`: format, clippy `-D warnings`, tes lewat `scripts/uji/rust.sh`, `sqlx prepare --check`, guard,
      `cargo deny`, dan kecocokan `openapi/mobile.json`. Berhenti di kegagalan pertama dan memeriksa ruang disk lebih dulu.

## Kriteria terima

| ID  | Perilaku                                                                                              |
| --- | ----------------------------------------------------------------------------------------------------- |
| F1  | Setiap aturan R1–R7 terbukti gagal saat dilanggar dan lulus di repo sekarang                          |
| F2  | Transaksi `pg-app` yang tidak di-commit tidak meninggalkan data                                       |
| F3  | Basis data mati menghasilkan `Unavailable`; pelanggaran constraint tidak                              |
| F4  | Image `api`, `api-mobile`, `worker`, `ml`, dan `crawler` tetap bisa dibangun tanpa koneksi basis data |
| F5  | Kontrak dan tes API web tidak berubah                                                                 |

## Catatan

`crates/domain` tidak ditambah isinya. Bagian yang contextnya dipindah dilebur ke `crates/contexts` di task fitur masing-masing.

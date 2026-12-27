# 02 — Fondasi SDK Rust

**Tahap:** 1 · **Fitur:** — · **Bergantung pada:** 01 · **Keputusan:** K2

## Hasil

Tiga crate dengan arah dependensi yang dijaga compiler, tipe kontrak yang dihasilkan, dan galat yang sudah berupa tindakan.

```text
mobile/rust/crates/
  garda-sdk/           domain/  application/{ports,usecases}/  kontrak/   (tanpa reqwest, tanpa SQLite)
  garda-sdk-adapters/  transport/  simpanan/  jam.rs
  garda-sdk-ffi/       perakitan dan tipe untuk Dart
```

## Task

**Pagar**

- [x] Workspace, `Cargo.lock`, dan `rust-toolchain.toml` sendiri. Akar repo memakai `exclude = ["mobile"]`; `mobile/` masuk `.dockerignore`.
- [x] `xtask check-arch`: `mobile/rust` tanpa `path` ke luar `mobile/`, dan crate server tidak merujuk `mobile/`.
- [x] Clippy menolak `unwrap`, `expect`, `panic`, dan `todo` di luar tes. `cargo deny` sendiri untuk workspace ini.
- [x] `make app/periksa`: format, clippy, deny, tes, dan pemeriksaan tipe hasil generate.

**Kontrak dan galat**

- [x] Tipe dari `openapi/mobile.json`. CI menghasilkan ulang dan gagal bila berbeda.
- [x] Peta `x-kode-galat` ke `Aksi` dihasilkan dari kontrak: `Refresh`, `Ulangi`, `BukaLayar(layar)`, `Tampilkan`.
- [x] Kode tak dikenal: tindakan dari status HTTP dan pesan umum. Field balasan yang tidak dikenal diabaikan.
- [x] Amplop `{data, meta}` dan `{error}` dibuka di satu tempat; `request_id` ikut di galat.

**Transport**

- [x] Port `Transport` dan adapter `reqwest` + `rustls`. Hanya `https` di build rilis; tidak ada pilihan untuk mematikan validasi sertifikat.
- [x] Header di semua permintaan: `X-App-Version`, `X-Platform`, `X-Device-Id` (UUID per pemasangan), `Accept-Language`.
- [x] Timeout sambung 10 detik; total 30 detik, 60 detik untuk foto. Ukuran balasan dibatasi.
- [x] Ulang otomatis hanya untuk `GET` dan permintaan ber-idempotensi, dengan backoff acak dan `Retry-After`.
- [x] Log SDK tidak memuat token, sandi, kode, email, koordinat, atau harga.

**Simpanan**

- [x] Port `Simpanan` dan adapter SQLite terenkripsi, satu berkas per akun, kunci dari `BrankasToken`.
- [x] Skema bernomor versi; migrasi dalam satu transaksi.
- [x] Cache umum: isi, `ETag`, dan waktu server per sumber data.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| D1  | Menambah `reqwest` ke `garda-sdk` menggagalkan `make app/periksa` |
| D2  | Kontrak berubah tanpa tipe dihasilkan ulang: CI gagal |
| D3  | Setiap kode di `x-kode-galat` punya tindakan; kode karangan tidak menyebabkan panic |
| D4  | Penanda rahasia yang dikirim lewat setiap fungsi tidak muncul di log pada tingkat apa pun |
| D5  | Balasan rusak, terpotong, atau sangat besar menjadi galat bertipe |
| D6  | URL `http://` ditolak di build rilis |

## Hasil, 27 Des 2026

`make app/periksa` lulus (29 tes SDK), `make mobile/periksa` lulus dalam satu putaran (959 tes). Repo belum punya layanan CI, jadi "CI gagal" berarti kedua perintah itu gagal.

| ID | Bukti |
| -- | ----- |
| D1 | `reqwest` ditambahkan ke `garda-sdk`: `check-arch` gagal, "di luar lapisannya" |
| D2 | Field baru dan aksi galat yang diubah di kontrak: `tipe.rs` dan `kode_galat.rs` dinyatakan usang |
| D3 | Tes membaca semua kode dari kontrak; kode karangan memakai tindakan menurut status |
| D4 | `log_tanpa_rahasia.rs`: 7 penanda dan kunci basis data tidak ada di log TRACE, termasuk log pustaka |
| D5 | Balasan rusak, terpotong di setiap byte, bersarang dalam, dan melebihi batas |
| D6 | Diuji di profil rilis; alamat lokal pun ditolak |

Build rilis berhasil untuk Android arm64 (5,7 MB sebelum kompresi) dan iOS arm64. Belum dijalankan di ponsel.

Yang perlu diketahui:

- Kode Dart belum dihasilkan, karena `mobile/app` baru ada di 03. Callback brankas ke Dart dipasang di 04; port, tiruan, dan use case-nya sudah ada.
- Penyedia TLS tetap `ring`. rustls menandainya usang karena belum mendukung pertukaran kunci pascakuantum. Penggantinya, `aws-lc-rs`, perlu diuji ulang di Android dan iOS (B5, B8).
- `chrono` tidak dipelihara lagi (RUSTSEC-2026-0543, tanpa celah keamanan). Dikecualikan di `deny.toml`, sama dengan server.

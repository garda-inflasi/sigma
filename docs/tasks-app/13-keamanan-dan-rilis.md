# 13 — Keamanan, uji lapangan, dan rilis

**Tahap:** 5 · **Fitur:** semua · **Bergantung pada:** semua · **Keputusan:** K4, K6, K7

## Rantai pasok dan build

- [ ] CI: `cargo deny`, pemindaian kerentanan paket Dart, pemindaian rahasia, dan SBOM CycloneDX per rilis.
- [ ] Pemeriksaan bahwa tidak ada paket HTTP Dart yang dipakai kode aplikasi.
- [ ] Build rilis: `--obfuscate`, simbol Dart dan Rust disimpan terpisah, `debuggable=false`, NDK r28 ke atas.
- [ ] Kunci tanda tangan di penyimpanan rahasia CI.
- [ ] Crashlytics dengan penyaringan: tanpa email, koordinat, harga, atau isi balasan. Crash uji dari Dart dan Rust terbaca.

## Keamanan

- [ ] Satu bukti untuk setiap baris tabel MASVS di PRD §16.4, disimpan bersama rilis.
- [ ] Pengecualian NETWORK-2, RESILIENCE-2, dan RESILIENCE-4 ditandatangani pemilik proyek dengan tanggal tinjau ulang.
- [ ] Daftar uji MASTG untuk L1 dan P, ditambah L2 untuk penyimpanan dan autentikasi.
- [ ] Fuzz pengurai balasan, data push, dan tautan.
- [ ] Tinjauan oleh orang yang tidak menulis kodenya.

## Uji lapangan

- [ ] Ponsel nyata di jaringan operator: masuk, 20 harga luring, foto, konflik dengan dua ponsel, 2FA, push.
- [ ] Merek Android yang dipakai petugas, termasuk yang agresif mematikan tugas latar.
- [ ] Cloudflare tidak menantang IP operator untuk host mobile. Menutup kotak "Host publik" dan "ponsel nyata" di
      [15](../tasks-mobile/15-uji-dan-rilis.md).
- [ ] Checklist QA per layar di PRD §15.2.
- [ ] Teks 130% di Input dan 200% di layar lain, kurangi gerakan, TalkBack, VoiceOver, dan keterbacaan di bawah matahari.

## Rilis

- [ ] `make mobile/rilis` mengunci kontrak, tepat sebelum rilis pertama.
- [ ] Kebijakan privasi, formulir data Play dan App Store, serta cara meminta penghapusan akun.
- [ ] Isi `MOBILE_*_STORE_URL` setelah aplikasi ada di toko.
- [ ] TestFlight dan jalur uji Play, lalu rilis bertahap dengan syarat berhenti: sesi tanpa crash < 99,5% atau ada entri hilang.
- [ ] Akun uji staging dimatikan (`scripts/uji/akun-staging.sh turun`) setelah pengujian selesai.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| X1  | Pembaruan dari versi sebelumnya dengan antrean berisi: tidak ada yang hilang (L11) |
| X2  | Folder data yang disalin dari ponsel uji tidak memuat token, harga, atau koordinat yang terbaca |
| X3  | Proxy dengan CA buatan pengguna: tidak ada permintaan yang keluar |
| X4  | L1–L16 di PRD §15.1 lulus di Android dan iPhone nyata |
| X5  | Sinkron < 5 menit setelah daring diukur dari `mobile_sync_online_seconds`, dan hasilnya dilaporkan walau di bawah sasaran |

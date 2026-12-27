# 03 — Fondasi aplikasi Flutter

**Tahap:** 1 · **Fitur:** F1 · **Bergantung pada:** 02 · **Keputusan:** K9

## Layar dan alur

| Layar | Aksi | Fungsi SDK | Saat luring |
| ----- | ---- | ---------- | ----------- |
| Splash | Siapkan SDK, pulihkan sesi, cek versi | `start` (`GET /v1/app/version`, `POST /v1/auth/refresh`) | Pakai hasil terakhir |
| Perbarui Aplikasi | Tombol ke toko bila `store_url` ada | — | Tetap memblokir |
| Tawaran perbarui | "Nanti" atau "Perbarui" | — | — |

```mermaid
flowchart LR
  S["Splash"] --> V{"Versi"}
  V -- "wajib" --> B["Perbarui Aplikasi"]
  V -- "cukup, atau luring" --> K{"Sesi"}
  K -- "ada" --> T["Tugas"]
  K -- "tidak ada" --> M["Masuk"]
```

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| App: config | `app_config.dart` | `AppConfig` |
| App: routing | `routing/router.dart`, `routes.dart` | `routerProvider`, `Routes` |
| App: service | `services/sdk/sdk_service.dart`, `services/device/token_vault_service.dart` | `sdkProvider`, `TokenVaultService` |
| App: repository | `app_version/app_version_repository.dart` | `AppVersionRepository` |
| App: layar | `ui/startup/widgets/startup_screen.dart`, `update_required_screen.dart`; `view_models/startup_viewmodel.dart` | `StartupScreen`, `UpdateRequiredScreen`, `StartupViewModel` |

`AppConfig`, `sdkProvider`, `AppVersionRepository`, `StartupScreen`, dan `StartupViewModel` sudah ada.

## Task

Kerangka sudah ada di `mobile/app`: proyek Android dan iOS, jembatan ke `mobile/sdk`, dan layar awal yang memanggil cek versi.

- [ ] Struktur `lib/` dan penamaan sesuai PRD §14.2, dan pemeriksaan impor untuk aturan R1–R3 di PRD §14.3.
- [ ] Rasa `dev`, `staging`, `prod` dengan ID paket berbeda dan alamat API dari build. Sampai K9 dijawab, pakai `id.gardainflasi.lapangan` dan jangan
      unggah ke toko; ID di toko tidak bisa diganti.
- [ ] Pemetaan `ErrorAction` ke layar di satu tempat: `perbarui-aplikasi`, `masuk`, `ganti-sandi`, `aktifkan-2fa`, `kode-etik`, `selesaikan-konflik`.
- [ ] Implementasi `TokenVault` di atas Keychain dan Keystore, plus kunci DB acak 256 bit per akun.
- [ ] Router sesuai PRD §14.5: tab dengan `StatefulShellRoute`, push di atas nav, penjaga sesi. Tautan asing jatuh ke layar awal.
- [ ] Splash, Perbarui Aplikasi, dan tawaran perbarui belum ada desainnya (KD26); isi minimumnya di PRD §7.17.
- [ ] Android: `allowBackup=false`, aturan ekstraksi data, HTTP diblokir, `targetSdk` 36. iOS: berkas data dikecualikan dari iCloud, tanpa
      pengecualian ATS.
- [x] Lint, `flutter analyze`, dan tes masuk `make app/check`.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| U1  | Luring dengan sesi tersimpan: layar Tugas terbuka dari cache |
| U2  | `force_update` atau 426 dari permintaan mana pun: layar Perbarui, dan antrean utuh (L8) |
| U3  | `store_url: null`: tidak ada tombol, `pesan` tampil |
| U4  | `latest_version` lebih baru tanpa `force_update`: ditawarkan sekali per versi, bisa ditunda; `1.10.0` lebih baru daripada `1.9.0` |
| U5  | View yang mengimpor repository atau SDK menggagalkan pemeriksaan |
| U6  | Keystore rusak atau terhapus: diminta masuk lagi, bukan crash |

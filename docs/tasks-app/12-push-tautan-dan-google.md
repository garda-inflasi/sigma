# 12 — Push, tautan, dan Google

**Tahap:** 4 · **Fitur:** F13, Google di F2 · **Bergantung pada:** 08, 09, 10, 11 · **Keputusan:** K8, K9 · **Server:** [14](../tasks-mobile/14-notifikasi-push.md), [10](../tasks-mobile/10-masuk-dan-sesi.md)

Menunggu pemilik proyek: K9, proyek Firebase, kunci APNs, dan klien OAuth Google. Bagian SDK bisa selesai lebih dulu dengan tiruan.

## Layar dan alur

| Pemicu | Aksi | Endpoint |
| ------ | ---- | -------- |
| Setelah masuk, token berganti | Daftarkan token | `POST /v1/devices/push-token` |
| Keluar | Hapus token, lalu logout | `DELETE /v1/devices/push-token/{id}` |
| Ketuk notifikasi | Buka layar terkait | — |
| Tombol Google (Android) | Masuk | `GET /v1/auth/sso/status`, `POST /v1/auth/sso/google/mobile/mulai`, `POST /v1/auth/sso/google/mobile` |
| Tautan email | Atur ulang sandi, aktivasi | `https://<PUBLIC_HOST>/reset-password`, `/aktivasi` |

| `type` | Layar |
| ------ | ----- |
| `TUGAS_BARU`, `TUGAS_TENGGAT` | Tugas, lalu sheet Detail tugas |
| `HARGA_DITOLAK` | Riwayat "Di server" dengan chip "Ditolak" (KD28) |
| `HARGA_KONFLIK` | Perlu dicek |
| `KODE_ETIK_BARU` | Kode Etik |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: use case | `register_push_token.rs`, `remove_push_token.rs`, `start_google_sign_in.rs`, `sign_in_with_google.rs` | `RegisterPushToken`, `RemovePushToken`, `StartGoogleSignIn`, `SignInWithGoogle` |
| App: service | `services/device/push_service.dart`, `deep_link_service.dart`, `google_sign_in_service.dart` | `PushService`, `DeepLinkService`, `GoogleSignInService` |
| App: routing | `routing/notification_router.dart`, `deep_link_router.dart` | `NotificationRouter`, `DeepLinkRouter` |

## Task

**Push**

- [x] Izin notifikasi diminta setelah masuk, dengan alasan. Ditolak: aplikasi tetap lengkap.
- [x] `type` dan `id` divalidasi; jenis tak dikenal membuka layar awal. Peristiwa yang sama tampil sekali.
- [x] Notifikasi untuk akun yang sudah keluar diabaikan.
- [x] `HARGA_DITOLAK` bisa mewakili beberapa entri, sedangkan `id` hanya entri pertama. Karena itu yang dibuka daftarnya, bukan detailnya.

**Tautan**

- [x] App Links dan Universal Links hanya untuk dua halaman di atas. Skema `gardalapangan://` tidak didaftarkan.
- [x] Token dari tautan tidak masuk log, analitik, atau riwayat navigasi.
- [ ] Isi `MOBILE_ANDROID_APP_ID`, `MOBILE_ANDROID_CERT_SHA256`, dan `MOBILE_IOS_APP_ID` di server; pakai sidik jari kunci penandatanganan
      Play, bukan hanya kunci unggah.

**Google**

- [x] Alur `start_google_sign_in` → Google dengan `nonce` → `sign_in_with_google` mengirim `id_token` dan `state`. Lanjut ke 2FA bila diperlukan.
- [x] Tombol hanya tampil di Android dan bila `sso/status` menjawab `google: true`.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| N1  | Lima jenis notifikasi membuka layar yang benar dari keadaan mati, latar, dan tampil |
| N2  | Setelah keluar, tidak ada notifikasi akun itu yang tampil |
| N3  | Isi notifikasi di layar terkunci tidak memuat harga, nama, atau pasar |
| N4  | Tautan dengan domain, path, atau parameter asing tidak mengubah apa pun |
| N5  | Google dibatalkan pengguna: kembali ke layar Masuk tanpa galat |
| N6  | Akun Google yang tidak terdaftar: pesan untuk menghubungi koordinator |

## Hasil, 27 Des 2026

Kodenya selesai dan diuji dengan tiruan. Tanpa proyek Firebase dan klien Google, fitur itu mati dan bagian lain tetap lengkap.

| ID | Bukti | Di ponsel |
| -- | ----- | --------- |
| N1 | `notification_router_test.dart`: lima jenis dari keadaan mati, latar, dan tampil | Belum, menunggu Firebase |
| N2 | Tes yang sama: tanpa sesi tidak ada yang dibuka; token dihapus saat keluar (`push_repository_test.dart`) | Belum |
| N3 | Isi disusun server tanpa harga, nama, atau pasar ([task 14](../tasks-mobile/14-notifikasi-push.md)) | Belum |
| N4 | `deep_link_router_test.dart`: 16 bentuk tautan asing ditolak; token tidak ada di alamat rute | Belum, menunggu isian server |
| N5 | `google_sign_in_test.dart` | Belum, menunggu klien Google |
| N6 | Tes yang sama: pesan server tampil apa adanya | Belum |

- Build Android dan iOS `staging` berhasil. Manifest APK memuat `https`, `app.gardainflasi.id`, dua path itu saja, dan `autoVerify`.
- Tautan bawaan Flutter dimatikan, karena akan menaruh token di riwayat navigasi.
- Tautan dibuka saat masih masuk: tidak ada yang berubah, petugas diminta keluar dulu.
- Google di iOS tidak ikut dalam build (K8). Pustakanya juga bentrok dengan pustaka Firebase.
- **Batas yang diketahui:** keluar saat luring, notifikasi masih bisa muncul sampai pencabutan sesi sampai di server. Isinya tetap umum.
- **Batas yang diketahui:** di Android, sidik SHA-1 yang salah terlihat sama dengan "dibatalkan". Bila tombol Google tidak berbuat apa-apa, periksa SHA-1 lebih dulu.

### Yang harus disediakan pemilik proyek

| Yang dibutuhkan | Ditaruh di | Masuk git |
| --------------- | ---------- | --------- |
| K9: ID paket final | `build.gradle.kts`, `project.pbxproj` | Ya |
| Proyek Firebase dengan aplikasi Android dan iOS per flavor | `mobile/app/config/<flavor>.local.json`, contoh di `local.example.json` | Tidak |
| Kunci APNs (`.p8`) | Diunggah ke Firebase Console | Tidak |
| Akun layanan FCM | `FCM_SERVICE_ACCOUNT` di `.env` server | Tidak |
| Klien OAuth Google jenis Web | `SSO_GOOGLE_CLIENT_ID` dan `SSO_GOOGLE_CLIENT_SECRET` di server; ID yang sama di `GOOGLE_SERVER_CLIENT_ID` pada `<flavor>.local.json` | Tidak |
| Klien OAuth Google jenis Android | Google Cloud Console: ID paket dan SHA-1 kunci Play serta kunci unggah | — |
| Tautan email | `MOBILE_ANDROID_APP_ID`, `MOBILE_ANDROID_CERT_SHA256` (kunci Play), `MOBILE_IOS_APP_ID` di server | Tidak |
| Akun Apple Developer | Kemampuan Push dan Associated Domains pada ID aplikasi, lalu penandatanganan di Xcode | Tidak |

`google-services.json` dan `GoogleService-Info.plist` tidak dipakai; nilainya disalin ke `<flavor>.local.json`.

### Uji di ponsel

1. **Push:** masuk, setujui izin, lalu picu kelima jenis dari server uji. Ulangi saat aplikasi tampil, di latar, dan dimatikan.
2. **Keluar:** keluar, lalu picu lagi. Tidak ada yang tampil. Masuk dengan akun lain; hanya kabar akun itu yang datang.
3. **Layar terkunci:** isinya tidak memuat harga, nama, atau pasar.
4. **Tautan Android:** `adb shell pm verify-app-links --re-verify <id paket>`, lalu `adb shell pm get-app-links <id paket>` harus menjawab `verified`.
   Buka tautan reset dari aplikasi email.
5. **Tautan iPhone:** pasang build yang ditandatangani, lalu buka tautan dari Mail. Halaman lain di situs yang sama tetap dibuka Safari.
6. **Google:** masuk dengan akun terdaftar, akun dengan 2FA, akun tidak terdaftar, lalu batalkan pemilih akun.

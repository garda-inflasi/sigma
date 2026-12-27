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

- [ ] Izin notifikasi diminta setelah masuk, dengan alasan. Ditolak: aplikasi tetap lengkap.
- [ ] `type` dan `id` divalidasi; jenis tak dikenal membuka layar awal. Peristiwa yang sama tampil sekali.
- [ ] Notifikasi untuk akun yang sudah keluar diabaikan.
- [ ] `HARGA_DITOLAK` bisa mewakili beberapa entri, sedangkan `id` hanya entri pertama. Karena itu yang dibuka daftarnya, bukan detailnya.

**Tautan**

- [ ] App Links dan Universal Links hanya untuk dua halaman di atas. Skema `gardalapangan://` tidak didaftarkan.
- [ ] Token dari tautan tidak masuk log, analitik, atau riwayat navigasi.
- [ ] Isi `MOBILE_ANDROID_APP_ID`, `MOBILE_ANDROID_CERT_SHA256`, dan `MOBILE_IOS_APP_ID` di server; pakai sidik jari kunci penandatanganan
      Play, bukan hanya kunci unggah.

**Google**

- [ ] Alur `start_google_sign_in` → Google dengan `nonce` → `sign_in_with_google` mengirim `id_token` dan `state`. Lanjut ke 2FA bila diperlukan.
- [ ] Tombol hanya tampil di Android dan bila `sso/status` menjawab `google: true`.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| N1  | Lima jenis notifikasi membuka layar yang benar dari keadaan mati, latar, dan tampil |
| N2  | Setelah keluar, tidak ada notifikasi akun itu yang tampil |
| N3  | Isi notifikasi di layar terkunci tidak memuat harga, nama, atau pasar |
| N4  | Tautan dengan domain, path, atau parameter asing tidak mengubah apa pun |
| N5  | Google dibatalkan pengguna: kembali ke layar Masuk tanpa galat |
| N6  | Akun Google yang tidak terdaftar: pesan untuk menghubungi koordinator |

# 14 — Notifikasi push

**Tahap:** 4 · **Endpoint:** 44, 45 (baru) · **Bergantung pada:** 03, 10 · **Keputusan:** D5, P3, P6

## Layar dan alur

| Pemicu                        | Aksi aplikasi               | Endpoint                                                           |
| ----------------------------- | --------------------------- | ------------------------------------------------------------------ |
| Setelah masuk, token berganti | Daftarkan token             | `POST /v1/devices/push-token`                                      |
| Keluar (sheet)                | Hapus token, sebelum logout | `DELETE /v1/devices/push-token/{id}`                               |
| Ketuk notifikasi              | Buka layar terkait          | `gardalapangan://tugas/{id}`, `gardalapangan://riwayat/{harga_id}` |

| `data.type`      | Kapan                                | Penerima                       |
| ---------------- | ------------------------------------ | ------------------------------ |
| `TUGAS_BARU`     | Tugas dibuat atau dipindah (task 03) | Petugas tugas itu              |
| `TUGAS_TENGGAT`  | 1 jam sebelum tenggat, belum selesai | Petugas tugas itu              |
| `HARGA_DITOLAK`  | Validator menolak                    | Pemilik entri                  |
| `HARGA_KONFLIK`  | Entri tersimpan `KONFLIK`            | Pemilik entri (P6)             |
| `KODE_ETIK_BARU` | Versi baru aktif                     | Semua yang punya `harga.input` |

## Keadaan sekarang

- Hanya ada Web Push (VAPID) untuk EWS, dengan antrean `ews_notifikasi`.
- `outbox` dan relay-nya ada di worker. **Relay menganggap jenis peristiwa yang tidak dikenal sebagai galat**, lalu memindahkannya ke
  dead letter setelah beberapa percobaan. Worker baru harus terpasang sebelum API mengirim peristiwa baru.

## Kontrak

- `POST /devices/push-token` `{token, platform, device_id, topik[]}` → `{id}`; 201 baru, 200 diperbarui. `device_id` harus sama dengan
  `X-Device-Id`. `topik` berisi jenis di atas; kosong berarti semua.
- `DELETE /devices/push-token/{id}` → 204; milik orang lain 404.

Isi pesan: `data {type, id}` ditambah judul dan teks umum, mis. "Ada harga yang perlu diperiksa". Tanpa harga, nama, atau pasar, karena
tampil di layar terkunci. Rincian diambil lewat API setelah dibuka.

## Task

**Data**

- [x] Migrasi `perangkat_push`: pengguna, sesi (`family_id`), `device_id`, platform, token unik, topik, waktu. Satu baris per
      pengguna dan `device_id`.
- [x] Migrasi `notifikasi_perangkat`: antrean kirim per perangkat dengan status, percobaan, dan kunci unik per peristiwa dan
      perangkat, mengikuti pola `ews_notifikasi`.
- [x] Token yang didaftarkan akun lain di HP yang sama berpindah ke akun baru.

**Peristiwa**

- [x] `HARGA_DITOLAK` dan `HARGA_KONFLIK` ditulis ke `outbox` dalam transaksi perubahan statusnya. Penolakan massal menghasilkan satu
      notifikasi ringkas per petugas, bukan satu per entri.
- [x] `TUGAS_TENGGAT` dan `KODE_ETIK_BARU` dihasilkan job worker; tiap tugas atau versi hanya sekali per pengguna.
- [x] Relay mengubah peristiwa menjadi baris `notifikasi_perangkat` tanpa memanggil jaringan, karena relay berjalan dalam transaksi.

**Pengirim**

- [x] Adapter `fcm` (HTTP v1) untuk Android dan iOS. Kunci akun layanan lewat env, tidak pernah masuk log. Tanpa kunci, notifikasi
      dicatat dan tidak diulang.
- [x] Job worker mengklaim antrean, mengirim di luar transaksi, mengulang dengan backoff, dan menghapus token yang dinyatakan tidak
      berlaku.
- [x] Hanya mengirim ke perangkat yang sesinya masih hidup. Notifikasi yang sudah lewat gunanya (tugas selesai, konflik beres)
      dibatalkan sebelum dikirim.
- [x] Antara pukul 21.00 dan 06.00 WIB hanya `TUGAS_TENGGAT` yang dikirim langsung; sisanya menunggu pagi. Disetujui 26 Des 2026 dan bisa diubah lewat
      `PUSH_JAM_TENANG` (`21:00-06:00`, atau `mati`). Dulu **usulan**, belum ada di
      spesifikasi.

## Kriteria terima

| ID  | Perilaku                                                                                                                           |
| --- | ---------------------------------------------------------------------------------------------------------------------------------- |
| Q1  | Mendaftar ulang dari HP yang sama mengganti token, tidak menambah baris                                                            |
| Q2  | Keluar, sesi dicabut, atau sandi direset menghentikan push ke HP itu, juga bila `DELETE` tidak sempat terpanggil                   |
| Q3  | Akun lain masuk di HP yang sama: notifikasi akun lama tidak sampai ke sana                                                         |
| Q4  | Penolakan yang dibatalkan (rollback) tidak menghasilkan push                                                                       |
| Q5  | Worker mati di tengah kirim: tidak ada peristiwa hilang; pesan ganda memakai kunci yang sama sehingga aplikasi bisa mengabaikannya |
| Q6  | FCM mati: harga dan validasi tetap berjalan                                                                                        |
| Q7  | Token tidak berlaku dihapus dan tidak dicoba lagi                                                                                  |
| Q8  | Isi pesan tidak memuat harga, nama, atau pasar                                                                                     |
| Q9  | Web Push EWS tetap bekerja seperti sebelumnya                                                                                      |

## Catatan

Perlu disiapkan pemilik proyek: proyek Firebase, kunci akun layanan, dan kunci APNs. Adapter bisa diuji dengan server tiruan
sebelum itu; pengiriman nyata tidak.

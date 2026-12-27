# 07 — Antrean dan sinkronisasi

**Tahap:** 2 · **Fitur:** F7 · **Bergantung pada:** 06 · **Desain:** PRD §7.10, §7.16, §10 · **Server:** [09](../tasks-mobile/09-sinkronisasi.md), [06](../tasks-mobile/06-foto-bukti.md)

**Gambar:** [10-sinkronisasi](acuan/10-sinkronisasi.png), [10-sinkron-berjalan](acuan/10-sinkron-berjalan.png), [10-sinkron-selesai](acuan/10-sinkron-selesai.png), [16-keluar](acuan/16-keluar.png)

Lanjutkan ke [08](08-tugas.md); tahap 2 baru ditinjau setelah alur utamanya utuh.

## Layar dan alur

| Layar | Aksi | Endpoint |
| ----- | ---- | -------- |
| Pusat Sinkronisasi | Lihat antrean, Sinkron sekarang, ulangi satu entri | `POST /v1/lapangan/sync/cek`, `POST /v1/lapangan/sync/batch` |
| Pusat Sinkronisasi | Foto menunggu, "foto hanya Wi-Fi" | `POST /v1/lapangan/harga/{id}/foto` |
| Pil sinkron, badge Riwayat, banner luring | Lima keadaan menurut prioritas PRD §10.1 | — |
| Sheet Keluar | "Sinkron dulu, lalu keluar", "Keluar tanpa sinkron" | — |

Pemicu: aplikasi dibuka, sinyal kembali saat tampil, setelah Simpan, tombol, dan tugas latar.

Kirim satuan `POST /v1/lapangan/harga` tidak dipakai layar: satu harga tetap lewat `sync/batch`, supaya hanya ada satu jalur kirim.
Endpoint itu dicatat sebagai pengecualian di tes cakupan kontrak.

## Hasil per entri

| `status_http` | Kode | Keadaan antrean |
| ------------- | ---- | --------------- |
| 201, 200 | — | `photoPending` bila ada foto, selain itu `done` |
| 409 | `HARGA_KONFLIK` | `conflict`, dengan `harga_id` dan rinciannya |
| 422 | `KODE_ETIK_BELUM` | `pending`, lalu layar kode etik |
| 422 | `ACUAN_TIDAK_AKTIF`, `TUGAS_TIDAK_COCOK`, `WAKTU_MASA_DEPAN`, `KOORDINAT_DI_LUAR_ACEH` | `rejected`, bisa diperbaiki |
| 422 | `KUNCI_DIPAKAI_ULANG` | `rejected`; catat ulang membuat `local_id` baru |
| 400 | — | `rejected`; laporkan sebagai cacat aplikasi |
| 429, 5xx | — | `pending` |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/sync_queue.rs` | `EntryState`, `PhotoState`, `QueueEvent`, `next_state` |
| SDK: use case | `sync_now.rs`, `watch_sync_queue.rs` | `SyncNow`, `WatchSyncQueue`; `SyncTrigger`, `SyncSummary` |
| App: repository | `sync/sync_repository.dart` | `SyncRepository`, `syncQueueProvider` |
| App: service | `services/device/background_sync_service.dart`, `connectivity_service.dart` | `BackgroundSyncService`, `ConnectivityService` |
| App: layar | `ui/sync/widgets/sync_screen.dart`, `view_models/sync_viewmodel.dart` | `SyncScreen`, `SyncViewModel` |

## Task

**SDK**

- [x] Mesin status sebagai fungsi murni: keadaan + kejadian → keadaan baru + pekerjaan. Semua transisi di PRD §14.9.
- [x] Putaran sinkron enam langkah dengan satu pelaksana. Pemicu kedua ikut menunggu putaran yang sedang jalan.
- [x] Batch ≤ 50 item **dan** ≤ 256 KB, `dicatat_pada` terlama dulu, dengan `online_at`.
- [x] Setiap hasil disimpan sebelum batch berikutnya dikirim.
- [x] Foto satu per satu, hanya bila `harga_id` ada, kunci `<local_id>:foto`. 413, 415, dan 422 meminta foto ulang tanpa menyentuh harganya.
- [x] Berkas foto dihapus setelah balasan 200 atau 201, atau `foto_ada` dari `sync/cek`.
- [x] Jeda ulang 2, 4, 8 detik … paling lama 5 menit dengan acak; `Retry-After` didahulukan; sinyal kembali mengulang dari awal.
- [x] "Sinkron otomatis" mati: hanya tombol yang memicu pengiriman.
- [x] Batas waktu dari tugas latar dihormati: berhenti di antara pekerjaan.
- [x] `watch_sync_queue` mengirim perubahan ke Dart, digabung paling banyak 4 kali per detik.

**Aplikasi**

- [x] Hero empat keadaan, dua sakelar, dan daftar antrean dengan pil PRD §10.2. Panel "Mode demo" tidak dibangun.
- [x] Satu provider antrean untuk pil, badge, banner, hero, dan sheet Keluar (L15).
- [x] Toast sinyal kembali, lalu sinkron 700 ms kemudian; jaringan naik-turun diredam 3 detik.
- [ ] Pendaftaran WorkManager dan BGTaskScheduler dengan syarat jaringan. Isinya hanya `syncNow()`.
- [ ] Peringatan lokal bila entri menunggu lebih dari 12 jam.

**Tes**

- [x] Uji properti: urutan acak dari putus, mati, 429, 503, dan balasan hilang tidak pernah menghilangkan atau menggandakan entri.
- [x] SDK terhadap kontainer `api-mobile` sungguhan, termasuk koneksi yang diputus di tengah.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| S1  | Sinyal putus setelah server menyimpan: satu entri per `local_id` (L2) |
| S2  | Aplikasi mati saat `sending`: `sync/cek` memulihkannya saat dibuka |
| S3  | Foto gagal terus: harga tetap terkirim dan tidak dikirim ulang (L4) |
| S4  | Kode etik baru aktif saat antrean berisi: disetujui, lalu semua terkirim tanpa diketik ulang (L9) |
| S5  | Putus sambung 100 kali tidak membuat entri menjadi `rejected` |
| S6  | 120 entri: tiga batch, dan kegagalan batch kedua tidak mengulang yang pertama |
| S7  | "Foto hanya Wi-Fi" di data seluler: harga terkirim, foto menunggu dan terlihat |
| S8  | Layar dan tugas latar bersamaan: satu putaran sinkron |
| S9  | Akun lain masuk: antrean akun pertama tidak terlihat dan tidak terkirim (L6) |
| S10 | "Sinkron dulu, lalu keluar" keluar hanya setelah antrean kosong; "Keluar tanpa sinkron" menghapus antrean akun itu saja (L14) |
| S11 | Sesi habis atau aplikasi diperbarui: antrean utuh |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| S1 | `a_lost_answer_stores_the_price_once` dan `a_working_day_on_a_bad_line` (server sungguhan) |
| S2 | `entries_left_on_their_way_are_asked_for_after_a_restart` |
| S3 | `a_photo_that_fails_never_touches_its_price` |
| S4 | `a_new_code_of_conduct_pauses_the_queue_and_loses_nothing`; layar: hero menawarkan "Baca dan setujui" |
| S5 | `a_hundred_interruptions_are_not_a_refusal` |
| S6 | `a_hundred_and_twenty_prices_and_a_dropped_batch` (server sungguhan) |
| S7 | `photos_wait_for_wifi_while_prices_go`; layar: `sync_screen_test.dart` |
| S8 | `two_callers_share_one_round`. Tugas latar sungguhan di ponsel **belum** diuji |
| S9 | `accounts_do_not_share_a_file` |
| S10 | `giving_up_the_queue_empties_only_that_queue`, `giving_up_the_queue_on_every_device_needs_the_server_first`, `sync_screen_test.dart` |
| S11 | `signing_out_or_an_ended_session_keeps_the_queue`, `a_failed_migration_leaves_the_old_file_untouched` |

**Dua task sengaja belum dicentang.** Kodenya ada, dan aplikasinya terbangun di Android dan iOS, tetapi tugas latar dan notifikasi 12 jam belum dibuktikan berjalan di ponsel.

- Uji properti: `no_order_of_failures_loses_or_doubles_an_entry`, 150 urutan acak dengan benih tetap.
- Server sungguhan: `make app/test/server IMAGE_TAG=<tag>` memutus koneksi sebelum, di tengah, dan sesudah permintaan, lalu memeriksa `local_id` ganda (hasil: 0).
- Aplikasi utuh: `make app/test/simulator IMAGE_TAG=<tag>` menjalankan alur utama di simulator iOS, termasuk memutus dan memulihkan sambungan.
- Citra `api-mobile` harus sebaru kontraknya; citra lama tidak mengirim semua kolom profil.
- `POST /v1/lapangan/harga` sengaja tidak dipakai. Tes cakupan kontrak belum ada; saat dibuat, endpoint ini masuk daftar pengecualiannya.
- Baris antrean untuk sementara langsung bertindak: ditolak membuka Input, konflik membuka Perlu dicek, selain itu menyinkronkan. Sheet Detail kiriman dibuat di [10](10-riwayat-dan-kinerja.md).
- Keadaan jaringan saat aplikasi baru dibuka tidak diumumkan lewat toast; hanya perubahannya.

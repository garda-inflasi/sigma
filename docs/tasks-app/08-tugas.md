# 08 — Tugas

**Tahap:** 2 · **Fitur:** F4 · **Bergantung pada:** 07 · **Desain:** PRD §7.3, §7.4 · **Server:** [03](../tasks-mobile/03-tugas-lapangan.md)

**Gambar:** [03-tugas-offline](acuan/03-tugas-offline.png), [04-detail-tugas](acuan/04-detail-tugas.png)

Setelah file ini selesai, **berhenti untuk ditinjau**. Alur utama (tugas → checklist → input → simpan luring → sheet terbuka lagi → sinkron) dijalankan di
ponsel berdampingan dengan prototipe. Tahap 2 menjadi contoh fitur lain.

## Layar dan alur

| Layar | Aksi | Endpoint | Saat luring |
| ----- | ---- | -------- | ----------- |
| Tugas | Daftar, tarik untuk memuat ulang | `GET /v1/lapangan/tugas/saya` | Cache dengan waktu data |
| Tugas | Saring status | Lokal | Bisa |
| Sheet Detail tugas | Daftar komoditas dan yang sudah terisi | `GET /v1/lapangan/tugas/{id}` | Cache ditambah entri lokal |
| Sheet Detail tugas | "Mulai isi", "Isi berikutnya: …" | Ke Input dengan pasar, tipe, dan `tugas_id` terisi | Bisa |
| Sheet Detail tugas | "Tandai tugas selesai", hanya bila semua terisi | `POST /v1/lapangan/tugas/bulk` | Masuk antrean |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/task.rs` | `Task`, `TaskStatus`, `TaskProgress` |
| SDK: use case | `load_my_tasks.rs`, `load_task_detail.rs`, `complete_task.rs` | `LoadMyTasks`, `LoadTaskDetail`, `CompleteTask` |
| App: repository | `tasks/task_repository.dart` | `TaskRepository` |
| App: layar | `ui/tasks/widgets/tasks_screen.dart`, `task_detail_sheet.dart`; `view_models/tasks_viewmodel.dart`, `task_detail_viewmodel.dart` | `TasksScreen`, `TaskDetailSheet`, `TasksViewModel`, `TaskDetailViewModel` |

## Task

- [x] SDK: gabungkan kemajuan server dengan entri lokal yang belum terkirim, tanpa menghitung dua kali entri yang sama (`harga_id` atau
      `local_id`).
- [x] SDK: status `TERLAMBAT` dihitung ulang dari `tenggat` saat dibaca, sehingga benar juga saat luring.
- [x] SDK: penyelesaian tugas dikirim setelah semua harganya terkirim. `dilewati` ditampilkan dengan alasannya (`BELUM_LENGKAP`,
      `TIDAK_DITEMUKAN`, `SUDAH_SELESAI`); `SUDAH_SELESAI` dianggap berhasil.
- [x] Aplikasi: urutkan terlambat, lalu tenggat terdekat. Tenggat ditulis "Tenggat 11.00" atau "Lewat tenggat 09.00" dalam WIB, dengan tanggal bila bukan hari ini.
- [x] Aplikasi: header, banner luring, ring progres, chip filter dengan jumlah, dan kartu tugas sesuai PRD §7.3.
- [x] SDK: harga di checklist dari entri lokal, lalu cache Riwayat lewat `harga_id`, karena `tugas/{id}` tidak membawanya (KD21).
- [x] Aplikasi: komoditas dengan `status_harga: DITOLAK` ditandai perlu dicatat ulang.

- [x] Aplikasi: setelah Simpan di Input, tab Tugas tampil dan 380 ms kemudian sheet Detail tugas terbuka. Baris yang baru diisi pindah ke bagian terisi.
- [x] Aplikasi: tombol utama sheet tetap terlihat; yang menggulir hanya checklist, juga untuk tugas dengan lebih dari 8 komoditas.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| T1  | Tiga harga dicatat saat luring: kemajuan bertambah tiga dan tetap tiga setelah terkirim |
| T2  | Tenggat lewat saat luring: tugas tampil terlambat |
| T3  | Tandai selesai saat luring: terkirim setelah harganya, dan hasilnya terlihat |
| T4  | Tugas dipindahkan ke petugas lain: hilang dari daftar; harga yang sudah dicatat tetap di antrean |
| T5  | Tidak ada tugas: keadaan kosong yang menawarkan pencatatan tanpa tugas |
| T6  | Empat komoditas berturut-turut lewat "Isi berikutnya" tanpa menyentuh daftar tugas; setelah yang terakhir, tombol menjadi "Tandai tugas selesai" |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| T1 | `offline_prices_count_once_before_and_after_sending` |
| T2 | `a_deadline_that_passes_without_a_signal_makes_the_task_overdue` |
| T3 | `a_task_is_completed_after_its_prices_and_says_why_not`, dan alur di simulator: ditandai luring, lalu kartu menjadi "Tuntas" dengan sendirinya |
| T4 | `prices_of_a_task_that_moved_away_are_still_sent` |
| T5, T6 | `tasks_screen_test.dart` |

- Alur utama dijalankan di simulator iOS terhadap `api-mobile` sungguhan: tiga harga (dua luring) dan satu tugas selesai sampai di server.
- Tes itu menemukan satu cacat yang sudah diperbaiki: daftar tugas tidak dimuat ulang setelah sinkron.
- **Belum:** menjalankan alur yang sama di ponsel, berdampingan dengan prototipe.

### Perbaikan Beranda, 27 Des 2026

- Ringkasan dan chip filter tetap tampil bila akun belum punya tugas. Sebelumnya Beranda hanya berisi satu kotak kosong.
- "Target hari ini" tidak lagi menghitung tugas yang selesai di hari lain; "terdekat" tidak lagi menunjuk tenggat yang sudah lewat.
- Akun tanpa izin data acuan (Manajer Program) tidak lagi tertahan di sinkron awal.
- Dicoba di emulator Android terhadap staging dengan tiga akun uji: daring, luring, dan dibuka ulang saat luring.

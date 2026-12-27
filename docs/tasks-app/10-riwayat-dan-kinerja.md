# 10 — Riwayat dan kinerja

**Tahap:** 3 · **Fitur:** F9, F12 · **Bergantung pada:** 07 · **Desain:** PRD §7.11, §7.12, §7.14 · **Keputusan:** KD27 · **Server:** [08](../tasks-mobile/08-detail-riwayat.md), [13](../tasks-mobile/13-kinerja.md)

**Gambar:** [11-riwayat](acuan/11-riwayat.png), [12-kiriman-ditolak](acuan/12-kiriman-ditolak.png), [12-kiriman-foto-gagal](acuan/12-kiriman-foto-gagal.png), [14-profil](acuan/14-profil.png)

## Layar dan alur

| Layar | Aksi | Endpoint | Saat luring |
| ----- | ---- | -------- | ----------- |
| Riwayat | "Semua", "Di perangkat", "Di server"; chip "Ditolak" dari notifikasi (KD28) | `GET /v1/harga/saya` | Lokal dan cache |
| Sheet Detail kiriman | Harga, lokasi, foto, alasan tolak, "Ulangi upload foto", "Bandingkan harga" | `GET /v1/harga/{id}`, `GET /v1/lapangan/harga/{id}/foto` | Lokal dan cache |
| Sheet Detail kiriman | "Perjalanan data", 4 langkah | `GET /v1/harga/{id}/riwayat`, `/versi`, `/lineage` | Cache |
| Profil | 4 kartu "Kinerja bulan ini" | `GET /v1/lapangan/kinerja` | Cache dengan waktu data |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/history.rs`, `domain/performance.rs` | `HistoryEntry`, `EntryTimeline`, `Performance` |
| SDK: use case | `load_history.rs`, `load_entry_detail.rs`, `load_photo.rs`, `load_performance.rs` | `LoadHistory`, `LoadEntryDetail`, `LoadPhoto`, `LoadPerformance` |
| App: repository | `history/history_repository.dart`, `performance/performance_repository.dart` | `HistoryRepository`, `PerformanceRepository` |
| App: layar | `ui/history/widgets/history_screen.dart`, `entry_detail_sheet.dart`, `view_models/`; `ui/profile/widgets/profile_screen.dart` | `HistoryScreen`, `EntryDetailSheet`, `HistoryViewModel`, `EntryDetailViewModel`, `ProfileScreen` |

## Task

- [x] SDK: gabungkan entri lokal dan server berdasarkan `local_id`. Entri yang sama tampil sekali, dengan status server bila sudah ada.
- [x] SDK: halaman memakai `next_cursor`. Kursor tidak diurai.
- [x] SDK: gambar kecil diunduh dengan token, disimpan di cache terenkripsi atau folder pribadi, dibatasi 50 MB per akun, terlama dibuang.
- [x] Aplikasi: thumbnail 48 px, atau inisial berwarna bila tanpa foto. Di Detail kiriman tanpa foto dipakai bidang berwarna dengan ikon gambar, bukan inisial.
- [x] Aplikasi: gambar kecil dimuat saat terlihat; foto penuh saat sheet Detail kiriman dibuka.
- [x] Aplikasi: entri ditolak menampilkan alasan dan tombol "Catat ulang" yang mengisi Input sebagai entri baru.
- [x] Aplikasi: persentase kinerja `null` ditulis "Belum ada data", bukan 0%. "Entri terkirim" tanpa bar, karena tidak ada targetnya (KD21).
- [x] Aplikasi: status server ditampilkan dengan label yang sama seperti di web (`KONFLIK` = "Perlu dicek").

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| R1  | Entri yang baru terkirim tidak tampil ganda saat daftar server dimuat |
| R2  | Menggulir melewati beberapa halaman sambil ada kiriman baru: tidak ada yang terlewat atau berulang |
| R3  | Detail entri orang lain dari tautan atau push: "Data tidak ditemukan" |
| R4  | Catat ulang entri ditolak: `local_id` baru, entri lama tidak berubah |
| R5  | Bulan tanpa data: kartu kosong yang jelas |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| R1 | `an_entry_that_was_just_sent_appears_once`; `history_test.dart`; terhadap server: `history_profile_and_the_other_phone` |
| R2 | `scrolling_misses_and_repeats_nothing_while_entries_arrive`, `after_a_long_absence_the_list_starts_over_without_a_gap`; `history_test.dart` |
| R3 | `an_entry_of_somebody_else_is_not_found`; layar di `history_test.dart` |
| R4 | `history_test.dart`: Input terisi harga lama sebagai entri baru |
| R5 | `a_month_without_anything_to_count_has_no_percentages`; kartu "Belum ada data" di `profile_test.dart` |

- `history_profile_and_the_other_phone` berjalan terhadap `api-mobile` sungguhan (`make app/test/server`): dua ponsel satu akun melihat harga, detail,
  dan foto yang sama; kinerja menghitung dua kiriman.
- Riwayat memakai antrean yang sama dengan layar Sinkronisasi (L15), jadi status berubah di kedua tempat sekaligus.
- Harga yang belum divalidasi diubah lewat `PATCH /v1/lapangan/harga/{id}`; ditahan di antrean selama luring.
- Batas 50 MB: `photos_that_were_not_used_make_room`.
- Tampilan dibandingkan dengan gambar 11, 12, dan 14; hasilnya disimpan sebagai golden.
- **Belum:** menggulir riwayat panjang di ponsel terendah.

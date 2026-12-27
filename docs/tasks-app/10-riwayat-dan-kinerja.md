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

- [ ] SDK: gabungkan entri lokal dan server berdasarkan `local_id`. Entri yang sama tampil sekali, dengan status server bila sudah ada.
- [ ] SDK: halaman memakai `next_cursor`. Kursor tidak diurai.
- [ ] SDK: gambar kecil diunduh dengan token, disimpan di cache terenkripsi atau folder pribadi, dibatasi 50 MB per akun, terlama dibuang.
- [ ] Aplikasi: thumbnail 48 px, atau inisial berwarna bila tanpa foto. Di Detail kiriman tanpa foto dipakai bidang berwarna dengan ikon gambar, bukan inisial.
- [ ] Aplikasi: gambar kecil dimuat saat terlihat; foto penuh saat sheet Detail kiriman dibuka.
- [ ] Aplikasi: entri ditolak menampilkan alasan dan tombol "Catat ulang" yang mengisi Input sebagai entri baru.
- [ ] Aplikasi: persentase kinerja `null` ditulis "Belum ada data", bukan 0%. "Entri terkirim" tanpa bar, karena tidak ada targetnya (KD21).
- [ ] Aplikasi: status server ditampilkan dengan label yang sama seperti di web (`KONFLIK` = "Perlu dicek").

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| R1  | Entri yang baru terkirim tidak tampil ganda saat daftar server dimuat |
| R2  | Menggulir melewati beberapa halaman sambil ada kiriman baru: tidak ada yang terlewat atau berulang |
| R3  | Detail entri orang lain dari tautan atau push: "Data tidak ditemukan" |
| R4  | Catat ulang entri ditolak: `local_id` baru, entri lama tidak berubah |
| R5  | Bulan tanpa data: kartu kosong yang jelas |

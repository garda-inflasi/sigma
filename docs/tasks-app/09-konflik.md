# 09 — Konflik harga

**Tahap:** 3 · **Fitur:** F8 · **Bergantung pada:** 07, dan 00 untuk `VERSI_BERUBAH` dan `BUKAN_KONFLIK` · **Desain:** PRD §7.13 · **Server:** [07](../tasks-mobile/07-konflik-harga.md)

**Gambar:** [13-perlu-dicek](acuan/13-perlu-dicek.png)

## Layar dan alur

| Layar | Aksi | Endpoint | Saat luring |
| ----- | ---- | -------- | ----------- |
| Selesaikan Konflik | Bandingkan harga saya, pembanding, dan median | Rincian 409 yang tersimpan | Bisa |
| Selesaikan Konflik | Harga saya benar: beri catatan | `POST /v1/lapangan/harga/{id}/catatan` | Masuk antrean |
| Selesaikan Konflik | Saya salah: ubah harga | `PATCH /v1/lapangan/harga/{id}` | Masuk antrean |
| Riwayat | Ubah harga yang belum divalidasi | `PATCH /v1/lapangan/harga/{id}` | Masuk antrean |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/conflict.rs` | `Conflict`, `ConflictResolution` |
| SDK: use case | `change_price.rs`, `add_conflict_note.rs` | `ChangePrice`, `AddConflictNote` |
| App: repository | `conflict/conflict_repository.dart` | `ConflictRepository` |
| App: layar | `ui/conflict/widgets/conflict_screen.dart`, `view_models/conflict_viewmodel.dart` | `ConflictScreen`, `ConflictViewModel` |

## Task

- [x] SDK: `change_price` dengan `If-Match: "<versi>"` dan alasan 3–500 karakter; `add_conflict_note` 1–500 karakter dengan `Idempotency-Key`.
- [x] SDK: beberapa perubahan luring untuk entri yang sama digabung menjadi perubahan terakhir.
- [x] SDK: harga yang diubah sebelum entri pertama kali terkirim mengubah entri lokal saja, tanpa `PATCH`.
- [x] SDK: `VERSI_BERUBAH` mengambil versi terbaru dan menanyakan petugas lagi, tidak menimpa diam-diam. `BUKAN_KONFLIK` dan
      `ENTRI_TERKUNCI` menutup pekerjaan dan memuat status terbaru.
- [x] SDK: harga yang sudah terkirim dan diganti dari Input memakai `PATCH` yang sama. Alasan wajib diisi SDK: "Diganti petugas dari layar Input", atau catatan konflik bila ada (KD13).
- [x] Aplikasi: garis posisi tiga penanda; tanpa median, penanda dan barisnya hilang.
- [x] Aplikasi: "Kirim dengan catatan" nonaktif selama catatan kosong (KD14).
- [x] Aplikasi: tampilkan selisih Rp, persen, dan waktu pembanding. Nama petugas lain tidak ada dan tidak dijanjikan.
- [x] Aplikasi: tidak ada pilihan yang terpilih dari awal. Lebih dari satu konflik: yang terlama dulu.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| C1  | Dua ponsel, harga berbeda, pasar dan komoditas sama: ponsel kedua masuk Konflik dan bisa menyelesaikannya (L3) |
| C2  | Balasan `PATCH` hilang, lalu diulang: satu versi baru |
| C3  | Validator memutuskan saat petugas luring: perubahan ditolak dengan penjelasan, status terbaru tampil |
| C4  | Konflik diselesaikan saat luring: terkirim di putaran berikutnya |
| C5  | Harga diubah tiga kali saat luring: satu `PATCH` |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| C1 | `two_phones_disagree_and_solve_it` terhadap `api-mobile` sungguhan |
| C2 | `three_changes_without_a_signal_are_one_request` (balasan `PATCH` hilang), `a_working_day_on_a_bad_line` (server sungguhan: versi naik satu) |
| C3 | `a_decision_of_the_validator_ends_the_change_with_an_explanation` |
| C4 | `a_conflict_shows_the_other_price_and_is_solved_with_a_note`; layar luring di `conflict_screen_test.dart` |
| C5 | `three_changes_without_a_signal_are_one_request` |

- `VERSI_BERUBAH`: `a_changed_version_asks_again_instead_of_overwriting`.
- "Ubah harga saya" membuka Input dan mengganti entri yang sama; perubahan dari layar Riwayat menyusul bersama layarnya di [10](10-riwayat-dan-kinerja.md).
- Warna legenda "Saya" mengikuti titiknya (teal); di prototipe abu-abu.

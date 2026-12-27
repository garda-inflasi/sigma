# 05 — Data acuan dan kode etik

**Tahap:** 2 · **Fitur:** F3, F6 · **Bergantung pada:** 04 · **Desain:** PRD §7.9, §7.15h, §7.17 · **Server:** [04](../tasks-mobile/04-acuan-dan-geofence.md), [05](../tasks-mobile/05-kode-etik.md)

**Gambar:** [09-kode-etik](acuan/09-kode-etik.png) dan layar statis 08h

## Layar dan alur

| Layar | Aksi | Endpoint | Saat luring |
| ----- | ---- | -------- | ----------- |
| Sinkron awal | Unduh acuan, tugas, kode etik | `GET /v1/lapangan/acuan`, `GET /v1/lapangan/tugas/saya`, `GET /v1/lapangan/kode-etik` | Lewati bila cache ada |
| Kode Etik | Baca dan setuju | `POST /v1/lapangan/kode-etik/setuju` | Masuk antrean |

## Berkas dan nama

| Lapisan | Berkas | Nama |
| ------- | ------ | ---- |
| SDK: domain | `domain/geofence.rs`, `domain/median.rs` | `distance_meters`, `is_within_radius`; `MedianReference`, `MedianScope`, `PriceDeviation` |
| SDK: use case | `load_reference_data.rs`, `load_code_of_conduct.rs`, `accept_code_of_conduct.rs` | `LoadReferenceData`, `LoadCodeOfConduct`, `AcceptCodeOfConduct` |
| App: repository | `reference_data/reference_data_repository.dart`, `code_of_conduct/code_of_conduct_repository.dart` | `ReferenceDataRepository`, `CodeOfConductRepository` |
| App: layar | `ui/startup/widgets/initial_sync_screen.dart`; `ui/code_of_conduct/widgets/code_of_conduct_screen.dart`, `code_of_conduct_sheet.dart` | `InitialSyncScreen`, `CodeOfConductScreen`, `CodeOfConductSheet` |

## Task

**SDK**

- [x] Ambil dengan `If-None-Match`; `ETag` disimpan dan dikirim kembali apa adanya, karena proxy bisa menambah akhiran.
- [x] Domain `distance_meters` dan `is_within_radius`, diuji dengan titik uji yang sama seperti server (deskripsi OpenAPI dan `testing.rs`).
- [x] Domain `MedianReference`: cari median pasar, komoditas, dan tipe; sertakan `scope` (kontrak: `cakupan`, `PASAR` atau `KABUPATEN`) dan `sample_count` (kontrak: `sampel`).
- [x] Batas nada −8, −3, +3, +7, +12% sebagai fungsi murni, batas atas termasuk: +3,0% masih "Stabil".
- [x] Persetujuan kode etik masuk antrean sebagai pekerjaan tersendiri dengan `Idempotency-Key`.
- [x] 404 kode etik berarti tidak ada yang aktif: pencatatan tetap boleh.
- [x] Acuan disegarkan saat aplikasi dibuka, paling sering sekali per 15 menit, dan setelah `ACUAN_TIDAK_AKTIF`.

**Aplikasi**

- [x] Sinkron awal yang bisa dilanjutkan setelah putus. Tanpa cache dan tanpa sinyal: jelaskan bahwa unduhan pertama butuh jaringan.
- [x] Kode etik ditampilkan per poin sebagai teks biasa, isinya dari server. Tombol aktif setelah kotak centang dipilih.
- [x] Gerbang "Setujui kode etik dulu" muncul saat simpan pertama untuk setiap versi; setelah "Setuju & simpan harga", penyimpanan berlanjut sendiri. Ditutup tanpa setuju: isian tetap ada.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| A1  | Acuan tidak berubah: 304, cache tetap, waktu data diperbarui |
| A2  | Titik di tepi radius dinilai sama oleh SDK dan server untuk semua titik uji |
| A3  | Tanpa median: tidak ada pembanding, bukan 0% |
| A4  | Median kabupaten ditandai sebagai median kabupaten |
| A5  | Setuju saat luring, lalu harga dicatat: persetujuan terkirim lebih dulu dan harga diterima |
| A6  | `KODE_ETIK_VERSI_LAMA`: versi terbaru ditampilkan untuk disetujui |

## Hasil, 27 Des 2026

| ID | Bukti |
| -- | ----- |
| A1 | `an_unchanged_answer_keeps_the_data_and_moves_its_time` |
| A2 | `every_test_point_of_the_contract_is_judged_like_the_server`: titik uji dari deskripsi OpenAPI |
| A3 | `without_a_median_there_is_no_comparison`; di layar "Belum ada pembanding" tanpa persen (`price_entry_screen_test.dart`) |
| A4 | Baris median berbunyi "Median 7 hari kabupaten" (`price_entry_screen_test.dart`) |
| A5 | `a_working_day_on_a_bad_line` terhadap `api-mobile` sungguhan: persetujuan terkirim sebelum harga |
| A6 | `a_new_code_of_conduct_pauses_the_queue_and_loses_nothing`; layar selalu meminta versi terbaru lebih dulu |

- Layar dan gerbang: `code_of_conduct_test.dart`, termasuk menutup sheet tanpa menghapus isian dan simpan yang berlanjut sendiri.
- Sinkron awal mengunduh tugas, kode etik, lalu acuan. Setiap langkah disimpan; "Coba lagi" melanjutkan dari langkah yang gagal.
- Sheet menampilkan judul poin saja, layar menampilkan judul dan penjelasannya.

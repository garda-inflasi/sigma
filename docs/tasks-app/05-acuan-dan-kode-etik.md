# 05 — Data acuan dan kode etik

**Tahap:** 2 · **Fitur:** F3, F6 · **Bergantung pada:** 04 · **Desain:** PRD §7.9, §7.15h, §7.17 · **Server:** [04](../tasks-mobile/04-acuan-dan-geofence.md), [05](../tasks-mobile/05-kode-etik.md)

**Gambar:** [09-kode-etik](acuan/09-kode-etik.png) dan layar statis 08h

## Layar dan alur

| Layar | Aksi | Endpoint | Saat luring |
| ----- | ---- | -------- | ----------- |
| Sinkron awal | Unduh acuan, tugas, kode etik | `GET /v1/lapangan/acuan`, `GET /v1/lapangan/tugas/saya`, `GET /v1/lapangan/kode-etik` | Lewati bila cache ada |
| Kode Etik | Baca dan setuju | `POST /v1/lapangan/kode-etik/setuju` | Masuk antrean |

## Task

**SDK**

- [ ] Ambil dengan `If-None-Match`; `ETag` disimpan dan dikirim kembali apa adanya, karena proxy bisa menambah akhiran.
- [ ] Domain `jarak` dan `dalam_radius`, diuji dengan titik uji yang sama seperti server (deskripsi OpenAPI dan `testing.rs`).
- [ ] Domain `pembanding`: cari median pasar, komoditas, dan tipe; sertakan `cakupan` (`PASAR` atau `KABUPATEN`) dan `sampel`.
- [ ] Batas nada −8, −3, +3, +7, +12% sebagai fungsi murni, batas atas termasuk: +3,0% masih "Stabil".
- [ ] Persetujuan kode etik masuk antrean sebagai pekerjaan tersendiri dengan `Idempotency-Key`.
- [ ] 404 kode etik berarti tidak ada yang aktif: pencatatan tetap boleh.
- [ ] Acuan disegarkan saat aplikasi dibuka, paling sering sekali per 15 menit, dan setelah `ACUAN_TIDAK_AKTIF`.

**Aplikasi**

- [ ] Sinkron awal yang bisa dilanjutkan setelah putus. Tanpa cache dan tanpa sinyal: jelaskan bahwa unduhan pertama butuh jaringan.
- [ ] Kode etik ditampilkan per poin sebagai teks biasa, isinya dari server. Tombol aktif setelah kotak centang dipilih.
- [ ] Gerbang "Setujui kode etik dulu" muncul saat simpan pertama untuk setiap versi; setelah "Setuju & simpan harga", penyimpanan berlanjut sendiri. Ditutup tanpa setuju: isian tetap ada.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| A1  | Acuan tidak berubah: 304, cache tetap, waktu data diperbarui |
| A2  | Titik di tepi radius dinilai sama oleh SDK dan server untuk semua titik uji |
| A3  | Tanpa median: tidak ada pembanding, bukan 0% |
| A4  | Median kabupaten ditandai sebagai median kabupaten |
| A5  | Setuju saat luring, lalu harga dicatat: persetujuan terkirim lebih dulu dan harga diterima |
| A6  | `KODE_ETIK_VERSI_LAMA`: versi terbaru ditampilkan untuk disetujui |

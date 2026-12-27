# 09 — Sinkronisasi antrean

**Tahap:** 2 · **Endpoint:** 41, 42 (baru) · **Bergantung pada:** 02, 05 · **Keputusan:** D9

## Layar dan alur

| Layar              | Aksi                               | Endpoint                       | Saat luring              |
| ------------------ | ---------------------------------- | ------------------------------ | ------------------------ |
| Pusat sinkronisasi | Sinkron sekarang, sinkron otomatis | `POST /v1/lapangan/sync/batch` | Toast "belum ada sinyal" |
| Aplikasi dibuka    | Pulihkan entri "Mengirim"          | `POST /v1/lapangan/sync/cek`   | Ditunda                  |

```mermaid
sequenceDiagram
  participant A as Aplikasi
  participant M as api-mobile
  A->>M: sync/batch (≤ 50, dicatat_pada terlama dulu)
  Note over A,M: sinyal putus, balasan hilang
  A->>M: sync/cek (local_id berstatus Mengirim)
  M-->>A: diterima [...], belum [...]
  A->>M: sync/batch untuk yang belum
  A->>M: foto satu per satu untuk yang foto_ada = false
```

## Kontrak

**`POST /v1/lapangan/sync/batch`** · `harga.input` · body `{items[]}`, 1–50, bentuk item sama dengan task 02

207 `{hasil: [{local_id, status_http, harga_id, status, versi, duplikat, error}]}`, urutannya sama dengan `items`. Kunci
idempotensi tiap item adalah `local_id`; header `Idempotency-Key` tidak dipakai.

**`POST /v1/lapangan/sync/cek`** · `harga.input` · body `{local_ids[]}`, 1–200

200 `{diterima: [{local_id, harga_id, status, versi, foto_ada}], belum: [local_id]}`.

## Task

- [x] Use case `KirimBanyakHarga` memanggil `KirimHarga` per item, masing-masing dengan transaksi sendiri. Tidak ada aturan harga
      yang ditulis ulang di sini.
- [x] Item diproses berurutan menurut `dicatat_pada`. Satu permintaan memakai paling banyak satu koneksi basis data, karena pool
      dibagi semua petugas.
- [x] Item yang bentuknya salah menghasilkan `status_http: 400` untuk item itu, bukan menggagalkan seluruh kiriman. Body yang bukan
      JSON, kosong, atau lebih dari 50 item: 400 untuk semuanya.
- [x] `local_id` ganda dalam satu kiriman: item kedua dijawab sebagai duplikat.
- [x] Gangguan basis data di tengah: item itu dan sisanya `503`, yang sudah tersimpan tetap dilaporkan.
- [x] Berhenti sebelum batas waktu server: sisa item dijawab `503` agar klien mengulang, alih-alih seluruh permintaan putus.
- [x] Batas body 256 KB dan timeout 30 detik di kebijakan rute. Batas laju menghitung jumlah item, supaya 50 item tidak dihitung satu
      permintaan.
- [x] `sync/cek` satu kueri dan hanya mencari kunci milik pemanggil. `local_id` milik orang lain masuk `belum`.
- [x] `foto_ada` dibandingkan dengan lampiran, sehingga foto yang hilang di tengah jalan diunggah lagi.
- [x] Metrik: jumlah item per hasil dan selisih `dicatat_pada` ke waktu diterima.

## Kriteria terima

| ID  | Perilaku                                                                                                    |
| --- | ----------------------------------------------------------------------------------------------------------- |
| S1  | Campuran item baru, ulangan, konflik, dan tidak valid: 207 dengan hasil masing-masing; yang valid tersimpan |
| S2  | Kiriman yang sama dikirim 3 kali: tidak ada entri ganda                                                     |
| S3  | Koneksi diputus di tengah, lalu `cek` dan kirim sisanya: setiap `local_id` tersimpan tepat satu kali        |
| S4  | 51 item: 400, tidak ada yang tersimpan                                                                      |
| S5  | Kode etik belum disetujui: semua item 422 `KODE_ETIK_BELUM`; setelah setuju, kiriman yang sama berhasil     |
| S6  | Hasil batch untuk satu item sama dengan hasil `POST /lapangan/harga` untuk isi yang sama                    |
| S7  | `cek` tidak mengungkap `local_id` petugas lain                                                              |
| S8  | Dua perangkat dengan akun sama menyinkron bersamaan: tanpa galat 500 dan tanpa entri ganda                  |

## Catatan

Backoff, aturan Wi-Fi, dan jadwal latar belakang milik aplikasi. Yang dijamin server: aman diulang kapan pun, dan setiap jawaban
menyatakan apakah item itu boleh diulang.

Pilihan saat dibangun:

- Item tidak lagi dimulai sesudah 20 detik, dan satu item paling lama 8 detik, jadi balasan 207 selalu keluar sebelum batas 30 detik.
- Hanya gangguan basis data (503) yang menghentikan sisa kiriman. Galat 500 milik satu item tidak menahan item lain.
- Batas laju per akun menghitung tiap item; batas per alamat IP tetap menghitung satu permintaan. Kiriman yang tidak muat dijawab 429
  tanpa mengurangi jatah, supaya permintaan kecil tetap bisa lewat.
- `local_id` yang bukan UUID di `sync/cek` masuk `belum`.
- Balasan dibungkus `{data, meta}` seperti endpoint lain: `data.hasil`, `data.diterima`, `data.belum`.
- Metrik: `mobile_sync_items_total{hasil}`, `mobile_sync_delay_seconds` (dari dicatat sampai diterima), dan
  `mobile_sync_online_seconds` (dari ponsel kembali daring sampai tersimpan).
- `online_at` di `sync/batch` opsional: kapan ponsel kembali daring, menurut jam ponsel. Hanya untuk metrik; nilai kosong, di masa
  depan, lebih dari 7 hari lalu, atau bukan waktu diabaikan dan tidak pernah menggagalkan kiriman. Ulangan tidak dihitung lagi.

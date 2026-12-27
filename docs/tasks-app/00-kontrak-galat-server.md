# 00 — Perbaikan daftar galat di server

**Tahap:** 0 · **Fitur:** — · **Bergantung pada:** — · **Letak:** server, bukan aplikasi

SDK menghasilkan peta tindakannya dari `x-kode-galat`. Daftar itu sekarang tidak sama dengan yang dikirim server.

## Keadaan sekarang

| Kode | Yang dikirim | Yang tercatat di daftar |
| ---- | ------------ | ----------------------- |
| `VERSI_BERUBAH` | 409 dari `PATCH /lapangan/harga/{id}` dengan `details.versi` dan `details.status` | Tidak ada |
| `BUKAN_KONFLIK` | 409 dari `POST /lapangan/harga/{id}/catatan` dengan `details.status` | Tidak ada |
| `KUNCI_DIPAKAI_ULANG` | 422 (`aturan(...)` di `harga/errors.rs`) | 409 |

Tes `the_list_has_exactly_the_codes_that_can_be_sent` tidak menangkapnya: ia mencari `dengan_kode(`, `aturan(`, dan `=> `, sedangkan kedua
kode itu lewat closure `tolak(`. Status HTTP tidak dibandingkan sama sekali.

## Task

- [x] Tambah `VERSI_BERUBAH` (409, `TAMPILKAN`, "Harga ini sudah berubah. Lihat versi terbaru.") dan `BUKAN_KONFLIK` (409, `TAMPILKAN`,
      "Konflik ini sudah selesai.") ke `KODE`.
- [x] Benarkan status `KUNCI_DIPAKAI_ULANG` menjadi 422, setelah memastikannya dengan satu permintaan sungguhan.
- [x] Perketat tes: `tolak(` ikut dicari, dan status setiap kode dibandingkan dengan yang dikirim. Tes harus gagal pada kode sebelum
      perbaikan.
- [x] `make mobile/openapi`, lalu `make mobile/periksa`.

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| G1  | Setiap kode yang disebut di deskripsi balasan `openapi/mobile.json` ada di `x-kode-galat` dengan status yang sama |
| G2  | Menghapus satu kode dari daftar menggagalkan tes |

## Hasil, 27 Des 2026

- `KUNCI_DIPAKAI_ULANG`: `POST /v1/lapangan/harga` dengan kunci sama dan harga lain dijawab 422 oleh biner dari kode ini, di lingkungan
  sementara. Ulangan yang persis sama dijawab 200 dengan `Idempotent-Replayed: true`.
- Tes yang diperketat merah pada daftar lama, tepat pada tiga selisih di atas.
- G1: `codes_in_the_contract_are_listed_with_their_status`. G2: menghapus `BUKAN_KONFLIK` menggagalkan kedua tes.
- Belum dikerjakan: contoh field `metode` di riwayat sesi menulis `PASSWORD`, padahal server mengirim `SANDI` atau `GOOGLE`
  (`openapi/contoh.rs`).

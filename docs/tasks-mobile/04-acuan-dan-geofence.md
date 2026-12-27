# 04 — Data acuan dan geofence

**Tahap:** 2 · **Endpoint:** 28 · **Bergantung pada:** 02 · **Keputusan:** D8, P5

## Layar dan alur

| Layar               | Aksi                            | Endpoint                            | Saat luring |
| ------------------- | ------------------------------- | ----------------------------------- | ----------- |
| Sinkron awal        | Unduh acuan                     | `GET /v1/lapangan/acuan`            | Pakai cache |
| Input               | Ganti komoditas, banding median | lokal dari acuan                    | Bisa        |
| Input, sheet Lokasi | "Di area pasar", jarak          | lokal dari `lat`, `lng`, `radius_m` | Bisa        |

## Keadaan sekarang

- ETag dan 304 sudah ada; `versi` adalah hash isi.
- `radius_meter` ada, namanya berbeda. Nilainya 400 sampai 600 m di 47 pasar, bukan 350 m seperti contoh desain.
- Median dihitung per **kabupaten** dengan minimal 3 sampel, bukan per pasar.
- Sumber median adalah entri petugas yang sudah divalidasi. Di dev belum ada satu pun, jadi median kosong.
- Isinya seluruh provinsi untuk setiap petugas.

## Kontrak

`GET /v1/lapangan/acuan` · izin `harga.input` · `If-None-Match`

```json
{
  "data": {
    "versi": "3f9a…",
    "dibuat_pada": "2026-12-26T07:00:00+07:00",
    "pasar": [
      {
        "id": "…",
        "nama": "…",
        "kabupaten": "1171",
        "lat": 5.5631,
        "lng": 95.3218,
        "radius_m": 400
      }
    ],
    "komoditas": [{ "id": "…", "nama": "…", "satuan": "Kg" }],
    "median_7_hari": [
      {
        "pasar_id": "…",
        "komoditas_id": "…",
        "tipe": "ECERAN",
        "median": 62500,
        "sampel": 5,
        "cakupan": "PASAR"
      }
    ]
  }
}
```

`cakupan`: `PASAR` bila pasar itu punya minimal 3 sampel, selain itu `KABUPATEN`. Bila kabupaten juga kurang, barisnya tidak ada dan
aplikasi tidak menampilkan pembanding.

## Task

- [x] Use case `AcuanLapangan` dengan port query; median per pasar dan cadangan per kabupaten dalam satu kueri.
- [x] Batas tone peringatan (−8/−3/+3/+7/+12%) milik desain aplikasi. Server hanya mengirim median dan jumlah sampelnya.
- [x] `dibuat_pada` tidak ikut dihitung ke `versi`, supaya 304 tetap bekerja.
- [x] `tipe` memakai pemetaan yang sama dengan task 02.
- [x] Hanya pasar dan komoditas aktif. Pasar yang dinonaktifkan sesudah acuan diunduh ditangani 422 `ACUAN_TIDAK_AKTIF` di task 02.
- [x] Rumus jarak dan contoh angkanya ditulis di deskripsi OpenAPI, beserta daftar titik uji di `testing.rs` untuk dipakai SDK.
      Server tetap penentu.
- [x] Ukur ukuran balasan dengan data dev, mentah dan terkompresi. Aktifkan kompresi di Caddy bila belum.
      Hasil 2026-12-26 (47 pasar, 32 komoditas, belum ada median): 7,5 KB mentah, 1,7 KB gzip. Bila semua median terisi,
      perkiraannya 382 KB mentah dan 28 KB gzip. Caddy host mobile sudah memakai `encode gzip zstd`.
- [x] Simpan hasil di Redis dengan umur pendek; Redis mati berarti dihitung langsung dari basis data.
- [x] Bentuk acuan web tetap sama lewat use case yang sama.

## Kriteria terima

| ID  | Perilaku                                                                                                              |
| --- | --------------------------------------------------------------------------------------------------------------------- |
| A1  | ETag yang cocok: 304 tanpa body; perubahan pasar, komoditas, atau median mengubah `versi`                             |
| A2  | Tiga entri valid di satu pasar menghasilkan `PASAR`; kurang dari itu memakai `KABUPATEN`; kosong bila keduanya kurang |
| A3  | `KONFLIK`, `DITOLAK`, `DRAF`, dan `DIAJUKAN` tidak memengaruhi median                                                 |
| A4  | Titik di tepi radius dinilai sama oleh acuan dan oleh `POST /lapangan/harga`                                          |
| A5  | Redis mati tetap menjawab 200                                                                                         |
| A6  | Tanpa `harga.input`: 403                                                                                              |

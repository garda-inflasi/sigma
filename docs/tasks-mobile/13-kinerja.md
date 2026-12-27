# 13 — Kinerja petugas

**Tahap:** 3 · **Endpoint:** 24 · **Bergantung pada:** 03

## Layar dan alur

| Layar  | Aksi                    | Endpoint                   | Saat luring |
| ------ | ----------------------- | -------------------------- | ----------- |
| Profil | Kartu kinerja bulan ini | `GET /v1/lapangan/kinerja` | Cache       |

## Keadaan sekarang

- Balasan berupa **daftar petugas** dalam cakupan pemanggil, dari view `kinerja_petugas` tanpa batas waktu.
- Tidak ada parameter `periode`.

## Kontrak

`GET /v1/lapangan/kinerja?periode=2026-12` · izin `tugas.lihat_sendiri`, `tugas.kelola`, atau `dashboard.operasional`

```json
{
  "data": {
    "periode": "2026-12",
    "entri_terkirim": 42,
    "persen_tugas_selesai": 85.7,
    "persen_tepat_waktu": 91.7,
    "persen_lolos_validasi": 97.1,
    "diperbarui_pada": "2026-12-26T10:00:00+07:00"
  }
}
```

Selalu tentang pemanggil sendiri. Daftar tim untuk koordinator tetap di web.

| Angka                   | Rumus                                                                              |
| ----------------------- | ---------------------------------------------------------------------------------- |
| `entri_terkirim`        | Entri yang `dicatat_pada`-nya di bulan itu (WIB), semua status                     |
| `persen_tugas_selesai`  | Tugas selesai ÷ tugas yang tenggatnya di bulan itu                                 |
| `persen_tepat_waktu`    | Selesai sebelum tenggat ÷ tugas selesai                                            |
| `persen_lolos_validasi` | Divalidasi atau dipublikasi ÷ (itu + ditolak); yang belum diperiksa tidak dihitung |

Penyebut nol menghasilkan `null`, bukan 0 atau 100.

## Task

- [x] Rumus sebagai fungsi murni di context `lapangan`; kueri hanya mengembalikan hitungan.
- [x] Bandingkan rumus dengan view `kinerja_petugas`. Bila hasilnya berbeda untuk hal yang sama, laporkan sebelum memilih.
- [x] `periode` bawaan bulan berjalan WIB; bulan depan atau format salah 400.
- [x] Web tetap memakai bentuk daftarnya.

## Kriteria terima

| ID  | Perilaku                                                                            |
| --- | ----------------------------------------------------------------------------------- |
| N1  | Entri pukul 00.30 WIB tanggal 1 masuk bulan baru, walau UTC-nya masih bulan lalu    |
| N2  | Petugas tanpa tugas atau entri mendapat `null`, bukan persentase palsu              |
| N3  | Koordinator melihat angkanya sendiri di mobile dan daftar tim di web                |
| N4  | Entri `KONFLIK` dihitung terkirim, tetapi tidak memengaruhi `persen_lolos_validasi` |

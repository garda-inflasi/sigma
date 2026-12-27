# 06 — Catat harga

**Tahap:** 2 · **Fitur:** F5 · **Bergantung pada:** 05 · **Desain:** PRD §7.5–§7.8, §11 · **Server:** [02](../tasks-mobile/02-kirim-harga-dan-riwayat.md), [06](../tasks-mobile/06-foto-bukti.md)

**Gambar:** [05-input-kosong](acuan/05-input-kosong.png), [05-input-terisi](acuan/05-input-terisi.png), [05-input-keypad-ciut](acuan/05-input-keypad-ciut.png), [06-lokasi](acuan/06-lokasi.png), [07-foto](acuan/07-foto.png), [07-foto-siap](acuan/07-foto-siap.png), [08-komoditas](acuan/08-komoditas.png). Layar statis 04 memakai tata letak lama.

Di sini harga dan foto sampai ke penyimpanan ponsel. Pengirimannya di [07](07-antrean-dan-sinkronisasi.md).

## Layar dan alur

| Layar | Aksi | Fungsi SDK |
| ----- | ---- | ---------- |
| Input | Isi harga dengan keypad, lihat selisih median | `acuan`, `bandingkan` |
| Sheet Pilih komoditas | Ganti pasar dan komoditas | `acuan` |
| Sheet Lokasi | Ambil GPS, lihat jarak ke pasar | `nilai_lokasi` |
| Sheet Foto bukti | Ambil foto, unggah galeri, ambil ulang, hapus | — |
| Input | Simpan | `simpan_harga` |

## Task

**SDK**

- [ ] Tipe domain `HargaRupiah` (1–100.000.000), `Lokasi` (berpasangan, dengan akurasi dan sumber), `TipeHarga` (`ECERAN`, `PRODUSEN`).
- [ ] `simpan_harga` membuat `local_id` (UUID) dan menulis entri beserta path foto dalam satu transaksi. Tidak menunggu jaringan.
- [ ] `dicatat_pada` memakai jam ponsel dengan offset. Selisih terhadap header `Date` server disimpan; bila ponsel lebih cepat dari
      5 menit, `simpan_harga` mengembalikan peringatan.
- [ ] Foto pindah ke folder akun sebelum entri ditulis. Berkas tanpa entri dibersihkan saat aplikasi mulai.

**Aplikasi**

- [ ] Input tanpa scroll: kartu harga, tombol Lokasi dan Foto bukti, keypad melayang yang bisa diciutkan. Mode ringkas untuk layar pendek (KD17).
- [ ] Keypad ciut menjadi pil "Keypad" dan tombol simpan ikut turun. Isian, foto, dan lokasi tetap.
- [ ] Garis tombol Lokasi dan Foto bukti mengikuti state: hijau, amber, merah.
- [ ] Pemisah ribuan saat mengetik, paling banyak 9 digit, nada median berubah seketika, satu baris catatan.
- [ ] Label "Kirim harga" saat daring dan "Simpan ke perangkat" saat luring atau sinkron otomatis mati.
- [ ] Izin sesuai PRD §11.1. Lokasi ditolak atau GPS gagal: harga disimpan **tanpa** koordinat, bukan titik pusat pasar (KD12).
- [ ] Peta mini digambar sendiri (petak, dua jalan, lingkaran putus-putus, titik pusat, titik berdenyut), dengan skala dari `radius_m` (KD11). "Buka di peta ↗" hanya atas ketukan.
- [ ] Lokasi tiruan dikirim sebagai `simulasi`. Lokasi mana pun membawa akurasinya.
- [ ] Foto: putar tegak, sisi terpanjang 1.280 px, JPEG 0,8 lalu turun sampai 0,4 selama > 900 KB, tanpa EXIF. Jalan di luar isolate UI.
- [ ] Di luar radius: peringatan dengan jaraknya, bukan larangan.
- [ ] Setelah Simpan: kembali ke Tugas, lalu sheet Detail tugas terbuka dengan "Isi berikutnya". Sheet itu dibuat di [08](08-tugas.md); sampai selesai, kembali ke Input dengan komoditas berikutnya.
- [ ] Toast "Harga terkirim · menunggu validasi" hanya setelah server menjawab dalam 3 detik; selain itu "Tersimpan di HP · dikirim otomatis saat online" (KD6).
- [ ] Komoditas sudah tercatat tetapi belum terkirim: entri lokal diganti. Yang sudah terkirim lewat `PATCH` di [09](09-konflik.md).

## Kriteria terima

| ID  | Perilaku |
| --- | -------- |
| H1  | Mode pesawat: 20 harga dengan foto tersimpan, aplikasi dimatikan paksa, semuanya masih ada (L1) |
| H2  | Simpan sampai konfirmasi p95 ≤ 200 ms di ponsel Android uji terendah |
| H3  | Penyimpanan penuh: Simpan gagal jelas, tanpa entri atau foto setengah jadi (L12) |
| H4  | Ketuk Simpan dua kali cepat: satu entri |
| H5  | Foto 12 MP dari kamera ponsel uji menjadi tegak, di bawah 1 MB, dan tanpa EXIF |
| H6  | Lokasi tiruan aktif: entri tercatat `simulasi` |
| H7  | Nilai 0, negatif, atau di atas batas ditolak di layar dengan alasan |
| H8  | 360×740 dengan navigasi tiga tombol: tidak ada yang bergulir atau tertutup keypad (L13) |
| H9  | Teks 130%: Input tetap utuh; bila tidak muat, keypad mulai ciut |
| H10 | Lima petugas, sepuluh harga: median ≤ 20 detik per harga termasuk foto |

## Catatan

`GROSIR` tidak ditampilkan karena server menolaknya (`TIPE_BELUM_DIDUKUNG`).

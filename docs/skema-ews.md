# Skema Peringatan Dini (EWS)

Sumber kebenaran: migrasi `000112`, `000140`, dan `000144`; mesin aturan di `crates/contexts/ews/src/mesin.rs`;
akses basis data di `crates/adapters/postgres-primary/src/ews_ops.rs`.

Tabel EWS sudah ada sejak `000112`, jadi tidak ada tabel baru. Migrasi `000140` menambah jenis alert, dan `000144`
menambah kolom, trigger, dan tiga aturan awal.

## Alur

```
entri_harga, harga_eksternal, stok_cold_storage,          worker, job "ews" (tiap 5 menit)
cuaca_harian, prediksi_harga / ml_predictions,      ──▶   atau POST /v1/ews/evaluasi
gangguan_jalan                                                     │
                                                                   ▼
                              satu transaksi: ews_alert + ews_riwayat + ews_event + ews_notifikasi + outbox + audit_log
                                                                   │ setelah commit
                 ┌──────────────────────────┬──────────────────────┴───────────┐
                 ▼                          ▼                                  ▼
   Redis apiv2:ews:events       job "ews_notifikasi" (30 dtk)      job "outbox_relay" (5 dtk)
   → SSE /v1/ews/stream         → Web Push dan email               → kartu intervensi, evaluasi siklus
```

## Nama di rancangan dan nama di basis data

| Rancangan                    | Tabel                   | Catatan                                                            |
| ---------------------------- | ----------------------- | ------------------------------------------------------------------ |
| `ews_aturan`                 | `aturan_ews`            | Versi lama setiap ambang tersimpan di `aturan_ews_riwayat`.        |
| `ews_alert`                  | `ews_alert`             |                                                                    |
| `ews_alert_riwayat`          | `ews_riwayat`           | Append-only, dijaga trigger.                                       |
| `ews_preferensi_notifikasi`  | `preferensi_notifikasi` | Satu baris per pengguna dan kanal.                                 |
| `push_subscriptions`         | `langganan_push`        | `endpoint` unik.                                                   |
| `outbox_events`              | `outbox`                | Event `EwsAlertTriggered`.                                         |
| (antrean kirim)              | `ews_notifikasi`        | Satu baris per alert, pengguna, dan kanal.                         |
| (urutan peristiwa SSE)       | `ews_event`             | `id` menjadi `Last-Event-ID`.                                      |

| Kolom di rancangan                  | Kolom di basis data                                                                 |
| ----------------------------------- | ----------------------------------------------------------------------------------- |
| `metrik`                            | `aturan_ews.jenis`; API juga mengirim `metrik` (tabel di bawah).                     |
| `window_hari`                       | `jendela_hari`                                                                      |
| `cooldown_menit`                    | `cooldown_jam` (dalam jam)                                                          |
| `diperbarui_oleh`, `diperbarui_pada`| `diubah_oleh_id`, `diubah_pada`                                                     |
| `nilai_aktual`                      | `ews_alert.nilai`, dengan `satuan_nilai`                                            |
| `terdeteksi_pada`                   | `ews_alert.dibuat_pada`                                                             |
| `meta_json`                         | `ews_alert.meta`                                                                    |

| Status di rancangan | Status di basis data                                 |
| ------------------- | ---------------------------------------------------- |
| `AKTIF`             | `BARU`                                               |
| `DIAKUI`            | `DIAKUI`                                             |
| `DITINDAKLANJUTI`   | `DIESKALASI`                                         |
| `SELESAI`           | `SELESAI` dengan `penutupan = 'SELESAI'`             |
| `DIABAIKAN`         | `SELESAI` dengan `penutupan = 'DIABAIKAN'`           |

`DIABAIKAN` tidak dijadikan status sendiri supaya semua yang menghitung alert terbuka (`status <> 'SELESAI'`, termasuk
indeks unik dan dasbor) tetap benar.

## Yang diukur setiap jenis

| `jenis`             | `metrik` di API      | Nilai yang diukur                                                                    | Satuan | `sumber_data`          |
| ------------------- | -------------------- | ------------------------------------------------------------------------------------ | ------ | ---------------------- |
| `LONJAKAN_HARGA`    | `KENAIKAN_HARGA_PCT` | Harga terbaru terhadap rata-rata jendela. Entri lapangan dulu, lalu harga resmi.     | %      | `HARGA`                |
| `DEVIASI_PREDIKSI`  | `DEVIASI_PREDIKSI`   | Harga nyata terhadap proyeksi untuk tanggal yang sama, ke dua arah.                  | %      | `PREDIKSI`             |
| `GANGGUAN_LOGISTIK` | `GANGGUAN_LOGISTIK`  | Jumlah poin gangguan jalan aktif: tutup total 2, terbatas 1.                         | poin   | `GANGGUAN_JALAN`       |
| `ANOMALI_CUACA`     | `CUACA_EKSTREM`      | Jumlah hujan dalam jendela. Hari yang sama dari dua sumber dihitung sekali.          | mm     | `OPEN_METEO` / `BMKG`  |
| `ANOMALI_DATA`      | `ANOMALI_INPUT`      | Bagian entri lapangan yang ditolak atau dicurigai; perlu cukup banyak entri.         | %      | `ENTRI`                |
| `KELANGKAAN_STOK`   | `KELANGKAAN_STOK`    | Penurunan stok layak pakai di gudang dingin sejak awal jendela.                      | %      | `STOK`                 |

- Proyeksi pembanding diambil dari model produksi (`prediksi_harga`). Bila tidak ada, dari siklus ML yang terbit
  (`ml_predictions`), yaitu angka yang juga dilihat pengguna.
- Data contoh (`sumber = 'DEMO'`), siklus sintetis, dan siklus bayangan tidak pernah memicu alert.
- Alert dari pipeline ML (`ml_inflasi_signals`) masuk ke tabel yang sama dengan `sumber_data = 'ML'`.
- Ambang hujan berbeda per komoditas, jadi satu wilayah bisa memicu beberapa alert hujan sekaligus. Judulnya menyebut
  komoditas yang berisiko supaya tidak tampak ganda.
- `OVER_SUPPLY` ada di enum tetapi belum punya pengukuran, jadi tidak pernah dibuat mesin.

## Kapan alert dibuat, dinaikkan, atau diredam

`dedup_key` adalah `jenis|komoditas|kabupaten` (`-` bila kosong). Indeks `uq_ews_alert_dedup_aktif` menjamin paling
banyak satu alert terbuka per kondisi, juga bila dua proses mengevaluasi bersamaan.

1. Belum ada alert terbuka dan ambang tercapai: alert baru.
2. Ada alert terbuka dan tingkatnya naik: alert yang sama dinaikkan, dengan catatan di riwayat. Bila naik ke `KRITIS`,
   statusnya kembali ke `BARU` supaya ditindaklanjuti lagi.
3. Ada alert terbuka dengan tingkat sama atau lebih tinggi: tidak ada perubahan.
4. Alert ditutup kurang dari `cooldown_jam` yang lalu: diam, kecuali kondisinya `KRITIS`.

Alert tidak ditutup otomatis saat kondisinya reda. Penutupan selalu keputusan orang.

## Notifikasi

- Penerima: semua pengguna aktif yang punya izin `ews.akui`, lewat kanal yang disebut aturannya. Preferensi pengguna
  menyaring kanal dan tingkat minimal (bawaan `SIAGA`), kecuali untuk `KRITIS` yang selalu dikirim.
- Baris antrean unik per alert, pengguna, dan kanal, sehingga evaluasi ulang tidak mengirim dua kali. Hanya kenaikan
  ke `KRITIS` yang mengirim ulang.
- Web Push memakai VAPID. Jawaban `404` atau `410` menghapus langganannya dari `langganan_push`; galat lain diulang
  dengan jeda yang makin panjang.
- Tanpa `SMTP_*` atau `VAPID_*` di `.env`, pengiriman hanya dicatat (`status = 'DICATAT'`), tidak dikirim.

## Tindak lanjut lewat outbox

Alert `SIAGA` atau `KRITIS` menulis `EwsAlertTriggered` ke `outbox` dalam transaksi yang sama. `event_id` diturunkan dari
alert dan tingkatnya, dan `outbox_consumer_dedup` mencatat konsumen yang sudah memprosesnya, jadi pengulangan aman.

- `intervensi`: satu kartu otomatis `INT-EWS-<id>` per alert. Alert tanpa komoditas (jalan, mutu data) tidak membuat
  kartu karena kartu wajib punya komoditas.
- `siklus`: siklus ekonomi dievaluasi ulang.

## API

| Rute                                   | Izin                           |
| -------------------------------------- | ------------------------------ |
| `GET /v1/ews`, `/{id}`, `/{id}/riwayat`, `/stream`, `/aturan` | `ews.lihat` |
| `PUT /v1/ews/aturan/{id}`, `POST /v1/ews/evaluasi` | `ews.atur_ambang`  |
| `POST /v1/ews/bulk`                    | `ews.akui` atau `ews.eskalasi`, menurut aksinya |
| `/v1/ews/notifikasi/*`                 | `ews.akui`                     |

`POST /v1/ews/bulk` menerima `{ action, ids, alasan }` dengan aksi `akui`, `eskalasi`, `selesai`, dan `abaikan`.
`abaikan` wajib disertai alasan minimal 3 karakter. `PUT /v1/ews/aturan/{id}` menolak dengan `409` bila aturan sudah
diubah orang lain sejak dibaca.

## Batas saat ini

- Aturan harga, stok, dan cuaca baru ada untuk beras medium, bawang merah, dan cabai merah keriting. Aturan jalan,
  mutu data, dan deviasi proyeksi berlaku untuk semua komoditas dan wilayah.
- Ambang aturan yang ada bisa diubah di halaman Peringatan Dini, tetapi aturan baru hanya bisa ditambah lewat migrasi
  atau seed (`db/seeds/reference/07_ews_aturan.sql`).
- Ambang awal adalah nilai pembuka untuk ditinjau TPID, bukan ambang resmi.

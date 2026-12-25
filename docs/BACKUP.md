# Backup dan pemulihan

VM membuat backup tiap hari pukul 08.00 dan 20.00 WIB. Jadwal yang terlewat karena VM mati dijalankan begitu VM menyala.
Setiap backup diunduh ulang dari S3 dan dipulihkan ke database sementara; baru setelah cocok, ia dianggap sah.

| | |
|---|---|
| Lokasi | `backup/<tahun>/<bulan>/<tanggal>/garda-<lingkungan>-<waktu>-WIB.zip` di bucket lingkungan aktif |
| Retensi | 7 hari; 3 backup sah terakhir selalu disimpan walau sudah lewat 7 hari |
| Salinan lokal | 2 zip terakhir di `backups/terjadwal/` pada VM |
| RPO | Paling banyak ±12 jam data hilang (jarak antarbackup) |
| RTO | Lihat "uji restore" di `make backup/status`, ditambah waktu mulai ulang layanan |

## Perintah (dari laptop)

    make backup/status              # kesehatan, usia, kapasitas
    make backup/list                # daftar backup
    make backup/now                 # backup sekarang
    make backup/verify [ID=...]     # uji restore, database tidak berubah
    make backup/restore [ID=...]    # pulihkan; tanpa ID = backup sah terbaru
    make backup/undo                # batalkan pemulihan terakhir

Pemasangan pertama: `make backup/kunci`, simpan kuncinya, lalu `make backup/pasang`. Jalankan `make backup/pasang` lagi
setelah mengubah berkas di `scripts/backup/systemd/`.

## Isi

| Berkas dalam zip | Isi |
|---|---|
| `db/*.dump` | Seluruh database (`pg_dump -Fc`, zstd) |
| `volume/*.tar.gz` | Unggahan lapangan dan arsip audit |
| `rahasia.tar.cms` | Terenkripsi: peran PostgreSQL, `.env`, compose, migrasi, konfigurasi dan sertifikat Caddy |
| `manifest.json` | SHA-256 tiap berkas, jumlah baris tiap tabel, versi migrasi, image yang berjalan, isi S3 lain |

Tidak ikut:

- **Redis**: hanya cache dan pembatas laju, terisi sendiri.
- **`raw/`, `gold/`, `models/` di S3**: sudah berada di S3. Manifest hanya mencatat jumlah dan ukurannya. Backup berada di
  bucket yang sama, jadi bila bucket atau akun R2 hilang, data dan backup hilang bersamaan.
- **Image Docker**: dibangun ulang dengan `make deploy`.
- **Ubin rute**: dibuat ulang dengan `scripts/routing/build-tiles.sh`.
- **Volume MongoDB lama** (`garda_pipeline_mongo_data`): tidak dipakai layanan mana pun.

Dump database tidak dienkripsi, supaya VM bisa memulihkannya tanpa kunci. Perlakukan isi bucket sebagai data rahasia.

## Kunci pembuka

`secrets/backup/kunci-backup.key` ada di laptop dan tidak pernah dikirim ke VM. Simpan salinannya di pengelola kata sandi.
Tanpa kunci ini `.env` di dalam backup tidak bisa dibuka, dan tanpa `AES_KEY` data terenkripsi di database tidak terbaca.

## Kejadian 1: data terhapus atau salah

1. `make backup/list`, pilih backup sebelum kejadian. Backup terbaru bisa saja sudah memuat kerusakannya.
2. `make backup/restore ID=garda-staging-...`
3. Baca ringkasan perbedaan tabel, lalu ketik nama database untuk melanjutkan.

Sebelum langkah 3 database hidup tidak berubah. Setelahnya, skrip menghentikan layanan, menyimpan dump kondisi saat ini
di `backups/sebelum-pulih/`, menukar database dalam satu transaksi, dan menyalakan layanan lagi. Bila layanan tidak sehat,
database semula dikembalikan otomatis.

Database lama tetap ada sebagai `garda_inflasi_sebelum_<waktu>` dan memakan disk. Setelah yakin, hapus di VM:

    docker exec garda-postgres psql -U garda -d postgres -c 'DROP DATABASE garda_inflasi_sebelum_<waktu>'

Bila ringkasan menyebut versi migrasi berbeda, jalankan `make deploy ARGS="--with-migrate"` setelah pemulihan.

## Kejadian 2: database korup

Sama seperti kejadian 1. Bila dump kondisi saat ini gagal karena korup:

    make backup/restore TANPA_BACKUP_AWAL=1

Bila PostgreSQL sama sekali tidak bisa menyala, ikuti kejadian 3 mulai langkah 4 dengan volume database yang baru.
Jangan menghapus volume lama; ganti namanya lewat `POSTGRES_VOLUME`.

## Kejadian 3: VM hilang total

1. Unduh zip terbaru dan `.sha256`-nya dari dasbor R2 ke laptop, lalu periksa:

       shasum -a 256 -c garda-staging-....zip.sha256
       unzip garda-staging-....zip -d pulih && cd pulih

2. Buka rahasia dengan kunci di `secrets/backup/`:

       openssl cms -decrypt -binary -inform DER -in rahasia.tar.cms -inkey <repo>/secrets/backup/kunci-backup.key -out rahasia.tar
       tar -xf rahasia.tar && mkdir konfigurasi && tar -xzf rahasia/konfigurasi.tar.gz -C konfigurasi

3. Siapkan VM baru: isi `.env.deploy`, jalankan `make deploy/init-vm`, lalu salin `konfigurasi/.env` ke folder deploy di VM.
   Pulihkan folder `caddy-gardainflasi` dan hardening (`scripts/hardening/README.md`).
4. Nyalakan hanya PostgreSQL dan Redis, lalu buat peran. Pesan bahwa peran `garda` sudah ada boleh diabaikan:

       docker exec -i garda-postgres psql -U garda -d postgres < rahasia/globals.sql

5. `make backup/pasang`, lalu `make backup/restore TANPA_BACKUP_AWAL=1`.
6. Pulihkan volume, contoh:

       docker run --rm -i -v garda_lapangan_uploads:/v postgres:16-alpine tar -xzf - -C /v < volume/garda_lapangan_uploads.tar.gz

7. `make deploy`, arahkan DNS Cloudflare ke IP baru, lalu periksa `make backup/status`.

## Bila backup gagal

Skrip mencoba lagi 10 menit kemudian, paling banyak 3 kali. Timer kedua memeriksa tiap jam dan gagal bila backup sah
terakhir lebih tua dari 13 jam. Lognya di VM:

    systemctl list-timers 'garda-backup*'
    sudo journalctl -u garda-backup -u garda-backup-cek --since today

Email terkirim bila `SMTP_HOST` dan `BACKUP_NOTIF_EMAIL` terisi di `.env` VM. Pengaturan lain ada di `env.example`.

Pesan yang mungkin muncul:

- **Disk tidak cukup**: tidak ada yang ditulis. Bersihkan cache build Docker atau dump lama di `backups/`.
- **Tabel menyusut atau hilang**: jumlah barisnya turun lebih dari separuh sejak backup sebelumnya. Periksa segera, karena
  backup yang masih utuh terhapus setelah 7 hari.

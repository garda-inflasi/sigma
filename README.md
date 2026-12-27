# Garda Inflasi

Platform pengendalian inflasi daerah (Aceh): data harga pangan dari lapangan dan sumber resmi dikumpulkan,
divalidasi, dianalisis (peringatan dini, prediksi dengan penjelasan faktor, peta surplus–defisit), lalu
diterjemahkan menjadi intervensi dan policy brief. Arsitektur lengkap: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Ringkasan platform

| Lapis | Isi | Modul |
| --- | --- | --- |
| 1 Data | Aplikasi lapangan (PWA offline-first), validasi harga bertahap, master data, sumber data eksternal | `lapangan`, `harga`, `master`, `sumber-data`, `ingestion` |
| 2 Analitik | Peringatan dini (rule engine + SSE), prediksi dan XAI (retraining terjadwal), peta spasial 23 kabupaten/kota, cold storage dan telemetri suhu | `ews`, `prediksi`, `spasial`, `cold-storage` |
| 3 Keputusan | Dashboard operasional dan eksekutif, policy brief, KPI | `dashboard`, `eksekutif`, `policy-brief`, `kpi`, `siklus` |
| 4 Tindakan | Intervensi (kanban 3 siklus) dengan persetujuan berjenjang | `intervensi` |
| Tata kelola | Autentikasi (MFA, SSO Google, sesi), RBAC berbasis basis data, audit trail berantai hash, profil dan riwayat aktivitas akun | `auth`, `audit` |

Prinsip keamanan yang ditegakkan di API Go (bukan hanya UI): izin granular `domain.aksi` dari basis data,
**cakupan baris** per peran (Koordinator dan Agregator hanya kabupatennya, Mahasiswa hanya entrinya sendiri),
**pemisahan tugas** (pencatat, validator, dan penerbit harga tiga orang berbeda; pengaju persetujuan intervensi tidak boleh
memutusnya; Admin Sistem tanpa hak persetujuan bisnis), MFA, dan jejak audit append-only.

## Isi repositori

| Lokasi | Isi |
| --- | --- |
| `apps/api` | API Go (Gin + GORM, hexagonal per modul) dengan empat biner di `cmd/`: `api`, `worker`, `migrate`, `seed` (serta `gardactl`). Lihat [apps/api/README.md](apps/api/README.md) |
| `apps/web` | Web Next.js 16: konsol (`app/(console)`), aplikasi lapangan PWA (`app/lapangan`), dan BFF (`app/api`) |
| `apps/ml` | Layanan ML Python (pustaka standar saja): peramalan harga, backtest, faktor XAI. HTTP internal `/health`, `/train`, `/predict` |
| `db/migrations` | Migrasi goose (PostgreSQL), satu-satunya sumber kebenaran skema |
| `db/seeds` | Seeder SQL-first: `reference/` (aman di produksi), `admin/`, `demo/` (ditolak bila `APP_ENV=production`) |
| `packages/contracts` | Kontrak OpenAPI (`openapi.yaml`, sumber tunggal) dan kontrak bersama API-web |
| `docker`, `compose*.yaml` | Image (api, web, ml, caddy), stack infra, aplikasi, dan produksi |
| `scripts` | Build, deploy, rollback, backup |
| `docs/todos` | Rencana kerja per fitur; mulai dari [00-cara-kerja.md](docs/todos/00-cara-kerja.md) |

## Prasyarat

| Kebutuhan | Versi / catatan |
| --- | --- |
| Go | Sesuai `apps/api/go.mod` (juga `go.work` di akar) |
| Node.js + pnpm | Node LTS terkini; pnpm lewat `corepack enable` |
| Docker | Untuk PostgreSQL, Redis, demo penuh, dan **tes integrasi Go** (dockertest) |
| Python | 3.11+ untuk layanan ML lokal dan `make test/ml` (tanpa dependensi pihak ketiga) |
| `make` | Semua perintah di bawah memakai Makefile |

## Konfigurasi environment

`make setup/env` menyalin [env.example](env.example) ke `.env` (akar) dan `apps/web/.env.local`. Variabel yang paling
sering disentuh (daftar lengkap beserta penjelasan ada di `env.example`):

| Variabel | Fungsi |
| --- | --- |
| `APP_ENV` | `production` mengaktifkan cookie `Secure`, penegakan MFA, dan menolak seed demo |
| `DB_HOST` `DB_PORT` `DB_USER` `DB_PASSWORD` `DB_NAME` | Koneksi PostgreSQL (atau `DATABASE_URL`) |
| `REDIS_URL` | Cache, batas laju, pub/sub SSE EWS |
| `JWT_SECRET`, `AES_KEY` | Penandatanganan token dan enkripsi rahasia MFA (wajib kuat di produksi) |
| `SEED_ADMIN_EMAIL`, `SEED_ADMIN_PASSWORD` | Akun admin awal (`make db/seed/admin`, wajib ganti sandi saat masuk pertama) |
| `ML_SERVICE_URL` | Alamat layanan ML; kosong = pelatihan model menjawab 503, data demo tetap tampil |
| `INGEST_SCHEDULER` | Penjadwal ingestion sumber data (PIHPS, BMKG, BPS, Bapanas, OpenWeather) |
| `BPS_API_KEY`, `BPS_VARIABEL_JSON`, `BAPANAS_API_KEY`, `SP2KP_API_KEY` | Akses sumber data resmi, lihat [Kunci API sumber data](#kunci-api-sumber-data) |
| `DEPLOY_ENV`, `S3_BUCKET_DEV` `S3_BUCKET_STAGING` `S3_BUCKET_PROD` | Bucket R2 per lingkungan. Bila dev berbagi bucket, isi `S3_BUCKET_DEV=<bucket>/dev`; mesin pengembangan menolak start dengan `DEPLOY_ENV=staging` atau `prod` |
| `EWS_EVAL_INTERVAL`, `INTERVENSI_*` | Evaluasi EWS, kartu intervensi otomatis, eskalasi SLA |
| `JOB_*_INTERVAL` | Interval job worker (lihat bagian Worker) |
| `SMTP_*`, `VAPID_*` | Email dan Web Push |
| `ANTHROPIC_API_KEY`, `LLM_MODEL` | Generator policy brief; tanpa kunci memakai templat |
| `SSO_GOOGLE_*`, `MFA_ENFORCE` | SSO Google dan penegakan MFA |
| `NEXT_PUBLIC_API_BASE_URL`, `GO_API_BASE_URL` | Web: `/api` agar tampil dari API (kosong = mode mock); tujuan proxy dev |

### Kunci API sumber data

Tanpa kunci, BPS WebAPI dan Bapanas berstatus `SKIPPED` di halaman Pipeline & Crawler, lengkap dengan alasannya, dan crawler
tidak mengirim permintaan apa pun. Sumber lain (PIHPS, SP2KP, BMKG, Open-Meteo, DJPK, tabel web BPS) tidak memerlukan kunci.

| Sumber | Yang diisi | Cara mendapatkan |
| --- | --- | --- |
| BPS WebAPI | `BPS_API_KEY` dan `BPS_VARIABEL_JSON` | Daftar akun di <https://webapi.bps.go.id>, lalu buat aplikasi. Akunnya terpisah dari akun PST BPS |
| Panel Harga Bapanas | `BAPANAS_API_KEY` | Ajukan ke Badan Pangan Nasional (Pusdatin atau PPID). Tidak ada pendaftaran mandiri yang kami temukan |
| SP2KP Kemendag (opsional) | `SP2KP_API_BASE_URL` dan `SP2KP_API_KEY` | Ajukan ke Kementerian Perdagangan (pengelola SP2KP atau PPID), dan minta sekaligus dokumentasi API-nya |

- **BPS:** kunci saja hanya mengaktifkan `ihk_150`. Indikator lain butuh id variabel di `BPS_VARIABEL_JSON`. Nilainya
  `"<var>"` untuk tabel domain Aceh (1100), `"<domain>:<var>"` untuk domain lain (mis. `0000` nasional, hanya baris
  Aceh yang disimpan), atau `"<domain>:<var>:<turvar>"` bila tabel tidak punya kolom Jumlah/Total. Isi `"-"` untuk
  indikator yang memang tidak diterbitkan BPS: indikator itu dilewati tanpa dihitung gagal. Peta yang dipakai di dev
  dan staging (diperiksa 22 Desember 2026):

  | Indikator | Nilai | Tabel BPS | Data terbaru |
  | --- | --- | --- | --- |
  | `inflasi_mtm`, `inflasi_yoy`, `inflasi_ytd`, `ihk` | `563`, `564`, `565`, `2` | Inflasi & IHK 2022=100, 6 kota IHK | bulanan 2026 |
  | `pengeluaran_per_kapita` | `247` | Pengeluaran per kapita disesuaikan (IPM), kab/kota | 2026 |
  | `pengeluaran_makanan` | `-` | Tidak ada tabel per wilayah yang masih terbit | - |
  | `pdrb_adhb`, `pdrb_adhk`, `pertumbuhan_ekonomi` | `397`, `399`, `447` | PDRB tahunan seri 2010, kab/kota | 2025 |
  | `tpt`, `tpak` | `206`, `205` | Sakernas, kab/kota | 2025 |
  | `upah_buruh` | `0000:583` | Upah/gaji bersih sebulan, kolom Jumlah, Februari & Agustus | 2026 |
  | `ntp` | `0000:1741:6` | NTP per provinsi 2018=100, kolom Petani (NTP gabungan) | bulanan 2026 |
  | `produksi_padi` | `0000:2506` | Produksi padi per provinsi, baris Tahunan | 2026 |
  | `produksi_kayu` | `0000:2165` | Produksi kayu bulat per provinsi | 2025 |
  | `produksi_perikanan` | `0000:1054` | Perikanan tangkap laut per provinsi | 2024 |

  `inflasi_mtm_kota` dan `inflasi_tahunan_kota` (inflasi per kota sejak 2019, domain 0000 variabel 1) tidak perlu diisi
  di peta: variabelnya sudah tertanam di crawler. Rilis bulanannya dicek otomatis tanggal 1–5.

  Indikator tahunan dibaca sampai dua tahun ke belakang karena BPS menerbitkannya dengan jeda.
- **SP2KP:** kunci tidak wajib. Tanpa kunci, crawler memakai API publik `https://api-sp2kp.kemendag.go.id`, yang menjawab
  tanpa CAPTCHA. Bila Kemendag memberi jalur resmi, isi `SP2KP_API_BASE_URL` dan `SP2KP_API_KEY`; kunci hanya dikirim ke
  alamat itu. Bila suatu endpoint meminta CAPTCHA, dataset itu berhenti dengan `SKIPPED` dan kode `BLOCKED_CAPTCHA`;
  crawler tidak mencoba melewatinya.
- Setelah mengubah kunci di `.env`, buat ulang container crawler: di server lewat
  `bash scripts/deploy/deploy.sh --only=crawler`, di lokal lewat
  `docker compose --project-directory . -f docker/compose.yaml up -d crawler`.

### DJPK dan SP2KP: harian dan backfill

- **Harian:** Senin–Sabtu 08:00 WIB, satu instans saja (advisory lock PostgreSQL). Jendelanya 7 hari ke belakang sampai
  7 hari ke depan; DJPK membaca bulan-bulan terbaru dan Desember tahun lalu selama masa revisi (sampai Juni).
- **Anti-duplikat:** setiap nilai punya kunci di `crawl_data_keys`. Baris yang sudah tersimpan tanpa perubahan tidak
  ditulis lagi (`jumlah_dilewati_duplikat`); nilai yang direvisi sumbernya ditulis sebagai baris baru. ML hanya dipicu
  bila `jumlah_baru > 0`.
- **Backfill:** `crawler backfill --source SP2KP --from 2024-01-01`, `crawler backfill --source DJPK --from 2011-01-01`,
  tombol "Backfill riwayat" (superadmin) di Pipeline & Crawler, atau `POST /v1/ml/crawler/run` dengan
  `{"sumber":["DJPK"],"mode":"full_backfill","from":"2011-01-01"}`. Bila terputus, jalankan lagi: potongan yang selesai
  tercatat di `crawl_backfill_checkpoint` dan dilewati.
- **Statistik SP2KP Aceh:** tiga dataset arsip di samping `sp2kp_kemendag_harian`. Ketiganya hanya masuk Zona 1: tidak
  ditulis ke `harga_eksternal`, tidak memicu pelatihan, dan tidak dibaca ML. Harga 0 dari SP2KP berarti tidak ada
  laporan dan disimpan sebagai NULL.

  | Dataset | Isi | Backfill sejak |
  | --- | --- | --- |
  | `sp2kp_harga_pasar_aceh` | Harga tiap variant di tiap pasar | `SP2KP_STATISTIK_SEJAK` (bawaan 2020-01-01; data ada sejak Februari 2024) |
  | `sp2kp_harga_variant_aceh` | Harga tiap variant per kab/kota | sama |
  | `sp2kp_tabulasi_harga_aceh` | Harga dan HET/HA per kab/kota, dari CSV Tableau publik `analitik.kemendag.go.id` | Januari 2026 |

  Daftar pasar, variant, dan kab/kota dibaca dari master SP2KP di setiap run. `SP2KP_TIPE_KOMODITAS` (bawaan `1`,
  Barang Kebutuhan Pokok) memilih tipe komoditasnya. Bila tabulasi gagal dengan pesan "view Tableau … tidak terbaca",
  cari workbook baru di halaman Statistik > Tabulasi dan isi `SP2KP_TABLEAU_VIEW`. **Kode kab/kota SP2KP bukan kode
  BPS** (1101 = Aceh Selatan di SP2KP, Simeulue di BPS): kode aslinya ada di atribut `wilayah_kode`, sedangkan
  `kabupaten_kode` berisi kode BPS yang dicocokkan lewat nama.
- **Ukuran:** backfill DJPK nasional sekitar 105 ribu permintaan dan 10 juta kunci (beberapa GB di PostgreSQL). Pakai
  `DJPK_CAKUPAN=aceh` bila hanya Aceh yang diperlukan. Backfill SP2KP sekitar 11 ribu permintaan.

### Migrasi 138 dan 139

| Migrasi | Isi | Bila dibatalkan |
| --- | --- | --- |
| `000138_crawl_runs_status_dan_sumber_sha` | Status `SKIPPED` dan `SKIPPED_DUPLICATE`, kolom `sumber_sha256`, `run_id` sampai 160 karakter | Kedua status diubah kembali ke `ERROR` dan `STALE_CARRIED_FORWARD`; hash sumber hilang |
| `000139_dim_wilayah_kode_bmkg` | Kode desa BMKG untuk Aceh Barat Daya, Nagan Raya, dan Kota Sabang | Kembali ke kode lama yang dijawab 404 oleh BMKG |

Terapkan 138 sebelum menjalankan crawler versi baru, karena versi itu menulis kedua status tersebut. Cadangkan basis data
lebih dulu; `scripts/deploy/deploy.sh --backup` melakukannya sebelum deploy. Backup otomatis dan pemulihan: `docs/BACKUP.md`.

## Alur lokal (pengembangan)

```bash
make setup/env            # salin env.example ke .env dan apps/web/.env.local
pnpm install              # sekali saja
make docker/infra/up      # PostgreSQL + Redis
make db/migrate           # terapkan db/migrations
make db/seed/reference    # data referensi
make dev/api              # terminal 1: API di :8080
make dev/web              # terminal 2: web di :3000
```

Komponen tambahan (opsional, perlu bila fiturnya diuji):

```bash
cd apps/api && go run ./cmd/worker   # job terjadwal: KPI, dashboard, siklus, audit, pembersihan auth, retraining
cd apps/ml && python3 -m garda_ml    # layanan ML di :8000, lalu set ML_SERVICE_URL=http://localhost:8000
make ctl/ingest ARGS="daftar"        # utilitas CLI ingestion sumber data
```

**Worker** menjalankan job berinterval: `dashboard_refresh`, `kpi_hitung`, `siklus_evaluasi`, `audit_partisi`,
`audit_verifikasi` (rantai hash), `auth_pembersihan`, `prediksi_retraining` (retraining model dengan gerbang MAPE
terhadap baseline), serta penjadwal ingestion bila `INGEST_SCHEDULER` aktif. Interval diatur variabel `JOB_*_INTERVAL`.

Login dengan akun demo, mis. `superadmin@gardainflasi.id`, kata sandi `Garda2024!`.

MFA: akun yang sudah mengaktifkan MFA (di demo: `mfa@gardainflasi.id`, rahasia TOTP `JBSWY3DPEHPK3PXP`, kode
cadangan `BACKUP01`-`BACKUP03`) diminta kode OTP setelah kata sandi. Penegakan MFA bagi peran strategis,
manajerial, koordinator, dan admin diatur `MFA_ENFORCE` (kosong = hanya di `APP_ENV=production`), jadi lokal
dan demo tetap bisa masuk tanpa setup. Dengan `MFA_ENFORCE=true`, akun wajib-MFA yang belum setup diarahkan
ke `/mfa` dan sesinya hanya membuka endpoint setup.

- `NEXT_PUBLIC_API_BASE_URL=/api` di `apps/web/.env.local`. Panggilan `/api/v1/*` diteruskan Next ke Go
  (`GO_API_BASE_URL`) hanya saat `make dev/web`; di Docker/produksi Caddy yang meneruskannya.
- `make db/seed/reference` aman dijalankan berulang (idempoten).
- `make db/seed/demo` hanya menulis ke volume demo dan menolak basis data lain.
- `make db/migrate/down` membatalkan satu migrasi; `make db/migrate/version` mencetak versi skema.

## Demo lengkap dengan Docker

```bash
make docker/down          # bila stack dev menyala; nama kontainernya sama, datanya tetap
make docker/demo/up       # infra + migrasi + data referensi dan demo + worker + api + web + caddy
make docker/demo/down
```

Memakai port host alternatif agar tidak bentrok: web `http://localhost:8090` (HTTPS `8453`),
Postgres `5433`, Redis `6380`. Ubah lewat `DEMO_POSTGRES_PORT`, `DEMO_REDIS_PORT`,
`DEMO_CADDY_HTTP_PORT`, `DEMO_CADDY_HTTPS_PORT`.

Demo memakai volume sendiri (`garda_demo_postgres_data`, `garda_demo_redis_data`) sehingga tidak
menyentuh database dev, dan menolak menyala selama `garda-postgres` memakai volume lain. Datanya diisi
`scripts/db/seed-demo.sh` dari `db/seeds/reference` dan `db/seeds/demo`. Untuk mengulang dari data awal: `make docker/demo/down` lalu
`docker volume rm garda_demo_postgres_data garda_demo_redis_data` dan `make docker/demo/up`.
Login: `superadmin@gardainflasi.id` / `Garda2024!` (semua akun demo memakai kata sandi itu).
Login lewat web dibatasi 5 percobaan per menit per IP (BFF). API Go yang dijangkau langsung lewat `/api/v1/*`
membatasi percobaan auth (login, OTP, lupa/atur ulang kata sandi, SSO) per IP juga: `AUTH_RATE_LIMIT_PER_MENIT`, bawaan 10
di produksi dan `100000` di demo (`DEMO_AUTH_RATE_LIMIT_PER_MENIT`), karena e2e login ke API Go langsung ratusan kali per putaran.

Email (reset kata sandi, notifikasi EWS) di demo tidak keluar ke internet: `make docker/demo/up` ikut
menyalakan [Mailpit](https://mailpit.axllent.org) (service `mailpit`, profil compose `mailpit`) dan
mengarahkan `SMTP_HOST=mailpit` `SMTP_PORT=1025` ke sana tanpa autentikasi (`SMTP_USERNAME` kosong = tanpa
AUTH). Kotak masuknya di `http://localhost:8025` (hanya loopback host; ubah dengan `DEMO_MAILPIT_PORT`),
API-nya di `http://localhost:8025/api/v1/messages` (dipakai e2e `auth.spec.ts`, variabel `E2E_MAILPIT_URL`).
Tautan reset memakai `APP_PUBLIC_URL` (`http://localhost:8090`). Produksi tidak menjalankan Mailpit:
profilnya tidak pernah diaktifkan oleh `compose.prod.yaml` maupun skrip deploy.

**Masuk dengan Google (mock OIDC): belum tersambung.** Sejak API pindah ke Rust, `docker/compose.yaml` tidak meneruskan
`SSO_GOOGLE_*` ke `api` dan nama variabel penerbitnya berbeda, jadi tombolnya tidak tampil. Cara yang dimaksud: `make docker/demo/up` juga menyalakan penyedia OIDC palsu
([mock-oauth2-server](https://github.com/navikt/mock-oauth2-server), service `sso-mock`, profil compose
`sso-mock`) dan mengisi `SSO_GOOGLE_*` API untuknya, sehingga tombol "Masuk dengan Google" tampil di
`/masuk`. Penerbitnya `http://sso.localhost:8089/default` (ubah port dengan `DEMO_SSO_MOCK_PORT`) dan harus
identik bagi browser dan API: browser memetakan `*.localhost` ke loopback lalu port host `127.0.0.1:8089`
yang dipublikasikan, sedangkan container API menjangkaunya lewat alias jaringan `sso.localhost` pada port
yang sama. Cara masuk:

1. Buka `http://localhost:8090/masuk`, klik **Masuk dengan Google**.
2. Di halaman login mock isi *username* dengan nilai bebas (menjadi identitas Google / klaim `sub`) dan, pada
   kolom klaim, JSON dengan email akun demo yang sudah ada, mis.
   `{"email": "superadmin@gardainflasi.id", "email_verified": true}`, lalu **Sign-in**.
3. Masuk pertama menautkan akun itu ke `sub` tadi; selanjutnya gunakan *username* yang sama. Email yang
   tidak punya akun, `email_verified` salah/hilang, atau akun yang sudah tertaut ke `sub` lain ditolak
   dengan pesan di `/masuk`. Akun ber-MFA (`mfa@gardainflasi.id`) lanjut ke langkah kode OTP.

E2E-nya `apps/web/e2e/sso.spec.ts` (melepas tautan akun seed lewat `jalankanSql` sesudahnya). Produksi tidak
pernah menjalankan mock ini: profil `sso-mock` tidak diaktifkan `compose.prod.yaml` maupun skrip deploy
(`docker compose -f compose.yaml -f compose.prod.yaml config --services` tidak memuatnya). Google sungguhan:
[docs/DEPLOYMENT.md §3.7](docs/DEPLOYMENT.md).

`make docker/up` (port bawaan, basis data dev) menjalankan migrasi, menunggu `worker` sehat, lalu menyalakan layanan
lain. Tidak ada data demo yang diisi.

## Tes

```bash
go -C apps/api vet ./...
go -C apps/api test ./... -count=1     # butuh Docker (dockertest); tambah -short untuk melewati integrasi
make test/api/integration              # hanya paket integrasi
pnpm -C apps/web typecheck
pnpm -C apps/web test
make test/ml                           # unit Python layanan ML
make test/e2e                          # Playwright terhadap stack demo yang sedang berjalan
```

E2E (`apps/web/e2e`) berjalan terhadap stack Docker yang hidup, bukan server sementara: nyalakan
`make docker/demo/up` dulu (termasuk Mailpit, mock OIDC `sso-mock`, dan layanan ML). Stack itu wajib: e2e login ke API Go
langsung (`/api/v1/auth/login`) ratusan kali per putaran, dan hanya demo yang menyetel `AUTH_RATE_LIMIT_PER_MENIT` tinggi;
stack dengan bawaan (10/menit/IP) membuat e2e gagal dengan 429 `RATE_LIMITED`. Alamat web diatur `E2E_BASE_URL`
(bawaan `http://localhost:8090`), Mailpit `E2E_MAILPIT_URL` (bawaan `http://localhost:8025`), container
Postgres `E2E_PG_CONTAINER` (bawaan `garda-postgres`). Tes berjalan berurutan, memulihkan data yang
diubahnya, dan aman diulang. Data uji yang tidak punya endpoint hapus dibersihkan lewat SQL.

## Deploy

Lihat [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md). Deploy menjalankan migrasi sungguhan (gagal keras)
dan seed `reference`/`admin` saja, tidak pernah `demo`.

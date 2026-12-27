# Sketsa `api-mobile` dan SDK

Status: server (§2) sudah dibangun 26 Des 2026; SDK dan Flutter (§3, §4) masih sketsa. Melengkapi [api-mobile.md](api-mobile.md), yang memuat alasan dan keputusannya. Nama tipe dan
tabel di §3 dan §4 adalah usulan. Bagian bertanda ✔ sudah dicoba sebagai prototipe terpisah dan lulus tes; sisanya belum.

## 1. Gambaran utuh

```mermaid
flowchart LR
  subgraph HP["Ponsel: mobile/"]
    UI["app<br/>Flutter"] --> FFI["garda-sdk-ffi"] --> SDK["garda-sdk<br/>Rust murni"]
    SDK --> SQL[("SQLite")]
    UI --> NAT["Kamera, GPS, Keychain/Keystore,<br/>Google, FCM"]
  end
  subgraph VM["Server: apps/ + crates/"]
    AM["api-mobile"] --> HM["http-mobile"] --> HA["http-api"]
    A["api"] --> HA
    A --> AD["http-admin"]
    AM --> W["http-wiring"]
    A --> W
    HA --> CTX["contexts/*"]
    WK["worker"]
  end
  SDK -- "HTTPS /v1/*" --> AM
  HA --> PG[("PostgreSQL")]
  WK --> PG
  WK -- "FCM" --> NAT
  K["openapi/mobile.json"] -. "diuji" .-> HM
  K -. "tipe dihasilkan" .-> SDK
```

Panah antar-crate searah. Antara `mobile/` dan server hanya ada kontrak dan HTTP.

## 2. Server

### 2.1 Perjalanan satu permintaan

```mermaid
sequenceDiagram
  participant S as SDK
  participant G as Gerbang rute
  participant L as Tumpukan 9 lapis (http-core)
  participant H as Handler http-api
  participant D as PostgreSQL
  S->>G: metode + /v1/...
  alt tidak punya kebijakan atau khusus web
    G-->>S: 404
  else terdaftar
    G->>L: IP, batas body, laju, Bearer, izin
    L->>H: Principal
    H->>D: transaksi + cakupan + audit
    D-->>S: hasil
  end
```

### 2.2 Gerbang rute ✔

`http-mobile` memakai router dan kebijakan `http-api` seluruhnya, jadi fitur dan perbaikan web otomatis ada di mobile. Yang
tidak dilayani:

- **Rute admin** (`http-admin`: pengguna, peran, audit, ubah master langsung). Di web rute ini dijaga `ADMIN_CLIENT_KEY`,
  rahasia yang tidak boleh ada di aplikasi. `cargo xtask check-arch` melarang `api-mobile` bergantung pada `http-admin`.
- **Google versi web** (`authorize`, `callback`), karena kembalinya ke halaman web. Daftarnya `HANYA_WEB`.

`gerbang` dipasang paling luar dan menjawab 404 untuk rute tanpa kebijakan. `apps/api-mobile/tests/rute.rs` membandingkan
kebijakan dan jawaban tanpa token setiap rute web dengan mobile.

| Permintaan | Tanpa gerbang | Dengan gerbang |
| --- | --- | --- |
| Rute ada di router, tidak punya kebijakan | 200 tanpa token | 404 |
| `HEAD` ke rute `GET` yang butuh Bearer | **200 tanpa token** | 404 |
| Rute terdaftar, token salah | 401 | 401 |

Baris kedua sudah diperbaiki di `RouteTable::lookup`, jadi `api` juga menolaknya.

### 2.3 Perakitan bersama ✔

```rust
// crates/adapters/http-wiring
pub fn tumpuk(routes: Router, tabel: RouteTable, deps: G1LiveDeps, opsi: Opsi) -> Router; // 9 lapis + audit impersonasi
pub async fn layani(cfg: &AppConfig, klien: Klien, susun: impl FnOnce(..) -> Result<Router, String>) -> Result<(), Galat>;
```

`main.rs` kedua biner tinggal memilih `Klien` dan router. Access token memuat tujuan (`garda-api` atau `garda-mobile`),
sehingga token satu API ditolak API lainnya.

### 2.4 Sesi

```sql
ALTER TABLE refresh_tokens
  ADD COLUMN klien VARCHAR(8) NOT NULL DEFAULT 'WEB' CHECK (klien IN ('WEB', 'MOBILE'));
```

`Klien::umur_jam`: web 24 jam, mobile 30 hari sejak refresh terakhir; impersonasi paling lama 24 jam di keduanya. Refresh
token hanya diterima API milik kliennya.

Aturan rotasi `MOBILE` ✔, dengan `pengganti = HMAC(kunci, token lama)`:

| Token yang datang | Keadaan pengganti | Jawaban |
| --- | --- | --- |
| Masih berlaku | belum ada | Putar, kirim pengganti |
| Sudah diputar | belum dipakai | Kirim pengganti yang sama |
| Sudah diputar, lewat 10 detik | sudah dipakai atau tidak ditemukan | Pencurian: cabut sesi, catat `TOKEN_REUSE` |
| Sudah diputar, dalam 10 detik | sudah dipakai atau tidak ditemukan | Seperti web: access token baru tanpa refresh token |
| Dicabut atau kedaluwarsa | — | 401 |

Server tetap hanya menyimpan hash. Kunci HMAC diturunkan terpisah dari `JWT_SECRET`. Sesi `WEB` memakai aturan lama.

### 2.5 Masuk dengan Google ✔

1. `POST /v1/auth/sso/google/mobile/mulai` → `{ state, nonce }`, berlaku 10 menit dan sekali pakai.
2. Aplikasi masuk ke Google dengan `nonce` itu dan `serverClientId` = `SSO_GOOGLE_CLIENT_ID`.
3. `POST /v1/auth/sso/google/mobile` dengan `{ id_token, state }`.

Tanda tangan, penerbit, tujuan, masa berlaku, nonce, dan email terverifikasi diperiksa di server, lalu jalurnya sama dengan
web: akun terdaftar → tantangan MFA bila aktif → sesi `MOBILE`.

### 2.6 Push

Dibangun di [task 14](../tasks-mobile/14-notifikasi-push.md); bentuk akhirnya:

- `POST /v1/devices/push-token` dan `DELETE /v1/devices/push-token/{id}`, terikat pada sesi token. Mencabut sesi dari mana pun
  menghapus tokennya (trigger di `000165`).
- Peristiwa ditulis ke `outbox` dalam transaksi perubahannya. Relay di `worker` menyebarnya ke `notifikasi_perangkat` tanpa memanggil
  jaringan; job `push_perangkat` mengirim di luar transaksi lewat port `Pengirim` (adapter `fcm`).
- Isi: jenis dan ID, dengan judul umum. Tidak ada harga, nama, atau wilayah, karena tampil di layar terkunci.

## 3. SDK Rust

### 3.1 Lapisan

```text
garda-sdk/src/
  klien.rs       bangun SDK, konfigurasi, header versi aplikasi
  transport.rs   trait Transport + implementasi reqwest/rustls
  sesi.rs        token, refresh satu jalur
  galat.rs       dari balasan HTTP ke Galat
  kontrak/       tipe hasil generate dari openapi/mobile.json
  antrean.rs     mesin status (murni)
  simpan.rs      trait Simpanan + SQLite
  sinkron.rs     satu putaran pengiriman
  fitur/         akun, lapangan, harga, pantauan
```

```rust
#[async_trait]
pub trait Transport: Send + Sync {
    async fn kirim(&self, p: Permintaan) -> Result<Balasan, GalatJaringan>;
}
/// Diisi Dart: Keychain di iOS, Keystore di Android.
#[async_trait]
pub trait BrankasToken: Send + Sync {
    async fn baca(&self) -> Result<Option<String>, GalatBrankas>;
    async fn simpan(&self, refresh: &str) -> Result<(), GalatBrankas>;
    async fn hapus(&self) -> Result<(), GalatBrankas>;
}

pub enum Galat {
    Jaringan,                                   // luring atau putus
    SesiBerakhir,                               // ke layar masuk, antrean tetap ada
    WajibGantiSandi,
    WajibSetupMfa,
    TanpaIzin,
    Tunggu { detik: u64 },                      // 423, 429
    Tolak { kode: String, pesan: String },      // 4xx lain
    Server { request_id: Option<String> },      // 5xx
}
```

Kedua trait diganti tiruan dalam tes, sehingga alur masuk, refresh, dan sinkronisasi diuji tanpa ponsel.

### 3.2 Refresh satu jalur ✔

Permintaan yang kena 401 memanggil `segarkan(akses_yang_ditolak)`. Fungsi itu mengunci sesi, lalu:

1. akses di memori sudah berbeda dari yang ditolak → pakai yang baru, tanpa refresh kedua;
2. refresh berhasil → simpan ke brankas **sebelum** token baru dipakai;
3. ditolak server → sesi berakhir; gagal jaringan → token lama tetap disimpan.

Prototipe: 20 permintaan serentak menghasilkan satu refresh.

### 3.3 Antrean luring ✔

```mermaid
stateDiagram-v2
  [*] --> Antre
  Antre --> Mengirim: mulai kirim
  Mengirim --> Selesai: tersimpan, tanpa foto
  Mengirim --> FotoMenunggu: tersimpan, ada foto
  FotoMenunggu --> FotoMenunggu: gagal sementara
  FotoMenunggu --> Selesai: foto tersimpan
  Mengirim --> Antre: gagal sementara / aplikasi dibuka lagi
  Mengirim --> Konflik: 409
  Konflik --> Antre: pertahankan versi saya
  Mengirim --> Ditolak: 4xx permanen
  Ditolak --> Antre: diperbaiki petugas
```

Beda dari antrean web:

- Web meninggalkan entri di `MENYINKRON` selamanya bila aplikasi mati saat mengirim. Di sini kembali ke `Antre`; aman karena
  kunci idempotensinya sama.
- Web berhenti setelah lima kegagalan apa pun. Di sini gangguan jaringan tidak dihitung; hanya penolakan server yang berhenti.
- Foto punya status sendiri, jadi foto yang gagal tidak mengirim ulang harganya.

Antrean diikat ke akun. Bila akun lain masuk, entri lama tidak dikirim atas nama akun baru. Keluar saat antrean berisi
meminta konfirmasi. Penyimpanan antrean per akun dan foto di folder aplikasi, bukan di SQLite.

### 3.4 Permukaan FFI

```rust
pub async fn masuk(email: String, sandi: String) -> Result<HasilMasuk, Galat>;   // Sesi | PerluMfa
pub async fn verifikasi_mfa(kode: String) -> Result<Akun, Galat>;
pub async fn masuk_google(id_token: String, nonce: String) -> Result<HasilMasuk, Galat>;
pub async fn keluar(buang_antrean: bool) -> Result<(), Galat>;

pub async fn simpan_entri(e: EntriBaru) -> Result<EntriLokal, Galat>;            // selalu ke antrean dulu
pub async fn sinkronkan() -> Result<RingkasanSinkron, Galat>;                    // UI dan tugas latar
pub fn pantau_antrean() -> Stream<Vec<EntriLokal>>;

pub async fn acuan() -> Result<Acuan, Galat>;                                    // cache dulu, lalu ETag
pub async fn dashboard_operasional() -> Result<DashboardOperasional, Galat>;     // cache + waktu data
```

`simpan_entri` tidak pernah menunggu jaringan. Data pantauan yang diambil dari cache selalu membawa waktu datanya, sehingga
UI tidak menampilkan angka lama seolah terbaru.

## 4. Flutter

```text
mobile/app/lib/
  inti/          inisialisasi SDK, brankas token, router, tema
  fitur/<nama>/  layar + pengendali; hanya memanggil SDK
  native/        kamera, lokasi, push, Google, jadwal latar
```

Layar tidak memanggil HTTP langsung dan tidak memeriksa nama peran; menu dibentuk dari `akun.izin`.

## 5. Resep menambah satu fitur

1. Aturan bisnis di `crates/contexts/*` dan handler di `http-api`, bila belum ada.
2. Rutenya otomatis ada di mobile. Bila hanya untuk web, tambahkan ke `HANYA_WEB`.
3. Lengkapi operasinya di `openapi.yaml` dengan `x-klien: [mobile]`, lalu hasilkan `openapi/mobile.json`.
4. Dua tes kontrak hijau: daftar rute dan bentuk balasan.
5. Hasilkan ulang tipe SDK, tulis fungsi di `fitur/` beserta tes dengan `Transport` tiruan.
6. Buka lewat `garda-sdk-ffi`, lalu buat layarnya.

Langkah 1–4 masuk server dan boleh dirilis lebih dulu; langkah 5–6 menyusul dengan versi aplikasi.

## 6. Tes per lapis

| Lapis | Cara | Butuh |
| --- | --- | --- |
| Gerbang, rotasi, mesin status | Tes unit | — |
| Rute mobile | `scripts/uji/rust.sh` | PostgreSQL |
| SDK | `cargo test` dengan transport tiruan | — |
| SDK terhadap server | `garda-sdk` → kontainer `api-mobile` lokal | Docker |
| Aplikasi | Tes widget, lalu percobaan di perangkat nyata | Android dan iOS |

## 7. Yang belum terbukti

- `flutter_rust_bridge` dipanggil dari tugas latar di Android dan iOS, termasuk akses Keychain saat layar terkunci.
- Ukuran aplikasi setelah SDK Rust ditambahkan.
- Dua proses atau isolate yang me-refresh bersamaan; bila terpisah proses, kunci di memori tidak cukup.
- Kebutuhan memori `api-mobile`; angka 192 MB hanya titik awal.

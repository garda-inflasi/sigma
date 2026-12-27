// Dihasilkan dari openapi/mobile.json oleh `cargo run -p kontrak`. Jangan diubah dengan tangan.

///`AcuanDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct AcuanDto {
    ///Waktu data ini dihitung; tidak ikut menentukan `versi`.
    pub dibuat_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub komoditas: ::std::vec::Vec<KomoditasDto>,
    pub median_7_hari: ::std::vec::Vec<MedianDto>,
    pub pasar: ::std::vec::Vec<PasarDto>,
    pub versi: ::std::string::String,
}
///`AktivasiReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct AktivasiReq {
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub device: ::std::option::Option<::std::string::String>,
    ///Isi `token` pada tautan undangan.
    pub kode_undangan: ::std::string::String,
    pub password: ::std::string::String,
}
///`AktivitasDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct AktivitasDto {
    pub aksi: ::std::string::String,
    ///Kalimat siap tampil.
    pub ringkasan: ::std::string::String,
    pub waktu: ::chrono::DateTime<::chrono::offset::Utc>,
}
///`AsalDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct AsalDto {
    pub dicatat_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub diterima_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    ///Sama dengan `local_id` untuk entri dari aplikasi ini.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub idempotency_key: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub local_id: ::std::option::Option<::std::string::String>,
    ///`X-Device-Id` saat dikirim.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub perangkat: ::std::option::Option<::uuid::Uuid>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub tugas_id: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub versi_app: ::std::option::Option<::std::string::String>,
}
///`AwalGoogleDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct AwalGoogleDto {
    ///Berikan ke SDK Google sebagai `nonce`; berlaku 10 menit dan sekali pakai.
    pub nonce: ::std::string::String,
    ///Kirim kembali bersama `id_token`.
    pub state: ::std::string::String,
}
///`BatchDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Eq, PartialEq)]
pub struct BatchDto {
    pub hasil: ::std::vec::Vec<HasilItemDto>,
}
///`BatchReq`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct BatchReq {
    ///Read one by one, so that one wrong item does not refuse the others.
    pub items: ::std::vec::Vec<KirimHargaReq>,
    /**Kapan ponsel kembali daring sebelum kiriman ini, menurut jam ponsel. Opsional, hanya untuk mengukur lama
sinkronisasi; nilai yang tidak masuk akal diabaikan dan tidak menggagalkan kiriman.*/
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub online_at: ::std::option::Option<::chrono::DateTime<::chrono::offset::Utc>>,
}
///`CatatanReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct CatatanReq {
    ///Penjelasan untuk validator. Teks biasa.
    pub catatan: CatatanReqCatatan,
}
///Penjelasan untuk validator. Teks biasa.
#[derive(::serde::Serialize, Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[serde(transparent)]
pub struct CatatanReqCatatan(::std::string::String);
impl ::std::ops::Deref for CatatanReqCatatan {
    type Target = ::std::string::String;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl ::std::convert::From<CatatanReqCatatan> for ::std::string::String {
    fn from(value: CatatanReqCatatan) -> Self {
        value.0
    }
}
impl ::std::convert::TryFrom<&str> for CatatanReqCatatan {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &str,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        if value.chars().count() < 1usize {
            return Err("shorter than 1 characters".into());
        }
        if value.chars().count() > 500usize {
            return Err("longer than 500 characters".into());
        }
        Ok(Self(value.to_string()))
    }
}
impl ::std::convert::TryFrom<::std::string::String> for CatatanReqCatatan {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        ::std::convert::TryFrom::try_from(value.as_str())
    }
}
impl ::std::fmt::Display for CatatanReqCatatan {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        self.0.fmt(f)
    }
}
impl ::std::str::FromStr for CatatanReqCatatan {
    type Err = self::error::ConversionError;
    fn from_str(
        value: &str,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        ::std::convert::TryFrom::try_from(value)
    }
}
impl<'de> ::serde::Deserialize<'de> for CatatanReqCatatan {
    fn deserialize<D>(deserializer: D) -> ::std::result::Result<Self, D::Error>
    where
        D: ::serde::Deserializer<'de>,
    {
        ::std::convert::TryFrom::try_from(
                ::std::string::String::deserialize(deserializer)?,
            )
            .map_err(|e: self::error::ConversionError| {
                <D::Error as ::serde::de::Error>::custom(e.to_string())
            })
    }
}
///`CekDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct CekDto {
    pub belum: ::std::vec::Vec<::std::string::String>,
    pub diterima: ::std::vec::Vec<DiterimaDto>,
}
///`CekReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct CekReq {
    pub local_ids: ::std::vec::Vec<::std::string::String>,
}
///`DataVersiDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct DataVersiDto {
    ///Benar bila `X-App-Version` di bawah `min_version`.
    pub force_update: bool,
    ///Bila lebih baru daripada yang terpasang dan `force_update` salah: tawarkan pembaruan, jangan memblokir.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub latest_version: ::std::option::Option<::std::string::String>,
    ///`null`: tidak ada versi yang diblokir.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub min_version: ::std::option::Option<::std::string::String>,
    ///Pesan pengelola, mis. di mana versi baru bisa diambil.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub pesan: ::std::option::Option<::std::string::String>,
    ///Halaman unduh atau toko; `null` selama aplikasi dibagikan langsung. Tombol "Perbarui" disembunyikan bila `null`.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub store_url: ::std::option::Option<::std::string::String>,
}
///`DetailDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct DetailDto {
    pub ada_foto: bool,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub akurasi_m: ::std::option::Option<f64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub alasan_penolakan: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub catatan: ::std::option::Option<::std::string::String>,
    pub dalam_geofence: bool,
    pub dicatat_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    ///Path thumbnail 160 px, dibuka dengan token; `null` bila belum ada foto.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub foto_thumb_url: ::std::option::Option<::std::string::String>,
    ///Path foto ukuran penuh, dibuka dengan token; `null` bila belum ada foto.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub foto_url: ::std::option::Option<::std::string::String>,
    pub harga: i32,
    pub id: ::std::string::String,
    ///Jarak ke titik pasar; `null` tanpa lokasi.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub jarak_m: ::std::option::Option<i64>,
    pub komoditas: RujukanDto,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lat: ::std::option::Option<f64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lng: ::std::option::Option<f64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub local_id: ::std::option::Option<::std::string::String>,
    pub pasar: RujukanDto,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub pembanding: ::std::option::Option<PembandingDto>,
    pub satuan: ::std::string::String,
    pub status: ::std::string::String,
    ///`gps`, `jaringan`, atau `simulasi`.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub sumber_lokasi: ::std::option::Option<::std::string::String>,
    pub tipe: TipeDto,
    pub versi: i32,
}
///`DetailTugasDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct DetailTugasDto {
    pub id: ::std::string::String,
    pub judul: ::std::string::String,
    pub jumlah_selesai: i32,
    ///Kode lama, mis. `TGS-0118`.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kode: ::std::option::Option<::std::string::String>,
    pub pasar: RujukanDto,
    ///Sesuai urutan di tugas.
    pub rincian_komoditas: ::std::vec::Vec<RincianDto>,
    ///`BELUM`, `BERJALAN`, `TERLAMBAT`, atau `SELESAI`.
    pub status: ::std::string::String,
    pub target: i32,
    pub tenggat: ::chrono::DateTime<::chrono::offset::Utc>,
    pub tipe_pencatatan: TipeDto,
}
///`DicabutDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Copy,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct DicabutDto {
    ///Jumlah perangkat yang keluar.
    pub dicabut: u64,
}
///`DilewatiDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct DilewatiDto {
    ///`BELUM_LENGKAP`, `TIDAK_DITEMUKAN`, atau `SUDAH_SELESAI`.
    pub code: ::std::string::String,
    pub id: ::std::string::String,
}
///`DiterimaDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct DiterimaDto {
    pub foto_ada: bool,
    pub harga_id: ::std::string::String,
    pub local_id: ::std::string::String,
    pub status: ::std::string::String,
    pub versi: i32,
}
///`EntriDiubahDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct EntriDiubahDto {
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub catatan: ::std::option::Option<::std::string::String>,
    ///Juga benar bila lokasi tidak dikirim; lihat `jarak_m`.
    pub dalam_geofence: bool,
    pub diterima_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub harga: i32,
    pub id: ::std::string::String,
    ///Jarak ke titik pasar; `null` tanpa lokasi.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub jarak_m: ::std::option::Option<i64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub local_id: ::std::option::Option<::std::string::String>,
    ///`DRAF`, `DIAJUKAN`, `DIVALIDASI`, `DIPUBLIKASI`, `DITOLAK`, atau `KONFLIK`.
    pub status: ::std::string::String,
    pub versi: i32,
}
///`EntriDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct EntriDto {
    ///Juga benar bila lokasi tidak dikirim; lihat `jarak_m`.
    pub dalam_geofence: bool,
    pub diterima_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub id: ::std::string::String,
    ///Jarak ke titik pasar; `null` tanpa lokasi.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub jarak_m: ::std::option::Option<i64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub local_id: ::std::option::Option<::std::string::String>,
    ///`DRAF`, `DIAJUKAN`, `DIVALIDASI`, `DIPUBLIKASI`, `DITOLAK`, atau `KONFLIK`.
    pub status: ::std::string::String,
    pub versi: i32,
}
///`EntriSayaDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct EntriSayaDto {
    pub ada_foto: bool,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub alasan_penolakan: ::std::option::Option<::std::string::String>,
    pub dalam_geofence: bool,
    pub dicatat_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    ///Path thumbnail 160 px, dibuka dengan token; `null` bila belum ada foto.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub foto_thumb_url: ::std::option::Option<::std::string::String>,
    pub harga: i32,
    pub id: ::std::string::String,
    pub komoditas: RujukanDto,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lat: ::std::option::Option<f64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lng: ::std::option::Option<f64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub local_id: ::std::option::Option<::std::string::String>,
    pub pasar: RujukanDto,
    pub status: ::std::string::String,
    pub tipe: TipeDto,
    pub versi: i32,
}
///`FotoDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct FotoDto {
    pub foto_thumb_url: ::std::string::String,
    pub foto_url: ::std::string::String,
    pub mime: ::std::string::String,
    pub ukuran_byte: u64,
}
///`FotoForm`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct FotoForm {
    ///JPEG, PNG, atau WebP; paling besar 5 MB dan 16 megapiksel.
    pub foto: ::std::string::String,
}
///`Galat`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Eq, PartialEq)]
pub struct Galat {
    pub error: IsiGalat,
}
///`GantiSandiReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct GantiSandiReq {
    pub password_baru: ::std::string::String,
    pub password_lama: ::std::string::String,
}
///`GoogleReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct GoogleReq {
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub device: ::std::option::Option<::std::string::String>,
    pub id_token: ::std::string::String,
    pub state: ::std::string::String,
}
///`HasilItemDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Eq, PartialEq)]
pub struct HasilItemDto {
    ///Entri ini sudah diterima sebelumnya.
    pub duplikat: bool,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub error: ::std::option::Option<IsiGalat>,
    ///Terisi bila entri tersimpan, juga untuk 409 `HARGA_KONFLIK`.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub harga_id: ::std::option::Option<::std::string::String>,
    ///Seperti yang dikirim; `null` bila tidak terbaca.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub local_id: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub status: ::std::option::Option<::std::string::String>,
    ///Status yang akan dijawab `POST /v1/lapangan/harga` untuk item ini.
    pub status_http: i32,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub versi: ::std::option::Option<i32>,
}
///`IsiAcuanDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct IsiAcuanDto {
    pub komoditas: ::std::vec::Vec<KomoditasDto>,
    pub median_7_hari: ::std::vec::Vec<MedianDto>,
    pub pasar: ::std::vec::Vec<PasarDto>,
}
///`IsiGalat`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, Eq, PartialEq)]
pub struct IsiGalat {
    ///Kode tetap yang dibaca aplikasi, mis. `HARGA_KONFLIK`.
    pub code: ::std::string::String,
    ///Data tambahan per kode; objek kosong bila tidak ada.
    pub details: ::serde_json::Map<::std::string::String, ::serde_json::Value>,
    ///Penjelasan yang boleh ditampilkan ke pengguna.
    pub message: ::std::string::String,
    pub request_id: ::std::string::String,
}
///`KabupatenDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KabupatenDto {
    pub kode: ::std::string::String,
    pub nama: ::std::string::String,
}
///`KejadianDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KejadianDto {
    ///`MASUK`, `GAGAL`, `KELUAR`, atau `REFRESH`.
    pub jenis: ::std::string::String,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kota: ::std::option::Option<::std::string::String>,
    ///`SANDI` atau `GOOGLE`; `null` bila tidak berlaku atau tidak diketahui.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub metode: ::std::option::Option<::std::string::String>,
    ///`null` bila tidak diketahui, misalnya untuk login gagal.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub perangkat: ::std::option::Option<::std::string::String>,
    pub waktu: ::chrono::DateTime<::chrono::offset::Utc>,
}
///`KeluarReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Default,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KeluarReq {
    ///Bukti sesi bila access token sudah kedaluwarsa.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub refresh_token: ::std::option::Option<::std::string::String>,
}
///`KinerjaDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct KinerjaDto {
    pub diperbarui_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    ///Harga yang dicatat di bulan itu, semua status.
    pub entri_terkirim: i64,
    pub periode: ::std::string::String,
    ///Harga yang divalidasi atau dipublikasi, dari yang sudah diputuskan. Yang belum diperiksa tidak dihitung.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub persen_lolos_validasi: ::std::option::Option<f64>,
    ///Tugas yang selesai paling lambat pada tenggatnya, dari tugas selesai.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub persen_tepat_waktu: ::std::option::Option<f64>,
    ///Tugas selesai dari semua tugas yang tenggatnya di bulan itu.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub persen_tugas_selesai: ::std::option::Option<f64>,
}
///`KirimHargaReq`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct KirimHargaReq {
    ///Benar bila foto akan diunggah menyusul.
    #[serde(
        default,
        deserialize_with = "::json_serde::deserialize_some",
        skip_serializing_if = "::std::option::Option::is_none"
    )]
    pub ada_foto: ::std::option::Option<bool>,
    ///Radius ketidakpastian lokasi. Wajib bila ada koordinat.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub akurasi_m: ::std::option::Option<f64>,
    ///Waktu mencatat, dengan offset. Paling jauh 5 menit di depan jam server.
    pub dicatat_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub harga: ::std::num::NonZeroU64,
    pub komoditas_id: ::std::string::String,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lat: ::std::option::Option<f64>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lng: ::std::option::Option<f64>,
    ///UUID yang dibuat ponsel, sama dengan header `Idempotency-Key`.
    pub local_id: ::std::string::String,
    pub pasar_id: ::std::string::String,
    ///`gps`, `jaringan`, atau `simulasi`. Wajib bila ada koordinat.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub sumber_lokasi: ::std::option::Option<::std::string::String>,
    ///`ECERAN` atau `PRODUSEN`. `GROSIR` belum didukung.
    pub tipe: ::std::string::String,
    ///Tugas milik petugas yang belum selesai dan cocok pasar, tipe, dan komoditasnya. Tanpa ini tugasnya dicari server.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub tugas_id: ::std::option::Option<::std::string::String>,
}
///`KodeCadanganDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KodeCadanganDto {
    ///10 kode sekali pakai. Hanya ditampilkan sekali ini.
    pub backup_codes: ::std::vec::Vec<::std::string::String>,
}
///`KodeEtikDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KodeEtikDto {
    ///Waktu pemanggil menyetujui versi ini; `null` bila belum.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub disetujui_pada: ::std::option::Option<::chrono::DateTime<::chrono::offset::Utc>>,
    pub judul: ::std::string::String,
    pub poin: ::std::vec::Vec<PoinDto>,
    pub versi: ::std::string::String,
}
///`KodeMfaReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KodeMfaReq {
    ///6 digit dari aplikasi autentikator.
    pub code: ::std::string::String,
}
///`KomoditasDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct KomoditasDto {
    pub id: ::std::string::String,
    pub nama: ::std::string::String,
    pub satuan: ::std::string::String,
}
///`error.details` dari `HARGA_KONFLIK`.
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct KonflikDto {
    ///Entri saya, tersimpan berstatus `KONFLIK`.
    pub harga_id: ::std::string::String,
    ///Median harga tervalidasi di pasar itu, atau di kabupatennya bila sampelnya kurang dari 3.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub median_7_hari: ::std::option::Option<i32>,
    pub pembanding: PembandingDto,
    ///(harga saya − pembanding) ÷ pembanding × 100.
    pub selisih_persen: f64,
    pub versi: i32,
}
///`LangkahDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct LangkahDto {
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub alasan: ::std::option::Option<::std::string::String>,
    pub oleh: ::std::string::String,
    pub status: ::std::string::String,
    pub waktu: ::chrono::DateTime<::chrono::offset::Utc>,
}
///`LupaSandiReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct LupaSandiReq {
    pub email: ::std::string::String,
}
///`MasukReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct MasukReq {
    ///Nama HP untuk daftar perangkat, mis. `Galaxy A54`.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub device: ::std::option::Option<::std::string::String>,
    pub email: ::std::string::String,
    pub password: ::std::string::String,
}
///`MedianDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct MedianDto {
    ///`PASAR` atau `KABUPATEN`.
    pub cakupan: ::std::string::String,
    pub komoditas_id: ::std::string::String,
    pub median: i64,
    pub pasar_id: ::std::string::String,
    ///Jumlah harga di balik median, menurut `cakupan`.
    pub sampel: i64,
    pub tipe: TipeDto,
}
///`Meta`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct Meta {
    pub request_id: ::std::string::String,
}
///`MfaAktifDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct MfaAktifDto {
    ///10 kode sekali pakai. Hanya ditampilkan sekali ini.
    pub backup_codes: ::std::vec::Vec<::std::string::String>,
    ///Pengganti token HP ini.
    pub sesi: SesiDto,
}
///Tepat satu dari `code` dan `backup_code`.
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct MfaReq {
    ///Kode cadangan; hanya berlaku sekali.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub backup_code: ::std::option::Option<::std::string::String>,
    ///6 digit dari aplikasi autentikator.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub code: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub device: ::std::option::Option<::std::string::String>,
    pub mfa_token: ::std::string::String,
}
///`PasarDto`
#[derive(::serde::Deserialize, ::serde::Serialize, Clone, PartialEq, PartialOrd)]
pub struct PasarDto {
    pub id: ::std::string::String,
    ///Kode BPS kabupaten atau kota.
    pub kabupaten: ::std::string::String,
    pub lat: f64,
    pub lng: f64,
    pub nama: ::std::string::String,
    pub radius_m: i32,
}
///`PembandingDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct PembandingDto {
    pub dicatat_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub harga: i32,
}
///`PeranDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct PeranDto {
    pub kode: ::std::string::String,
    pub label: ::std::string::String,
}
///`PerangkatPushDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct PerangkatPushDto {
    ///Simpan untuk `DELETE /v1/devices/push-token/{id}`.
    pub id: ::uuid::Uuid,
}
///`PersetujuanDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct PersetujuanDto {
    pub disetujui_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub versi: ::std::string::String,
}
///`Platform`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Copy,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub enum Platform {
    #[serde(rename = "android")]
    Android,
    #[serde(rename = "ios")]
    Ios,
}
impl ::std::convert::TryFrom<&str> for Platform {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &str,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::convert::TryFrom<::std::string::String> for Platform {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        value.parse()
    }
}
impl ::std::fmt::Display for Platform {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match *self {
            Self::Android => f.write_str("android"),
            Self::Ios => f.write_str("ios"),
        }
    }
}
impl ::std::str::FromStr for Platform {
    type Err = self::error::ConversionError;
    fn from_str(
        value: &str,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        match value {
            "android" => Ok(Self::Android),
            "ios" => Ok(Self::Ios),
            _ => Err("invalid value".into()),
        }
    }
}
///`PoinDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct PoinDto {
    pub isi: ::std::string::String,
    ///`null` bila poin itu tidak berjudul.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub judul: ::std::option::Option<::std::string::String>,
}
///`ProfilDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct ProfilDto {
    pub email: ::std::string::String,
    pub id: ::uuid::Uuid,
    ///Izin yang ditegakkan server saat ini.
    pub izin: ::std::vec::Vec<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kabupaten: ::std::option::Option<KabupatenDto>,
    ///`null` selama 2FA tidak aktif.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kode_cadangan_tersisa: ::std::option::Option<i64>,
    ///Versi kode etik yang terakhir disetujui.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kode_etik_versi_disetujui: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub lembaga: ::std::option::Option<::std::string::String>,
    pub mfa_aktif: bool,
    ///Akun ini tidak boleh menonaktifkan 2FA.
    pub mfa_wajib: bool,
    pub nama: ::std::string::String,
    pub peran: PeranDto,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub telepon: ::std::option::Option<::std::string::String>,
    pub wajib_ganti_password: bool,
    pub wajib_setup_mfa: bool,
}
///`RahasiaMfaDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct RahasiaMfaDto {
    ///Membuka aplikasi autentikator di HP yang sama.
    pub otpauth_url: ::std::string::String,
    pub qr_svg: ::std::string::String,
    ///Base32, untuk diketik bila QR tidak bisa dipindai.
    pub secret: ::std::string::String,
}
///`RefreshReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct RefreshReq {
    pub refresh_token: ::std::string::String,
}
///`ResetSandiReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct ResetSandiReq {
    pub password: ::std::string::String,
    ///Isi `token` pada tautan email.
    pub token: ::std::string::String,
}
///`RincianDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct RincianDto {
    ///Entri terbaru komoditas ini di tugas ini.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub harga_id: ::std::option::Option<::std::string::String>,
    pub komoditas_id: ::std::string::String,
    pub nama: ::std::string::String,
    pub satuan: ::std::string::String,
    ///`DITOLAK` berarti perlu dicatat ulang; `KONFLIK` berarti perlu dicek.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub status_harga: ::std::option::Option<::std::string::String>,
    ///Benar bila sudah ada harga untuk tugas ini, apa pun statusnya.
    pub terisi: bool,
}
///`RujukanDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct RujukanDto {
    pub id: ::std::string::String,
    pub nama: ::std::string::String,
}
///`SandiReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SandiReq {
    pub password: ::std::string::String,
}
///`SelesaiDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SelesaiDto {
    pub dilewati: ::std::vec::Vec<DilewatiDto>,
    pub diperbarui: ::std::vec::Vec<::std::string::String>,
}
///`SelesaikanReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SelesaikanReq {
    ///Selalu `SELESAI`.
    pub status: ::std::string::String,
    pub tugas_ids: ::std::vec::Vec<::std::string::String>,
}
/**Dua bentuk: sesi (`access_token` dan `refresh_token` ada), atau `mfa_required: true` dengan `mfa_token` dan tanpa
token sesi.*/
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SesiDto {
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub access_token: ::std::option::Option<::std::string::String>,
    ///Umur `access_token`, atau `mfa_token` saat 2FA diperlukan, dalam detik.
    pub expires_in: i64,
    pub mfa_required: bool,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub mfa_token: ::std::option::Option<::std::string::String>,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub refresh_token: ::std::option::Option<::std::string::String>,
    ///Benar: rute selain `change-password` dijawab 403 `WAJIB_GANTI_PASSWORD`.
    pub wajib_ganti_password: bool,
    ///Benar: rute selain `mfa/setup` dan `mfa/verify` dijawab 403 `WAJIB_SETUP_MFA`.
    pub wajib_setup_mfa: bool,
}
///`SesiPerangkatDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SesiPerangkatDto {
    ///Nama peramban, atau `Garda Lapangan` untuk aplikasi ini.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub browser_app: ::std::option::Option<::std::string::String>,
    pub id: ::uuid::Uuid,
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub ip_mask: ::std::option::Option<::std::string::String>,
    ///`WEB` atau `MOBILE`.
    pub klien: ::std::string::String,
    ///`null` bila lokasi tidak diketahui.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kota: ::std::option::Option<::std::string::String>,
    ///Kota ini belum pernah dipakai masuk dalam 90 hari sebelumnya.
    pub lokasi_baru: bool,
    ///`null` bila tidak dikenal.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub os: ::std::option::Option<::std::string::String>,
    pub perangkat: ::std::string::String,
    pub saat_ini: bool,
    pub terakhir_aktif: ::chrono::DateTime<::chrono::offset::Utc>,
    ///Hanya untuk aplikasi.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub versi_app: ::std::option::Option<::std::string::String>,
}
///`SetujuReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SetujuReq {
    ///Versi yang dibaca petugas.
    pub versi: ::std::string::String,
}
///`SsoDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Copy,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct SsoDto {
    ///Benar bila tombol Google boleh ditampilkan.
    pub google: bool,
}
///Harga yang dibayar pembeli (`ECERAN`) atau diterima produsen.
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Default,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
#[serde(transparent)]
pub struct TipeDto(pub ::std::string::String);
impl ::std::ops::Deref for TipeDto {
    type Target = ::std::string::String;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl ::std::convert::From<TipeDto> for ::std::string::String {
    fn from(value: TipeDto) -> Self {
        value.0
    }
}
impl ::std::convert::From<::std::string::String> for TipeDto {
    fn from(value: ::std::string::String) -> Self {
        Self(value)
    }
}
impl ::std::fmt::Display for TipeDto {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        self.0.fmt(f)
    }
}
impl ::std::str::FromStr for TipeDto {
    type Err = ::std::convert::Infallible;
    fn from_str(value: &str) -> ::std::result::Result<Self, Self::Err> {
        Ok(Self(value.to_string()))
    }
}
///`TokenDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct TokenDto {
    pub access_token: ::std::string::String,
    pub expires_in: i64,
    ///Tidak ada bila refresh lain yang bersamaan sudah menerima penggantinya; tetap pakai yang terbaru di penyimpanan.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub refresh_token: ::std::option::Option<::std::string::String>,
    pub wajib_ganti_password: bool,
    pub wajib_setup_mfa: bool,
}
///`TokenPushReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct TokenPushReq {
    ///Sama dengan header `X-Device-Id`.
    pub device_id: ::uuid::Uuid,
    pub platform: ::std::string::String,
    ///Token dari Firebase Messaging, juga di iOS.
    pub token: ::std::string::String,
    ///`TUGAS_BARU`, `TUGAS_TENGGAT`, `HARGA_DITOLAK`, `HARGA_KONFLIK`, `KODE_ETIK_BARU`; kosong berarti semua.
    #[serde(default, skip_serializing_if = "::std::vec::Vec::is_empty")]
    pub topik: ::std::vec::Vec<::std::string::String>,
}
///`TugasDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct TugasDto {
    pub id: ::std::string::String,
    pub judul: ::std::string::String,
    pub jumlah_selesai: i32,
    ///Kode lama, mis. `TGS-0118`.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub kode: ::std::option::Option<::std::string::String>,
    pub pasar: RujukanDto,
    ///`BELUM`, `BERJALAN`, `TERLAMBAT`, atau `SELESAI`.
    pub status: ::std::string::String,
    pub target: i32,
    pub tenggat: ::chrono::DateTime<::chrono::offset::Utc>,
    pub tipe_pencatatan: TipeDto,
}
///`UbahHargaReq`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct UbahHargaReq {
    ///Terlihat oleh validator. Teks biasa.
    pub alasan: UbahHargaReqAlasan,
    pub harga: ::std::num::NonZeroU64,
}
///Terlihat oleh validator. Teks biasa.
#[derive(::serde::Serialize, Clone, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[serde(transparent)]
pub struct UbahHargaReqAlasan(::std::string::String);
impl ::std::ops::Deref for UbahHargaReqAlasan {
    type Target = ::std::string::String;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl ::std::convert::From<UbahHargaReqAlasan> for ::std::string::String {
    fn from(value: UbahHargaReqAlasan) -> Self {
        value.0
    }
}
impl ::std::convert::TryFrom<&str> for UbahHargaReqAlasan {
    type Error = self::error::ConversionError;
    fn try_from(
        value: &str,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        if value.chars().count() < 3usize {
            return Err("shorter than 3 characters".into());
        }
        if value.chars().count() > 500usize {
            return Err("longer than 500 characters".into());
        }
        Ok(Self(value.to_string()))
    }
}
impl ::std::convert::TryFrom<::std::string::String> for UbahHargaReqAlasan {
    type Error = self::error::ConversionError;
    fn try_from(
        value: ::std::string::String,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        ::std::convert::TryFrom::try_from(value.as_str())
    }
}
impl ::std::fmt::Display for UbahHargaReqAlasan {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        self.0.fmt(f)
    }
}
impl ::std::str::FromStr for UbahHargaReqAlasan {
    type Err = self::error::ConversionError;
    fn from_str(
        value: &str,
    ) -> ::std::result::Result<Self, self::error::ConversionError> {
        ::std::convert::TryFrom::try_from(value)
    }
}
impl<'de> ::serde::Deserialize<'de> for UbahHargaReqAlasan {
    fn deserialize<D>(deserializer: D) -> ::std::result::Result<Self, D::Error>
    where
        D: ::serde::Deserializer<'de>,
    {
        ::std::convert::TryFrom::try_from(
                ::std::string::String::deserialize(deserializer)?,
            )
            .map_err(|e: self::error::ConversionError| {
                <D::Error as ::serde::de::Error>::custom(e.to_string())
            })
    }
}
///Field yang tidak dikirim tidak berubah. Field lain, seperti `email` atau `peran`, ditolak 400.
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Default,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
#[serde(deny_unknown_fields)]
pub struct UbahProfilReq {
    ///3 sampai 100 karakter.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub nama: ::std::option::Option<::std::string::String>,
    ///Nomor Indonesia, diawali `+62`, `62`, atau `0`. Teks kosong menghapus nomor.
    #[serde(skip_serializing_if = "::std::option::Option::is_none")]
    pub telepon: ::std::option::Option<::std::string::String>,
}
///`VersiDto`
#[derive(
    ::serde::Deserialize,
    ::serde::Serialize,
    Clone,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd
)]
pub struct VersiDto {
    ///`INPUT`, `UBAH`, `AJUKAN`, `KEMBALIKAN`, `VALIDASI`, `PUBLIKASI`, `TOLAK`, atau `MIGRASI`.
    pub aksi: ::std::string::String,
    pub diubah_pada: ::chrono::DateTime<::chrono::offset::Utc>,
    pub harga: i32,
    pub status: ::std::string::String,
    pub versi: i32,
}
/// Error types.
pub mod error {
    /// Error from a `TryFrom` or `FromStr` implementation.
    pub struct ConversionError(::std::borrow::Cow<'static, str>);
    impl ::std::error::Error for ConversionError {}
    impl ::std::fmt::Display for ConversionError {
        fn fmt(
            &self,
            f: &mut ::std::fmt::Formatter<'_>,
        ) -> Result<(), ::std::fmt::Error> {
            ::std::fmt::Display::fmt(&self.0, f)
        }
    }
    impl ::std::fmt::Debug for ConversionError {
        fn fmt(
            &self,
            f: &mut ::std::fmt::Formatter<'_>,
        ) -> Result<(), ::std::fmt::Error> {
            ::std::fmt::Debug::fmt(&self.0, f)
        }
    }
    impl From<&'static str> for ConversionError {
        fn from(value: &'static str) -> Self {
            Self(value.into())
        }
    }
    impl From<String> for ConversionError {
        fn from(value: String) -> Self {
            Self(value.into())
        }
    }
}

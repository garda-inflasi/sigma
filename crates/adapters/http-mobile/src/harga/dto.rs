use chrono::{DateTime, Utc};
use harga::application::ports::inbound::{EntriDiubah, EntriTersimpan};
use harga::application::ports::outbound::EntriSaya;
use harga::domain::kiriman::{KirimanMentah, TipeHarga};
use harga::domain::status::{EntriId, StatusEntri};
use http_core::{ApiError, ProblemCode};
use kernel::{validate_code, validate_komoditas_kode};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::errors::wajib;

/// Harga yang dibayar pembeli (`ECERAN`) atau diterima produsen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum TipeDto {
    Eceran,
    Produsen,
}

impl From<TipeHarga> for TipeDto {
    fn from(t: TipeHarga) -> Self {
        match t {
            TipeHarga::Konsumen => Self::Eceran,
            TipeHarga::Produsen => Self::Produsen,
        }
    }
}

impl TipeDto {
    /// From the name in the database.
    pub(crate) fn dari_nama(nama: &str) -> Result<Self, ApiError> {
        TipeHarga::parse(nama)
            .map(Self::from)
            .map_err(|e| ApiError::new(ProblemCode::InternalError, e.to_string()))
    }
}

fn tipe(teks: &str) -> Result<TipeHarga, ApiError> {
    match teks {
        "ECERAN" => Ok(TipeHarga::Konsumen),
        "PRODUSEN" => Ok(TipeHarga::Produsen),
        "GROSIR" => Err(
            ApiError::new(ProblemCode::BusinessRule, "harga grosir belum bisa dicatat")
                .dengan_kode("TIPE_BELUM_DIDUKUNG"),
        ),
        _ => Err(wajib("tipe", "tipe harus ECERAN atau PRODUSEN")),
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct KirimHargaReq {
    /// UUID yang dibuat ponsel, sama dengan header `Idempotency-Key`.
    #[schema(example = "0190a5b2-7c1e-7000-8000-000000000002")]
    pub local_id: String,
    /// Tugas milik petugas yang belum selesai dan cocok pasar, tipe, dan komoditasnya. Tanpa ini tugasnya dicari server.
    pub tugas_id: Option<String>,
    pub pasar_id: String,
    pub komoditas_id: String,
    /// `ECERAN` atau `PRODUSEN`. `GROSIR` belum didukung.
    #[schema(example = "ECERAN")]
    pub tipe: String,
    #[schema(minimum = 1, maximum = 100_000_000, example = 62500)]
    pub harga: i64,
    /// Waktu mencatat, dengan offset. Paling jauh 5 menit di depan jam server.
    pub dicatat_pada: DateTime<Utc>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    /// Radius ketidakpastian lokasi. Wajib bila ada koordinat.
    pub akurasi_m: Option<f64>,
    /// `gps`, `jaringan`, atau `simulasi`. Wajib bila ada koordinat.
    pub sumber_lokasi: Option<String>,
    /// Benar bila foto akan diunggah menyusul.
    #[serde(default)]
    pub ada_foto: bool,
}

impl KirimHargaReq {
    pub(crate) fn mentah(self) -> Result<KirimanMentah, ApiError> {
        if self.lat.is_some() && self.akurasi_m.is_none() {
            return Err(wajib("akurasi_m", "akurasi_m wajib bila ada koordinat"));
        }
        let sumber_lokasi = match self.sumber_lokasi.as_deref() {
            None if self.lat.is_some() => {
                return Err(wajib("sumber_lokasi", "sumber_lokasi wajib bila ada koordinat"));
            }
            None => None,
            Some("gps") => Some("GPS".to_owned()),
            Some("jaringan") => Some("JARINGAN".to_owned()),
            Some("simulasi") => Some("SIMULASI".to_owned()),
            Some(_) => {
                return Err(wajib(
                    "sumber_lokasi",
                    "sumber_lokasi harus gps, jaringan, atau simulasi",
                ));
            }
        };
        Ok(KirimanMentah {
            komoditas_kode: validate_komoditas_kode(&self.komoditas_id)
                .map_err(|_| wajib("komoditas_id", "komoditas_id tidak valid"))?,
            pasar_id: validate_code("pasar_id", &self.pasar_id, 1, 64)
                .map_err(|_| wajib("pasar_id", "pasar_id tidak valid"))?,
            tipe: tipe(&self.tipe)?.nama().to_owned(),
            harga: self.harga,
            dicatat_pada: Some(self.dicatat_pada),
            lat: self.lat,
            lng: self.lng,
            akurasi_m: self.akurasi_m,
            sumber_lokasi,
            foto_menyusul: self.ada_foto,
            ..KirimanMentah::default()
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EntriDto {
    #[schema(value_type = String, example = "8812")]
    pub id: EntriId,
    pub local_id: Option<String>,
    /// `DRAF`, `DIAJUKAN`, `DIVALIDASI`, `DIPUBLIKASI`, `DITOLAK`, atau `KONFLIK`.
    #[schema(example = "DIAJUKAN")]
    pub status: &'static str,
    pub versi: i32,
    /// Juga benar bila lokasi tidak dikirim; lihat `jarak_m`.
    pub dalam_geofence: bool,
    /// Jarak ke titik pasar; `null` tanpa lokasi.
    pub jarak_m: Option<i64>,
    pub diterima_pada: DateTime<Utc>,
}

impl From<EntriTersimpan> for EntriDto {
    fn from(e: EntriTersimpan) -> Self {
        Self {
            id: e.id,
            local_id: e.kunci,
            status: e.status.nama(),
            versi: e.versi,
            dalam_geofence: e.dalam_geofence,
            jarak_m: e.jarak_m,
            diterima_pada: e.diterima_pada,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UbahHargaReq {
    #[schema(minimum = 1, maximum = 100_000_000, example = 61000)]
    pub harga: i64,
    /// Terlihat oleh validator. Teks biasa.
    #[schema(min_length = 3, max_length = 500)]
    pub alasan: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CatatanReq {
    /// Penjelasan untuk validator. Teks biasa.
    #[schema(min_length = 1, max_length = 500)]
    pub catatan: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EntriDiubahDto {
    #[serde(flatten)]
    pub entri: EntriDto,
    pub harga: i32,
    pub catatan: Option<String>,
}

impl From<EntriDiubah> for EntriDiubahDto {
    fn from(e: EntriDiubah) -> Self {
        Self {
            entri: e.entri.into(),
            harga: e.harga,
            catatan: e.catatan,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PembandingDto {
    pub harga: i32,
    pub dicatat_pada: DateTime<Utc>,
}

/// `error.details` dari `HARGA_KONFLIK`.
#[derive(Debug, Serialize, ToSchema)]
pub struct KonflikDto {
    /// Entri saya, tersimpan berstatus `KONFLIK`.
    #[schema(value_type = String, example = "8812")]
    pub harga_id: EntriId,
    pub versi: i32,
    pub pembanding: PembandingDto,
    /// Median harga tervalidasi di pasar itu, atau di kabupatennya bila sampelnya kurang dari 3.
    pub median_7_hari: Option<i32>,
    /// (harga saya − pembanding) ÷ pembanding × 100.
    pub selisih_persen: f64,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SayaQuery {
    /// `next_cursor` dari halaman sebelumnya.
    pub cursor: Option<String>,
    /// 1 sampai 100, bawaan 20.
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<i64>,
    /// `DRAF`, `DIAJUKAN`, `DIVALIDASI`, `DIPUBLIKASI`, `DITOLAK`, atau `KONFLIK`.
    pub status: Option<String>,
    /// Hari pencatatan (WIB), `YYYY-MM-DD`.
    pub tanggal: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RujukanDto {
    pub id: String,
    pub nama: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EntriSayaDto {
    #[schema(value_type = String, example = "8812")]
    pub id: EntriId,
    pub local_id: Option<String>,
    pub komoditas: RujukanDto,
    pub pasar: RujukanDto,
    pub tipe: TipeDto,
    pub harga: i32,
    pub status: &'static str,
    pub versi: i32,
    pub dicatat_pada: DateTime<Utc>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub dalam_geofence: bool,
    pub ada_foto: bool,
    /// Path thumbnail 160 px, dibuka dengan token; `null` bila belum ada foto.
    pub foto_thumb_url: Option<String>,
    pub alasan_penolakan: Option<String>,
}

impl From<EntriSaya> for EntriSayaDto {
    fn from(e: EntriSaya) -> Self {
        Self {
            id: e.id,
            local_id: e.kunci,
            komoditas: RujukanDto {
                id: e.komoditas_kode,
                nama: e.komoditas_nama,
            },
            pasar: RujukanDto {
                id: e.pasar_id,
                nama: e.pasar_nama,
            },
            tipe: e.tipe.into(),
            harga: e.harga,
            status: StatusEntri::nama(e.status),
            versi: e.versi,
            dicatat_pada: e.dicatat_pada,
            lat: e.lat,
            lng: e.lng,
            dalam_geofence: e.dalam_geofence,
            ada_foto: e.ada_foto,
            foto_thumb_url: e.ada_foto.then(|| crate::foto::url_thumb(e.id)),
            alasan_penolakan: e.alasan_penolakan,
        }
    }
}

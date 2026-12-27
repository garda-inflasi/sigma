use chrono::{DateTime, Utc};
use geoip::device_parts;
use http_api::nama_perangkat;
use identity::application::ports::inbound::SesiSaya;
use identity::domain::aktivitas::{Aktivitas, Kejadian, PerangkatSesi};
use kernel::mask_ip_partial;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

const NAMA_APLIKASI: &str = "Garda Lapangan";

#[derive(Debug, Serialize, ToSchema)]
pub struct SesiPerangkatDto {
    pub id: Uuid,
    #[schema(example = "Galaxy A54")]
    pub perangkat: String,
    /// `null` bila tidak dikenal.
    #[schema(example = "Android")]
    pub os: Option<String>,
    /// Nama peramban, atau `Garda Lapangan` untuk aplikasi ini.
    pub browser_app: Option<String>,
    /// Hanya untuk aplikasi.
    pub versi_app: Option<String>,
    /// `WEB` atau `MOBILE`.
    pub klien: String,
    /// `null` bila lokasi tidak diketahui.
    pub kota: Option<String>,
    #[schema(example = "36.80.x.x")]
    pub ip_mask: Option<String>,
    pub terakhir_aktif: DateTime<Utc>,
    pub saat_ini: bool,
    /// Kota ini belum pernah dipakai masuk dalam 90 hari sebelumnya.
    pub lokasi_baru: bool,
}

/// Operating system and application of a device.
fn os_dan_aplikasi(p: &PerangkatSesi) -> (Option<String>, Option<String>) {
    let teks = |v: Option<&str>| v.map(ToOwned::to_owned);
    match p.platform.as_deref() {
        Some("android") => (teks(Some("Android")), teks(Some(NAMA_APLIKASI))),
        Some("ios") => (teks(Some("iOS")), teks(Some(NAMA_APLIKASI))),
        _ => {
            let (peramban, os) = device_parts(p.user_agent.as_deref().unwrap_or_default());
            (teks(os), teks(peramban))
        }
    }
}

impl From<SesiSaya> for SesiPerangkatDto {
    fn from(SesiSaya { sesi: s, is_saat_ini }: SesiSaya) -> Self {
        let (os, browser_app) = os_dan_aplikasi(&s.perangkat);
        Self {
            id: s.id,
            perangkat: nama_perangkat(&s.perangkat),
            os,
            browser_app,
            versi_app: s.perangkat.versi_app,
            klien: s.klien.kode().into(),
            kota: s.perangkat.kota,
            ip_mask: s.ip.as_deref().map(mask_ip_partial),
            terakhir_aktif: s.terakhir_dipakai,
            saat_ini: is_saat_ini,
            lokasi_baru: s.is_lokasi_baru,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DicabutDto {
    /// Jumlah perangkat yang keluar.
    pub dicabut: usize,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HalamanQuery {
    /// `next_cursor` dari halaman sebelumnya.
    pub cursor: Option<String>,
    /// 1 sampai 100, bawaan 20.
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KejadianDto {
    pub waktu: DateTime<Utc>,
    /// `MASUK`, `GAGAL`, `KELUAR`, atau `REFRESH`.
    pub jenis: String,
    /// `SANDI` atau `GOOGLE`; `null` bila tidak berlaku atau tidak diketahui.
    pub metode: Option<String>,
    /// `null` bila tidak diketahui, misalnya untuk login gagal.
    pub perangkat: Option<String>,
    pub kota: Option<String>,
}

impl From<Kejadian> for KejadianDto {
    fn from(k: Kejadian) -> Self {
        let p = &k.perangkat;
        let is_dikenal = p.nama.is_some() || p.platform.is_some() || p.user_agent.is_some();
        Self {
            waktu: k.waktu,
            jenis: k.jenis.nama().into(),
            metode: k.metode,
            perangkat: is_dikenal.then(|| nama_perangkat(p)),
            kota: k.perangkat.kota,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AktivitasDto {
    pub waktu: DateTime<Utc>,
    #[schema(example = "UPDATE_PROFIL")]
    pub aksi: String,
    /// Kalimat siap tampil.
    #[schema(example = "Memperbarui profil")]
    pub ringkasan: String,
}

impl From<Aktivitas> for AktivitasDto {
    fn from(a: Aktivitas) -> Self {
        Self {
            waktu: a.waktu,
            ringkasan: a.ringkasan(),
            aksi: a.aksi,
        }
    }
}

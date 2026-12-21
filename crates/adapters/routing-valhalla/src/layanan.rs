//! Trip service: decides between road only and road + ferry, avoids closed roads, and says where every number
//! comes from.

use serde::Serialize;
use spasial::feri::{Langkah, Pelabuhan, Penyeberangan, Pulau, RincianWaktu, Simpul, cari_perjalanan};
use spasial::geometri::Titik;
use spasial::optimasi::Jalur;
use spasial::rute::{
    GangguanAktif, GeoGaris, HasilAlihan, HasilDarat, OpsiRute, RisikoFoodLoss, StatusAlternatif, SumberRute, bulat1,
    estimasi_garis, perlu_alihan, susun_darat, susun_estimasi,
};
use spasial::{Koordinat, haversine_km};

use crate::klien::{GalatMesin, Lingkaran, Matriks, Profil, ValhallaAdapter};

/// A port next to the starting point needs no road leg (kilometre).
const DARAT_DIABAIKAN_KM: f64 = 0.05;
/// Nearest facilities: how many go to the engine, and how many are shown.
const KANDIDAT_TERDEKAT: usize = 8;
const TERDEKAT_TAMPIL: usize = 3;

#[derive(Debug, Clone, Copy)]
pub struct JaringanLaut<'a> {
    pub pelabuhan: &'a [Pelabuhan],
    pub lintas: &'a [Penyeberangan],
}

#[derive(Debug, Clone, PartialEq)]
pub struct TitikBernama {
    pub nama: String,
    pub titik: Koordinat,
}

#[derive(Debug, Clone, Copy)]
pub struct PermintaanRute<'a> {
    pub asal: &'a TitikBernama,
    pub tujuan: &'a TitikBernama,
    pub profil: Profil,
    /// Straight-line factor, only used for estimates.
    pub faktor: f64,
    pub gangguan: &'a [GangguanAktif],
    pub laut: JaringanLaut<'a>,
    /// Other open roads to offer next to the fastest one.
    pub alternatif: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Moda {
    Darat,
    Laut,
    Multimoda,
}

/// What the routing engine did for this answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusMesin {
    Terhubung,
    /// `VALHALLA_URL` is not set.
    TidakAktif,
    TidakMerespons,
    /// The engine works, but the OSM road network does not connect the points.
    TanpaRute,
}

impl StatusMesin {
    pub fn keterangan(self) -> &'static str {
        match self {
            Self::Terhubung => "Jarak dan waktu dari jaringan jalan OpenStreetMap (Valhalla).",
            Self::TidakAktif => "Mesin rute belum diaktifkan. Garis lurus dan angkanya hanya estimasi, bukan jalan sebenarnya; gangguan jalan tidak dapat diperiksa.",
            Self::TidakMerespons => "Mesin rute tidak merespons. Garis lurus dan angkanya hanya estimasi, bukan jalan sebenarnya; gangguan jalan tidak dapat diperiksa.",
            Self::TanpaRute => "Titik ini tidak tersambung di jaringan jalan OpenStreetMap. Garis lurus dan angkanya hanya estimasi.",
        }
    }
}

impl From<GalatMesin> for StatusMesin {
    fn from(g: GalatMesin) -> Self {
        match g {
            GalatMesin::TidakAktif => Self::TidakAktif,
            GalatMesin::TidakMerespons => Self::TidakMerespons,
            GalatMesin::TanpaRute => Self::TanpaRute,
        }
    }
}

/// Facts of a sea leg that the reader needs to judge it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InfoLaut {
    pub kode: String,
    pub nama_kapal: String,
    pub jenis_kapal: String,
    pub waktu_tunggu_menit: i64,
    pub waktu_bongkar_muat_menit: i64,
    pub frekuensi_harian: f64,
    /// Average hours between two departures. Not part of the trip time.
    pub jeda_jadwal_jam: f64,
    pub kolom_estimasi: Vec<String>,
    pub sumber: String,
    pub keterangan: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Segmen {
    pub urutan: usize,
    pub moda: Moda,
    pub dari: String,
    pub ke: String,
    pub jarak_km: f64,
    /// Driving or sailing only; waiting and loading are in `penyeberangan`.
    pub durasi_menit: i64,
    /// `VALHALLA_OSM`, `ESTIMASI_HAVERSINE` or `DATA_PENYEBERANGAN`.
    pub sumber: &'static str,
    pub ringkasan: String,
    /// The road follows a detour around a closure.
    pub dialihkan: bool,
    /// The road is closed and no detour is known.
    pub terblokir: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub penyeberangan: Option<InfoLaut>,
    pub geometry: GeoGaris,
}

/// The answer of `GET /v1/spasial/jarak` for a pair of points.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HasilPerjalanan {
    pub moda: Moda,
    pub sumber_rute: SumberRute,
    pub status_mesin: StatusMesin,
    pub keterangan_sumber: String,
    pub jarak_jalan_km: Option<f64>,
    pub jam_tempuh: Option<f64>,
    pub estimasi_menit_tempuh: Option<i64>,
    pub menit_tempuh: Option<i64>,
    pub risiko_food_loss: Option<RisikoFoodLoss>,
    pub jalur_utama_diblokir: bool,
    /// Usable routes, best first; empty when the main road is closed and no detour is known.
    pub rute: Vec<OpsiRute>,
    /// The fastest route with every road open.
    pub rute_utama: Option<OpsiRute>,
    pub rute_terdampak: Option<OpsiRute>,
    /// The detour, or the best other road when nothing is closed.
    pub rute_alternatif: Option<OpsiRute>,
    pub status_alternatif: StatusAlternatif,
    pub pesan_alternatif: Option<String>,
    pub alasan_dampak: Option<String>,
    /// Detour minus the main route.
    pub delta_km: Option<f64>,
    pub delta_menit: Option<i64>,
    pub gangguan_terkait: Vec<GangguanAktif>,
    pub segmen: Vec<Segmen>,
    pub rincian_waktu: RincianWaktu,
}

/// Distances between every pair of regions for the optimiser.
#[derive(Debug, Clone)]
pub struct HasilWilayah {
    pub status_mesin: StatusMesin,
    kode: Vec<String>,
    isi: Vec<Option<(Jalur, SumberRute, bool)>>,
}

impl HasilWilayah {
    fn sel(&self, asal: &str, tujuan: &str) -> Option<(Jalur, SumberRute, bool)> {
        let i = self.kode.iter().position(|k| k == asal)?;
        let j = self.kode.iter().position(|k| k == tujuan)?;
        self.isi[i * self.kode.len() + j]
    }

    pub fn jalur(&self, asal: &str, tujuan: &str) -> Option<Jalur> {
        self.sel(asal, tujuan).map(|s| s.0)
    }

    pub fn sumber(&self, asal: &str, tujuan: &str) -> SumberRute {
        self.sel(asal, tujuan).map_or(SumberRute::Estimasi, |s| s.1)
    }

    pub fn lewat_laut(&self, asal: &str, tujuan: &str) -> bool {
        self.sel(asal, tujuan).is_some_and(|s| s.2)
    }
}

/// Road minutes and kilometres between the places of one request.
struct TabelDarat {
    titik: Vec<Koordinat>,
    isi: Vec<Option<(f64, f64, SumberRute)>>,
    status: StatusMesin,
}

impl TabelDarat {
    fn sel(&self, i: usize, j: usize) -> Option<(f64, f64, SumberRute)> {
        self.isi[i * self.titik.len() + j]
    }
}

fn lingkaran_tutup(gangguan: &[GangguanAktif]) -> Vec<Lingkaran> {
    gangguan.iter().filter(|g| g.menutup_total()).map(|g| (g.lat, g.lng, g.radius_m)).collect()
}

impl ValhallaAdapter {
    /// Best trip between two points: road, or road + ferry when they lie on different islands.
    pub async fn hitung(&self, p: &PermintaanRute<'_>) -> HasilPerjalanan {
        let (pulau_a, pulau_b) = (Pulau::dari_titik(p.asal.titik), Pulau::dari_titik(p.tujuan.titik));
        if pulau_a == pulau_b {
            let (darat, status) = self.darat(p.asal.titik, p.tujuan.titik, p).await;
            return rakit_darat(p, darat, status);
        }
        let biasa = self.multimoda(p, &[]).await;
        let tutup = lingkaran_tutup(p.gangguan);
        match biasa {
            Some(b) if b.buntu() && !tutup.is_empty() => {
                // A closed road without a detour: perhaps another port still works.
                let lain = self.multimoda(p, &tutup).await.filter(|l| !l.buntu());
                b.menjadi_hasil(lain)
            }
            Some(b) => b.menjadi_hasil(None),
            None => tanpa_lintas(pulau_a, pulau_b),
        }
    }

    async fn darat(&self, a: Koordinat, b: Koordinat, p: &PermintaanRute<'_>) -> (HasilDarat, StatusMesin) {
        let utama = match self.rute(a, b, p.profil, &[], p.alternatif).await {
            Ok(r) => r,
            Err(g) => return (susun_estimasi(a, b, p.faktor), g.into()),
        };
        let alihan = match utama.first() {
            Some(r) if perlu_alihan(r, p.gangguan) => {
                match self.rute(a, b, p.profil, &lingkaran_tutup(p.gangguan), p.alternatif).await {
                    Ok(r) => HasilAlihan::Ditemukan(r.to_vec()),
                    Err(GalatMesin::TanpaRute) => HasilAlihan::TidakAda,
                    Err(_) => HasilAlihan::Gagal,
                }
            }
            _ => HasilAlihan::TidakDiminta,
        };
        match susun_darat(&utama, &alihan, p.gangguan) {
            Some(h) => (h, StatusMesin::Terhubung),
            None => (susun_estimasi(a, b, p.faktor), StatusMesin::TanpaRute),
        }
    }

    /// Road table between places. The engine is asked once per island, because no road crosses the sea.
    async fn tabel_darat(&self, titik: Vec<Koordinat>, profil: Profil, faktor: f64, hindari: &[Lingkaran]) -> TabelDarat {
        let n = titik.len();
        let pulau: Vec<Pulau> = titik.iter().map(|t| Pulau::dari_titik(*t)).collect();
        let mut isi = vec![None; n * n];
        let mut status = StatusMesin::Terhubung;
        let mut selesai: Vec<Pulau> = Vec::new();
        for ini in &pulau {
            if selesai.contains(ini) {
                continue;
            }
            selesai.push(*ini);
            let anggota: Vec<usize> = (0..n).filter(|&i| pulau[i] == *ini).collect();
            if anggota.len() < 2 {
                continue;
            }
            let k: Vec<Koordinat> = anggota.iter().map(|&i| titik[i]).collect();
            // After one silence the other islands are not asked again: the page must stay fast.
            let jawaban = match status {
                StatusMesin::Terhubung | StatusMesin::TanpaRute => self.matriks(&k, &k, profil, hindari).await,
                StatusMesin::TidakAktif => Err(GalatMesin::TidakAktif),
                StatusMesin::TidakMerespons => Err(GalatMesin::TidakMerespons),
            };
            let matriks: Option<std::sync::Arc<Matriks>> = match jawaban {
                Ok(m) => Some(m),
                Err(g) => {
                    status = g.into();
                    None
                }
            };
            for (x, &i) in anggota.iter().enumerate() {
                for (y, &j) in anggota.iter().enumerate() {
                    isi[i * n + j] = match &matriks {
                        Some(m) => m[x][y].map(|(km, menit)| (km, menit, SumberRute::Valhalla)),
                        None => {
                            let g = estimasi_garis(titik[i], titik[j], faktor);
                            Some((g.km, g.menit, SumberRute::Estimasi))
                        }
                    };
                }
            }
        }
        TabelDarat { titik, isi, status }
    }

    /// Road + ferry. `hindari` moves the choice of ports away from closed roads.
    async fn multimoda(&self, p: &PermintaanRute<'_>, hindari: &[Lingkaran]) -> Option<Rakitan> {
        let mut titik = vec![p.asal.titik, p.tujuan.titik];
        titik.extend(p.laut.pelabuhan.iter().map(Pelabuhan::titik));
        let tabel = self.tabel_darat(titik, p.profil, p.faktor, hindari).await;
        let langkah = cari_perjalanan(p.laut.pelabuhan, p.laut.lintas, |a, b| {
            tabel.sel(indeks(a), indeks(b)).map(|s| s.1)
        })?;
        let nama = |s: Simpul| match s {
            Simpul::Asal => p.asal.nama.clone(),
            Simpul::Tujuan => p.tujuan.nama.clone(),
            Simpul::Pelabuhan(i) => p.laut.pelabuhan[i].nama.clone(),
        };

        let mut r = Rakitan::baru();
        for l in langkah {
            match l {
                Langkah::Laut { lintas, terbalik } => r.tambah_laut(&p.laut, &p.laut.lintas[lintas], terbalik),
                Langkah::Darat { dari, ke } => {
                    let (a, b) = (tabel.titik[indeks(dari)], tabel.titik[indeks(ke)]);
                    if haversine_km(a, b) < DARAT_DIABAIKAN_KM {
                        continue;
                    }
                    let ruas = PermintaanRute { alternatif: 0, ..*p };
                    let (darat, status) = self.darat(a, b, &ruas).await;
                    r.tambah_darat(nama(dari), nama(ke), darat, status);
                }
            }
        }
        Some(r)
    }

    /// Nearest places by travel time. Returns `(index, km, minutes)`, best first.
    pub async fn terdekat(
        &self,
        asal: Koordinat,
        kandidat: &[Koordinat],
        profil: Profil,
        faktor: f64,
    ) -> Vec<(usize, f64, i64)> {
        let pulau = Pulau::dari_titik(asal);
        let mut urut: Vec<(usize, f64)> = kandidat
            .iter()
            .enumerate()
            .filter(|(_, k)| Pulau::dari_titik(**k) == pulau)
            .map(|(i, k)| (i, haversine_km(asal, *k)))
            .collect();
        urut.sort_by(|a, b| a.1.total_cmp(&b.1));
        urut.truncate(KANDIDAT_TERDEKAT);
        let titik: Vec<Koordinat> = urut.iter().map(|(i, _)| kandidat[*i]).collect();
        let matriks = if titik.is_empty() { None } else { self.matriks(&[asal], &titik, profil, &[]).await.ok() };
        let mut hasil: Vec<(usize, f64, i64)> = urut
            .iter()
            .enumerate()
            .map(|(k, (i, _))| {
                let (km, menit) = matriks.as_ref().and_then(|m| m[0][k]).unwrap_or_else(|| {
                    let g = estimasi_garis(asal, titik[k], faktor);
                    (g.km, g.menit)
                });
                (*i, bulat1(km), menit.round() as i64)
            })
            .collect();
        hasil.sort_by_key(|h| h.2);
        hasil.truncate(TERDEKAT_TAMPIL);
        hasil
    }

    /// Distance between every pair of regions, over closed roads' detours and ferries where needed.
    pub async fn jarak_wilayah(
        &self,
        wilayah: &[(String, Koordinat)],
        faktor: f64,
        gangguan: &[GangguanAktif],
        laut: JaringanLaut<'_>,
    ) -> HasilWilayah {
        let n = wilayah.len();
        let mut titik: Vec<Koordinat> = wilayah.iter().map(|w| w.1).collect();
        titik.extend(laut.pelabuhan.iter().map(Pelabuhan::titik));
        let tabel = self.tabel_darat(titik, Profil::Truk, faktor, &lingkaran_tutup(gangguan)).await;
        let mut isi = vec![None; n * n];
        for (i, a) in wilayah.iter().enumerate() {
            for (j, b) in wilayah.iter().enumerate().filter(|(j, _)| *j != i) {
                isi[i * n + j] = if Pulau::dari_titik(a.1) == Pulau::dari_titik(b.1) {
                    tabel.sel(i, j).map(|(km, menit, sumber)| (Jalur { km, jam: menit / 60.0 }, sumber, false))
                } else {
                    jalur_laut(&tabel, laut, n, i, j).map(|(jalur, sumber)| (jalur, sumber, true))
                };
            }
        }
        HasilWilayah { status_mesin: tabel.status, kode: wilayah.iter().map(|w| w.0.clone()).collect(), isi }
    }
}

/// Position of a place in the table: origin, destination, then the ports.
fn indeks(s: Simpul) -> usize {
    match s {
        Simpul::Asal => 0,
        Simpul::Tujuan => 1,
        Simpul::Pelabuhan(i) => i + 2,
    }
}

/// Kilometres and hours of the best ferry trip between regions `i` and `j`; ports start at index `n`.
fn jalur_laut(tabel: &TabelDarat, laut: JaringanLaut<'_>, n: usize, i: usize, j: usize) -> Option<(Jalur, SumberRute)> {
    let letak = |s: Simpul| match s {
        Simpul::Asal => i,
        Simpul::Tujuan => j,
        Simpul::Pelabuhan(p) => n + p,
    };
    let langkah = cari_perjalanan(laut.pelabuhan, laut.lintas, |a, b| tabel.sel(letak(a), letak(b)).map(|s| s.1))?;
    let mut jalur = Jalur { km: 0.0, jam: 0.0 };
    let mut sumber = SumberRute::Valhalla;
    for l in langkah {
        let (km, menit) = match l {
            Langkah::Darat { dari, ke } => {
                let (km, menit, asal_angka) = tabel.sel(letak(dari), letak(ke))?;
                sumber = sumber.max(asal_angka);
                (km, menit)
            }
            Langkah::Laut { lintas, .. } => (laut.lintas[lintas].jarak_laut_km, laut.lintas[lintas].total_menit()),
        };
        jalur.km += km;
        jalur.jam += menit / 60.0;
    }
    Some((jalur, sumber))
}

fn rakit_darat(p: &PermintaanRute<'_>, d: HasilDarat, status: StatusMesin) -> HasilPerjalanan {
    let diblokir = d.terdampak.is_some();
    let tampil = d.rute.first().or(d.terdampak.as_ref()).unwrap_or(&d.utama).clone();
    let mut rincian = RincianWaktu::default();
    rincian.tambah_darat(tampil.durasi_menit);
    let segmen = vec![Segmen {
        urutan: 1,
        moda: Moda::Darat,
        dari: p.asal.nama.clone(),
        ke: p.tujuan.nama.clone(),
        jarak_km: tampil.jarak_km,
        durasi_menit: tampil.durasi_menit,
        sumber: nama_sumber(d.sumber),
        ringkasan: tampil.ringkasan_jalan.clone(),
        dialihkan: diblokir && !d.rute.is_empty(),
        terblokir: d.rute.is_empty(),
        penyeberangan: None,
        geometry: tampil.geometry.clone(),
    }];
    let alternatif = if diblokir { d.rute.first() } else { d.rute.get(1) }.cloned();
    HasilPerjalanan {
        moda: Moda::Darat,
        sumber_rute: d.sumber,
        status_mesin: status,
        keterangan_sumber: status.keterangan().to_string(),
        jarak_jalan_km: Some(tampil.jarak_km),
        jam_tempuh: Some(bulat1(tampil.durasi_menit as f64 / 60.0)),
        estimasi_menit_tempuh: Some(tampil.durasi_menit),
        menit_tempuh: Some(tampil.durasi_menit),
        risiko_food_loss: Some(tampil.risiko_food_loss),
        jalur_utama_diblokir: diblokir,
        alasan_dampak: d.utama.alasan.clone(),
        delta_km: alternatif.as_ref().and_then(|a| a.selisih_km),
        delta_menit: alternatif.as_ref().and_then(|a| a.selisih_menit),
        rute: d.rute,
        rute_utama: Some(d.utama),
        rute_terdampak: d.terdampak,
        rute_alternatif: alternatif,
        status_alternatif: d.status_alternatif,
        pesan_alternatif: d.pesan_alternatif,
        gangguan_terkait: d.gangguan,
        segmen,
        rincian_waktu: rincian,
    }
}

fn nama_sumber(s: SumberRute) -> &'static str {
    match s {
        SumberRute::Valhalla => "VALHALLA_OSM",
        SumberRute::Estimasi => "ESTIMASI_HAVERSINE",
    }
}

fn tanpa_lintas(a: Pulau, b: Pulau) -> HasilPerjalanan {
    HasilPerjalanan {
        moda: Moda::Multimoda,
        sumber_rute: SumberRute::Estimasi,
        status_mesin: StatusMesin::TanpaRute,
        keterangan_sumber: format!("Belum ada lintas penyeberangan terdaftar antara {} dan {}.", a.nama(), b.nama()),
        jarak_jalan_km: None,
        jam_tempuh: None,
        estimasi_menit_tempuh: None,
        menit_tempuh: None,
        risiko_food_loss: None,
        jalur_utama_diblokir: false,
        rute: Vec::new(),
        rute_utama: None,
        rute_terdampak: None,
        rute_alternatif: None,
        status_alternatif: StatusAlternatif::TidakAda,
        pesan_alternatif: Some("Tidak ada jalan darat maupun kapal penyeberangan yang tercatat untuk pasangan ini.".to_string()),
        alasan_dampak: None,
        delta_km: None,
        delta_menit: None,
        gangguan_terkait: Vec::new(),
        segmen: Vec::new(),
        rincian_waktu: RincianWaktu::default(),
    }
}

/// Running total of one version (normal or usable) of a combined trip.
#[derive(Debug, Clone, Default)]
struct Jumlah {
    km: f64,
    menit: i64,
    garis: Vec<Titik>,
}

impl Jumlah {
    fn tambah(&mut self, km: f64, menit: i64, garis: &[Titik]) {
        self.km += km;
        self.menit += menit;
        self.garis.extend_from_slice(garis);
    }

    fn opsi(&self, tipe: &'static str, ringkasan: &str, alasan: Option<String>) -> OpsiRute {
        OpsiRute {
            tipe,
            ringkasan_jalan: ringkasan.to_string(),
            jarak_km: bulat1(self.km),
            durasi_menit: self.menit,
            risiko_food_loss: RisikoFoodLoss::dari_menit(self.menit as f64),
            snap_asal_m: None,
            snap_tujuan_m: None,
            terdampak_gangguan: alasan.is_some(),
            selisih_km: None,
            selisih_menit: None,
            alasan,
            geometry: GeoGaris::baru(&self.garis),
        }
    }
}

/// A combined trip under construction.
struct Rakitan {
    segmen: Vec<Segmen>,
    rincian: RincianWaktu,
    /// Every road open.
    normal: Jumlah,
    /// With detours around closures.
    pakai: Jumlah,
    gangguan: Vec<GangguanAktif>,
    sumber: SumberRute,
    status: StatusMesin,
    /// Worst answer about detours among the road legs.
    alternatif: StatusAlternatif,
    pesan: Option<String>,
    kapal: Vec<String>,
}

impl Rakitan {
    fn baru() -> Self {
        Self {
            segmen: Vec::new(),
            rincian: RincianWaktu::default(),
            normal: Jumlah::default(),
            pakai: Jumlah::default(),
            gangguan: Vec::new(),
            sumber: SumberRute::Valhalla,
            status: StatusMesin::Terhubung,
            alternatif: StatusAlternatif::TidakPerlu,
            pesan: None,
            kapal: Vec::new(),
        }
    }

    fn buntu(&self) -> bool {
        self.segmen.iter().any(|s| s.terblokir)
    }

    fn tambah_darat(&mut self, dari: String, ke: String, d: HasilDarat, status: StatusMesin) {
        let terblokir = d.rute.is_empty();
        let dipakai = d.rute.first().unwrap_or(&d.utama);
        self.normal.tambah(d.utama.jarak_km, d.utama.durasi_menit, &d.utama.geometry.coordinates);
        self.pakai.tambah(dipakai.jarak_km, dipakai.durasi_menit, &dipakai.geometry.coordinates);
        self.rincian.tambah_darat(dipakai.durasi_menit);
        self.sumber = self.sumber.max(d.sumber);
        if status != StatusMesin::Terhubung {
            self.status = status;
        }
        for g in &d.gangguan {
            if !self.gangguan.iter().any(|ada| ada.id == g.id) {
                self.gangguan.push(g.clone());
            }
        }
        if d.status_alternatif != StatusAlternatif::TidakPerlu && self.pesan.is_none() {
            self.alternatif = d.status_alternatif;
            self.pesan.clone_from(&d.pesan_alternatif);
        }
        self.segmen.push(Segmen {
            urutan: self.segmen.len() + 1,
            moda: Moda::Darat,
            dari,
            ke,
            jarak_km: dipakai.jarak_km,
            durasi_menit: dipakai.durasi_menit,
            sumber: nama_sumber(d.sumber),
            ringkasan: dipakai.ringkasan_jalan.clone(),
            dialihkan: d.terdampak.is_some() && !terblokir,
            terblokir,
            penyeberangan: None,
            geometry: dipakai.geometry.clone(),
        });
    }

    fn tambah_laut(&mut self, laut: &JaringanLaut<'_>, l: &Penyeberangan, terbalik: bool) {
        let cari = |kode: &str| laut.pelabuhan.iter().find(|p| p.kode == kode);
        let (mut dari, mut ke) = (cari(&l.asal_kode), cari(&l.tujuan_kode));
        let mut jejak = l.jejak.clone();
        if jejak.len() < 2 {
            jejak = [dari, ke].into_iter().flatten().map(|p| p.titik().into()).collect();
        }
        if terbalik {
            std::mem::swap(&mut dari, &mut ke);
            jejak.reverse();
        }
        let nama = |p: Option<&Pelabuhan>| p.map(|p| p.nama.clone()).unwrap_or_default();
        let menit = l.total_menit().round() as i64;
        self.normal.tambah(l.jarak_laut_km, menit, &jejak);
        self.pakai.tambah(l.jarak_laut_km, menit, &jejak);
        self.rincian.tambah_laut(l);
        self.kapal.push(format!("{} – {}", nama(dari), nama(ke)));
        self.segmen.push(Segmen {
            urutan: self.segmen.len() + 1,
            moda: Moda::Laut,
            dari: nama(dari),
            ke: nama(ke),
            jarak_km: bulat1(l.jarak_laut_km),
            durasi_menit: l.durasi_layar_menit.round() as i64,
            sumber: "DATA_PENYEBERANGAN",
            ringkasan: l.nama_kapal.clone(),
            dialihkan: false,
            terblokir: false,
            penyeberangan: Some(InfoLaut {
                kode: l.kode.clone(),
                nama_kapal: l.nama_kapal.clone(),
                jenis_kapal: l.jenis_kapal.clone(),
                waktu_tunggu_menit: l.waktu_tunggu_menit.round() as i64,
                waktu_bongkar_muat_menit: l.waktu_bongkar_muat_menit.round() as i64,
                frekuensi_harian: l.frekuensi_harian,
                jeda_jadwal_jam: if l.frekuensi_harian > 0.0 { bulat1(24.0 / l.frekuensi_harian) } else { 0.0 },
                kolom_estimasi: l.kolom_estimasi.clone(),
                sumber: l.sumber.clone(),
                keterangan: l.keterangan.clone(),
            }),
            geometry: GeoGaris::baru(&jejak),
        });
    }

    fn ringkasan(&self) -> String {
        format!("Darat dan kapal: {}", self.kapal.join(", lalu "))
    }

    /// `lain` is the trip over another port, computed when this one is blocked.
    fn menjadi_hasil(self, lain: Option<Self>) -> HasilPerjalanan {
        let diblokir = self.alternatif != StatusAlternatif::TidakPerlu;
        let alasan = (!self.gangguan.is_empty())
            .then(|| self.gangguan.iter().map(GangguanAktif::alasan).collect::<Vec<_>>().join("; "));
        let utama = self.normal.opsi("Jalur Utama", &self.ringkasan(), alasan.clone());
        let terdampak = diblokir.then(|| self.normal.opsi("Jalur Terdampak", &self.ringkasan(), alasan.clone()));
        let (normal, gangguan) = (self.normal.clone(), self.gangguan.clone());
        let pindah = lain.is_some();
        let pakai = lain.unwrap_or(self);

        let alternatif = (diblokir && !pakai.buntu()).then(|| {
            let mut o = pakai.pakai.opsi("Jalur Pengalihan", &pakai.ringkasan(), None);
            o.selisih_km = Some(bulat1(pakai.pakai.km - normal.km));
            o.selisih_menit = Some(pakai.pakai.menit - normal.menit);
            o
        });
        let rute: Vec<OpsiRute> = if diblokir { alternatif.clone().into_iter().collect() } else { vec![utama.clone()] };
        let tampil = rute.first().unwrap_or(&utama).clone();
        let (status_alternatif, pesan) = if pindah {
            (StatusAlternatif::Tersedia, None)
        } else {
            (pakai.alternatif, pakai.pesan.clone())
        };
        let keterangan = if pakai.status == StatusMesin::Terhubung {
            "Ruas darat dari jaringan jalan OpenStreetMap (Valhalla); ruas laut dari data lintas penyeberangan Aceh.".to_string()
        } else {
            format!("Ruas laut dari data lintas penyeberangan Aceh. Ruas darat: {}", pakai.status.keterangan())
        };
        HasilPerjalanan {
            moda: Moda::Multimoda,
            sumber_rute: pakai.sumber,
            status_mesin: pakai.status,
            keterangan_sumber: keterangan,
            jarak_jalan_km: Some(tampil.jarak_km),
            jam_tempuh: Some(bulat1(tampil.durasi_menit as f64 / 60.0)),
            estimasi_menit_tempuh: Some(tampil.durasi_menit),
            menit_tempuh: Some(tampil.durasi_menit),
            risiko_food_loss: Some(tampil.risiko_food_loss),
            jalur_utama_diblokir: diblokir,
            rute,
            rute_utama: Some(utama),
            rute_terdampak: terdampak,
            delta_km: alternatif.as_ref().and_then(|a| a.selisih_km),
            delta_menit: alternatif.as_ref().and_then(|a| a.selisih_menit),
            rute_alternatif: alternatif,
            status_alternatif,
            pesan_alternatif: pesan,
            alasan_dampak: alasan,
            gangguan_terkait: gangguan,
            segmen: pakai.segmen,
            rincian_waktu: pakai.rincian,
        }
    }
}

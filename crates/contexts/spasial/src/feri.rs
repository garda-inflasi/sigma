//! Trips across the sea: road to a port, waiting, sailing, loading and unloading, road to the destination.
//!
//! The road graph has no ferries on purpose. Sailing times, waiting times and frequencies come from the tables
//! `pelabuhan` and `rute_penyeberangan`, where every figure has a source or is marked as an estimate.

use serde::Serialize;

use crate::Koordinat;
use crate::geometri::Titik;

/// Island groups of Aceh that no road connects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Pulau {
    Sumatera,
    Weh,
    PuloAceh,
    Simeulue,
    PulauBanyak,
}

/// Boxes `(pulau, lat_min, lat_max, lng_min, lng_max)` that hold a whole island group and no part of the mainland.
const KOTAK_PULAU: [(Pulau, f64, f64, f64, f64); 4] = [
    (Pulau::Weh, 5.74, 5.95, 95.18, 95.42),
    (Pulau::PuloAceh, 5.55, 5.85, 94.90, 95.18),
    (Pulau::Simeulue, 2.20, 3.10, 95.50, 96.65),
    (Pulau::PulauBanyak, 1.95, 2.45, 96.95, 97.50),
];

impl Pulau {
    pub fn dari_titik(k: Koordinat) -> Self {
        KOTAK_PULAU
            .iter()
            .find(|(_, a, b, c, d)| (*a..=*b).contains(&k.lat) && (*c..=*d).contains(&k.lng))
            .map_or(Self::Sumatera, |k| k.0)
    }

    pub fn nama(self) -> &'static str {
        match self {
            Self::Sumatera => "daratan Sumatera",
            Self::Weh => "Pulau Weh",
            Self::PuloAceh => "Pulo Aceh",
            Self::Simeulue => "Pulau Simeulue",
            Self::PulauBanyak => "Pulau Banyak",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pelabuhan {
    pub kode: String,
    pub nama: String,
    pub lat: f64,
    pub lng: f64,
}

impl Pelabuhan {
    pub fn titik(&self) -> Koordinat {
        Koordinat { lat: self.lat, lng: self.lng }
    }
}

/// A ferry crossing. It sails both ways with the same figures.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Penyeberangan {
    pub kode: String,
    pub asal_kode: String,
    pub tujuan_kode: String,
    pub nama_kapal: String,
    /// `RORO`, `KMP` or `PERINTIS`.
    pub jenis_kapal: String,
    pub jarak_laut_km: f64,
    pub durasi_layar_menit: f64,
    pub waktu_tunggu_menit: f64,
    pub waktu_bongkar_muat_menit: f64,
    /// Departures per day in one direction; 0.29 is two per week.
    pub frekuensi_harian: f64,
    /// Column names whose figure is an estimate instead of a published number.
    pub kolom_estimasi: Vec<String>,
    pub sumber: String,
    pub keterangan: String,
    /// Track on the map from `asal_kode` to `tujuan_kode`; empty means a straight line.
    pub jejak: Vec<Titik>,
}

impl Penyeberangan {
    pub fn total_menit(&self) -> f64 {
        self.waktu_tunggu_menit + self.durasi_layar_menit + self.waktu_bongkar_muat_menit
    }
}

/// Place in the trip network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Simpul {
    Asal,
    Tujuan,
    /// Index in the port list.
    Pelabuhan(usize),
}

/// One leg of the chosen trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Langkah {
    Darat { dari: Simpul, ke: Simpul },
    /// `terbalik`: sails from `tujuan_kode` to `asal_kode`.
    Laut { lintas: usize, terbalik: bool },
}

/// Find the fastest trip (Dijkstra over origin, destination and ports).
///
/// `menit_darat` gives the road minutes between two places, or `None` when no road connects them.
/// The result is `None` when no chain of roads and crossings reaches the destination.
pub fn cari_perjalanan(
    pelabuhan: &[Pelabuhan],
    lintas: &[Penyeberangan],
    menit_darat: impl Fn(Simpul, Simpul) -> Option<f64>,
) -> Option<Vec<Langkah>> {
    let n = pelabuhan.len() + 2;
    let simpul = |i: usize| match i {
        0 => Simpul::Asal,
        1 => Simpul::Tujuan,
        _ => Simpul::Pelabuhan(i - 2),
    };
    let indeks = |kode: &str| pelabuhan.iter().position(|p| p.kode == kode).map(|i| i + 2);
    let laut: Vec<(usize, usize, f64, Langkah)> = lintas
        .iter()
        .enumerate()
        .filter_map(|(i, l)| Some((i, indeks(&l.asal_kode)?, indeks(&l.tujuan_kode)?, l.total_menit())))
        .flat_map(|(i, a, b, menit)| {
            [
                (a, b, menit, Langkah::Laut { lintas: i, terbalik: false }),
                (b, a, menit, Langkah::Laut { lintas: i, terbalik: true }),
            ]
        })
        .collect();

    let mut jarak = vec![f64::INFINITY; n];
    let mut asal: Vec<Option<(usize, Langkah)>> = vec![None; n];
    let mut selesai = vec![false; n];
    jarak[0] = 0.0;
    loop {
        let u = (0..n).filter(|&i| !selesai[i] && jarak[i].is_finite()).min_by(|&a, &b| jarak[a].total_cmp(&jarak[b]))?;
        if u == 1 {
            break;
        }
        selesai[u] = true;
        let mut coba = |v: usize, menit: f64, langkah: Langkah| {
            let baru = jarak[u] + menit;
            if !selesai[v] && baru < jarak[v] {
                jarak[v] = baru;
                asal[v] = Some((u, langkah));
            }
        };
        for v in 1..n {
            if v != u
                && let Some(menit) = menit_darat(simpul(u), simpul(v))
            {
                coba(v, menit, Langkah::Darat { dari: simpul(u), ke: simpul(v) });
            }
        }
        for (_, v, menit, langkah) in laut.iter().filter(|l| l.0 == u) {
            coba(*v, *menit, *langkah);
        }
    }

    let mut langkah = Vec::new();
    let mut kini = 1;
    while let Some((sebelum, l)) = asal[kini] {
        // Two road legs in a row are one drive.
        match (langkah.last_mut(), l) {
            (Some(Langkah::Darat { dari, .. }), Langkah::Darat { dari: awal, .. }) => *dari = awal,
            _ => langkah.push(l),
        }
        kini = sebelum;
    }
    langkah.reverse();
    Some(langkah)
}

/// Where the time of the whole trip goes, in minutes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct RincianWaktu {
    /// Road before the first crossing.
    pub darat_asal_menit: i64,
    pub tunggu_menit: i64,
    pub layar_menit: i64,
    pub bongkar_muat_menit: i64,
    /// Road between two crossings (for example Sabang to Simeulue across the mainland).
    pub darat_antara_menit: i64,
    /// Road after the last crossing.
    pub darat_tujuan_menit: i64,
    pub total_menit: i64,
}

impl RincianWaktu {
    pub fn tambah_laut(&mut self, l: &Penyeberangan) {
        // Road driven after an earlier crossing turns out to lie between two crossings.
        self.darat_antara_menit += std::mem::take(&mut self.darat_tujuan_menit);
        self.tunggu_menit += l.waktu_tunggu_menit.round() as i64;
        self.layar_menit += l.durasi_layar_menit.round() as i64;
        self.bongkar_muat_menit += l.waktu_bongkar_muat_menit.round() as i64;
        self.hitung_total();
    }

    pub fn tambah_darat(&mut self, menit: i64) {
        if self.layar_menit > 0 {
            self.darat_tujuan_menit += menit;
        } else {
            self.darat_asal_menit += menit;
        }
        self.hitung_total();
    }

    fn hitung_total(&mut self) {
        self.total_menit = self.darat_asal_menit
            + self.tunggu_menit
            + self.layar_menit
            + self.bongkar_muat_menit
            + self.darat_antara_menit
            + self.darat_tujuan_menit;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::haversine_km;

    pub(crate) fn pelabuhan() -> Vec<Pelabuhan> {
        [
            ("ULEE_LHEUE", 5.565, 95.29),
            ("BALOHAN", 5.834, 95.38),
            ("LABUHAN_HAJI", 3.54, 97.0),
            ("MEULABOH", 4.13, 96.12),
            ("SINABANG", 2.47, 96.39),
        ]
        .map(|(kode, lat, lng)| Pelabuhan { kode: kode.into(), nama: kode.into(), lat, lng })
        .into()
    }

    pub(crate) fn lintas(asal: &str, tujuan: &str, km: f64, layar: f64) -> Penyeberangan {
        Penyeberangan {
            kode: format!("{asal}-{tujuan}"),
            asal_kode: asal.into(),
            tujuan_kode: tujuan.into(),
            nama_kapal: "KMP Uji".into(),
            jenis_kapal: "RORO".into(),
            jarak_laut_km: km,
            durasi_layar_menit: layar,
            waktu_tunggu_menit: 60.0,
            waktu_bongkar_muat_menit: 45.0,
            frekuensi_harian: 1.0,
            kolom_estimasi: vec![],
            sumber: "https://contoh.test".into(),
            keterangan: String::new(),
            jejak: vec![],
        }
    }

    fn semua_lintas() -> Vec<Penyeberangan> {
        vec![
            lintas("ULEE_LHEUE", "BALOHAN", 33.3, 120.0),
            lintas("LABUHAN_HAJI", "SINABANG", 148.2, 540.0),
            lintas("MEULABOH", "SINABANG", 222.2, 810.0),
        ]
    }

    fn cari(asal: Koordinat, tujuan: Koordinat) -> Option<Vec<Langkah>> {
        let p = pelabuhan();
        let titik = |s: Simpul| match s {
            Simpul::Asal => asal,
            Simpul::Tujuan => tujuan,
            Simpul::Pelabuhan(i) => p[i].titik(),
        };
        cari_perjalanan(&p, &semua_lintas(), |a, b| {
            let (a, b) = (titik(a), titik(b));
            (Pulau::dari_titik(a) == Pulau::dari_titik(b)).then(|| haversine_km(a, b) * 1.3 / 45.0 * 60.0)
        })
    }

    const BANDA_ACEH: Koordinat = Koordinat { lat: 5.55, lng: 95.32 };
    const SABANG: Koordinat = Koordinat { lat: 5.89, lng: 95.32 };
    const SIMEULUE: Koordinat = Koordinat { lat: 2.48, lng: 96.38 };
    const TAPAKTUAN: Koordinat = Koordinat { lat: 3.26, lng: 97.18 };

    #[test]
    fn pulau_dikenali_dari_titik() {
        assert_eq!(Pulau::dari_titik(SABANG), Pulau::Weh);
        assert_eq!(Pulau::dari_titik(SIMEULUE), Pulau::Simeulue);
        assert_eq!(Pulau::dari_titik(Koordinat { lat: 2.31, lng: 97.40 }), Pulau::PulauBanyak);
        assert_eq!(Pulau::dari_titik(Koordinat { lat: 5.64, lng: 95.15 }), Pulau::PuloAceh);
        for darat in [BANDA_ACEH, TAPAKTUAN, Koordinat { lat: 2.28, lng: 97.79 }, Koordinat { lat: 5.565, lng: 95.29 }] {
            assert_eq!(Pulau::dari_titik(darat), Pulau::Sumatera);
        }
    }

    #[test]
    fn banda_aceh_ke_sabang_lewat_ulee_lheue() {
        let l = cari(BANDA_ACEH, SABANG).unwrap();
        assert_eq!(l.len(), 3);
        assert_eq!(l[0], Langkah::Darat { dari: Simpul::Asal, ke: Simpul::Pelabuhan(0) });
        assert_eq!(l[1], Langkah::Laut { lintas: 0, terbalik: false });
        assert_eq!(l[2], Langkah::Darat { dari: Simpul::Pelabuhan(1), ke: Simpul::Tujuan });
        // The way back sails the same crossing in reverse.
        assert_eq!(cari(SABANG, BANDA_ACEH).unwrap()[1], Langkah::Laut { lintas: 0, terbalik: true });
    }

    #[test]
    fn pelabuhan_tercepat_dipilih_bukan_yang_terdekat() {
        // From Meulaboh town the port is next door, but driving to Labuhan Haji and sailing 9 hours is faster.
        let l = cari(Koordinat { lat: 4.14, lng: 96.13 }, SIMEULUE).unwrap();
        assert_eq!(l[1], Langkah::Laut { lintas: 1, terbalik: false });
        let l = cari(TAPAKTUAN, SIMEULUE).unwrap();
        assert_eq!(l[1], Langkah::Laut { lintas: 1, terbalik: false });
    }

    #[test]
    fn antar_dua_pulau_melewati_daratan() {
        let l = cari(SABANG, SIMEULUE).unwrap();
        let laut = l.iter().filter(|x| matches!(x, Langkah::Laut { .. })).count();
        assert_eq!((l.len(), laut), (5, 2));
        assert_eq!(l[2], Langkah::Darat { dari: Simpul::Pelabuhan(0), ke: Simpul::Pelabuhan(2) });
    }

    #[test]
    fn tanpa_lintas_tidak_ada_perjalanan() {
        // Pulau Banyak has no crossing in this list.
        assert_eq!(cari(BANDA_ACEH, Koordinat { lat: 2.31, lng: 97.40 }), None);
    }

    #[test]
    fn dua_ruas_darat_beruntun_digabung() {
        // A matrix that breaks the triangle rule sends the search through a port without sailing.
        let p = pelabuhan();
        let l = cari_perjalanan(&p, &[], |a, b| match (a, b) {
            (Simpul::Asal, Simpul::Tujuan) => Some(100.0),
            (Simpul::Asal, Simpul::Pelabuhan(3)) | (Simpul::Pelabuhan(3), Simpul::Tujuan) => Some(10.0),
            _ => None,
        });
        assert_eq!(l, Some(vec![Langkah::Darat { dari: Simpul::Asal, ke: Simpul::Tujuan }]));
    }

    #[test]
    fn rincian_waktu_menjumlah_semua_bagian() {
        let mut r = RincianWaktu::default();
        let l = semua_lintas();
        r.tambah_darat(15);
        r.tambah_laut(&l[0]);
        r.tambah_darat(300);
        r.tambah_laut(&l[1]);
        r.tambah_darat(5);
        assert_eq!(
            r,
            RincianWaktu {
                darat_asal_menit: 15,
                tunggu_menit: 120,
                layar_menit: 660,
                bongkar_muat_menit: 90,
                darat_antara_menit: 300,
                darat_tujuan_menit: 5,
                total_menit: 1190,
            }
        );
    }
}

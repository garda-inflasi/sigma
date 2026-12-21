//! Road route rules: food-loss risk, which disruptions hit a route, and how a blocked route is presented
//! next to its detour.

use serde::Serialize;

use crate::geometri::{Titik, jarak_titik_ke_garis_m, sederhanakan_garis};
use crate::{Koordinat, haversine_km};

/// Average freight speed for straight-line estimates.
pub const KECEPATAN_ESTIMASI_KMJ: f64 = 45.0;
/// About 11 m: invisible on the map, but it removes most points of a long road.
const TOLERANSI_TAMPIL: f64 = 0.0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RisikoFoodLoss {
    Rendah,
    Sedang,
    Tinggi,
}

impl RisikoFoodLoss {
    pub fn dari_menit(menit: f64) -> Self {
        if menit >= 240.0 {
            Self::Tinggi
        } else if menit >= 120.0 {
            Self::Sedang
        } else {
            Self::Rendah
        }
    }
}

/// Where the numbers of a leg come from. The order matters: a combined trip takes the weakest source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum SumberRute {
    #[serde(rename = "VALHALLA_OSM")]
    Valhalla,
    #[serde(rename = "ESTIMASI_HAVERSINE")]
    Estimasi,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeoGaris {
    #[serde(rename = "type")]
    pub tipe: &'static str,
    pub coordinates: Vec<Titik>,
}

impl GeoGaris {
    pub fn baru(koordinat: &[Titik]) -> Self {
        let bulat = |v: f64| (v * 1e5).round() / 1e5;
        Self {
            tipe: "LineString",
            coordinates: sederhanakan_garis(koordinat, TOLERANSI_TAMPIL)
                .into_iter()
                .map(|t| [bulat(t[0]), bulat(t[1])])
                .collect(),
        }
    }
}

/// One route exactly as the engine returned it.
#[derive(Debug, Clone, PartialEq)]
pub struct GarisRute {
    pub km: f64,
    pub menit: f64,
    /// Street names on the way, or an explanation for an estimate.
    pub ringkasan: String,
    /// How far the asked point lies from the road that was used.
    pub snap_asal_m: Option<f64>,
    pub snap_tujuan_m: Option<f64>,
    pub koordinat: Vec<Titik>,
}

/// An active road disruption, in the shape the web shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GangguanAktif {
    pub id: String,
    pub kode: String,
    pub judul: String,
    pub jenis: String,
    pub tingkat: String,
    pub kabupaten_kode: Option<String>,
    pub kabupaten_nama: Option<String>,
    pub ruas_jalan: String,
    pub lat: f64,
    pub lng: f64,
    pub radius_m: i32,
    pub keterangan: String,
    pub aktif: bool,
    pub mulai: Option<String>,
    pub perkiraan_selesai: Option<String>,
}

impl GangguanAktif {
    pub fn menutup_total(&self) -> bool {
        self.tingkat == "TUTUP_TOTAL"
    }

    pub fn mengenai(&self, garis: &[Titik]) -> bool {
        let titik = Koordinat { lat: self.lat, lng: self.lng };
        jarak_titik_ke_garis_m(titik, garis) <= f64::from(self.radius_m)
    }

    /// Sentence shown to the reader as the reason of a detour.
    pub fn alasan(&self) -> String {
        let ruas = if self.ruas_jalan.trim().is_empty() { String::new() } else { format!(" di {}", self.ruas_jalan) };
        let tingkat = if self.menutup_total() { "tutup total" } else { "terhambat" };
        format!("{}{ruas} ({}, {tingkat})", self.judul, self.jenis.replace('_', " ").to_lowercase())
    }
}

/// One selectable route of the answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OpsiRute {
    pub tipe: &'static str,
    pub ringkasan_jalan: String,
    pub jarak_km: f64,
    pub durasi_menit: i64,
    pub risiko_food_loss: RisikoFoodLoss,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap_asal_m: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap_tujuan_m: Option<i64>,
    pub terdampak_gangguan: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selisih_km: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selisih_menit: Option<i64>,
    /// Why the route is affected; `None` for a free road.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alasan: Option<String>,
    pub geometry: GeoGaris,
}

pub fn bulat1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

impl OpsiRute {
    fn baru(tipe: &'static str, r: &GarisRute, gangguan: &[&GangguanAktif]) -> Self {
        Self {
            tipe,
            ringkasan_jalan: r.ringkasan.clone(),
            jarak_km: bulat1(r.km),
            durasi_menit: r.menit.round() as i64,
            risiko_food_loss: RisikoFoodLoss::dari_menit(r.menit),
            snap_asal_m: r.snap_asal_m.map(|v| v.round() as i64),
            snap_tujuan_m: r.snap_tujuan_m.map(|v| v.round() as i64),
            terdampak_gangguan: !gangguan.is_empty(),
            selisih_km: None,
            selisih_menit: None,
            alasan: (!gangguan.is_empty())
                .then(|| gangguan.iter().map(|g| g.alasan()).collect::<Vec<_>>().join("; ")),
            geometry: GeoGaris::baru(&r.koordinat),
        }
    }

    fn dengan_selisih(mut self, acuan: &GarisRute, r: &GarisRute) -> Self {
        self.selisih_km = Some(bulat1(r.km - acuan.km));
        self.selisih_menit = Some(r.menit.round() as i64 - acuan.menit.round() as i64);
        self
    }
}

/// Is there another road when the main one is closed?
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusAlternatif {
    /// The main road is open.
    TidakPerlu,
    Tersedia,
    /// The engine answered: no other road exists.
    TidakAda,
    /// The engine did not answer, so nobody knows.
    GagalDihitung,
}

/// Result of asking the engine for a road that avoids the closures.
#[derive(Debug, Clone, PartialEq)]
pub enum HasilAlihan {
    TidakDiminta,
    Ditemukan(Vec<GarisRute>),
    TidakAda,
    Gagal,
}

/// Road answer between two points on the same island.
#[derive(Debug, Clone, PartialEq)]
pub struct HasilDarat {
    /// Fastest road with every road open.
    pub utama: OpsiRute,
    /// The main road when a total closure hits it.
    pub terdampak: Option<OpsiRute>,
    /// Usable roads, best first. Empty when the main road is closed and no detour is known.
    pub rute: Vec<OpsiRute>,
    pub gangguan: Vec<GangguanAktif>,
    pub status_alternatif: StatusAlternatif,
    pub pesan_alternatif: Option<String>,
    pub sumber: SumberRute,
}

/// Does a total closure hit this route, so that a detour is needed?
pub fn perlu_alihan(utama: &GarisRute, gangguan: &[GangguanAktif]) -> bool {
    gangguan.iter().any(|g| g.menutup_total() && g.mengenai(&utama.koordinat))
}

/// Combine the engine's answers with the disruptions. `utama[0]` is the fastest road, the rest are alternates.
/// Returns `None` when the engine gave no route at all.
pub fn susun_darat(utama: &[GarisRute], alihan: &HasilAlihan, gangguan: &[GangguanAktif]) -> Option<HasilDarat> {
    let pertama = utama.first()?;
    let kena = |r: &GarisRute| gangguan.iter().filter(|g| g.mengenai(&r.koordinat)).collect::<Vec<_>>();
    let kena_utama = kena(pertama);
    let gangguan_utama: Vec<GangguanAktif> = kena_utama.iter().map(|g| (*g).clone()).collect();

    if !kena_utama.iter().any(|g| g.menutup_total()) {
        let opsi_utama = OpsiRute::baru("Jalur Utama", pertama, &kena_utama);
        let mut rute = vec![opsi_utama.clone()];
        for r in &utama[1..] {
            let k = kena(r);
            // A closed alternate is not a choice.
            if !k.iter().any(|g| g.menutup_total()) {
                rute.push(OpsiRute::baru("Jalur Alternatif", r, &k).dengan_selisih(pertama, r));
            }
        }
        return Some(HasilDarat {
            utama: opsi_utama,
            terdampak: None,
            rute,
            gangguan: gangguan_utama,
            status_alternatif: StatusAlternatif::TidakPerlu,
            pesan_alternatif: None,
            sumber: SumberRute::Valhalla,
        });
    }

    let (rute, status, pesan) = match alihan {
        HasilAlihan::Ditemukan(daftar) if !daftar.is_empty() => {
            let rute = daftar
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let tipe = if i == 0 { "Jalur Pengalihan" } else { "Jalur Alternatif" };
                    OpsiRute::baru(tipe, r, &kena(r)).dengan_selisih(pertama, r)
                })
                .collect();
            (rute, StatusAlternatif::Tersedia, None)
        }
        HasilAlihan::Ditemukan(_) | HasilAlihan::TidakAda => (
            Vec::new(),
            StatusAlternatif::TidakAda,
            Some("Tidak ada jalan lain di jaringan jalan OSM untuk kendaraan ini. Tunggu ruas dibuka atau pakai moda lain.".to_string()),
        ),
        HasilAlihan::Gagal | HasilAlihan::TidakDiminta => (
            Vec::new(),
            StatusAlternatif::GagalDihitung,
            Some("Jalan pengalihan belum bisa dihitung karena mesin rute tidak merespons. Coba lagi beberapa saat.".to_string()),
        ),
    };
    Some(HasilDarat {
        utama: OpsiRute::baru("Jalur Utama", pertama, &kena_utama),
        terdampak: Some(OpsiRute::baru("Jalur Terdampak", pertama, &kena_utama)),
        rute,
        gangguan: gangguan_utama,
        status_alternatif: status,
        pesan_alternatif: pesan,
        sumber: SumberRute::Valhalla,
    })
}

/// Straight line × road factor at 45 km/h: the honest stand-in when the engine cannot answer.
pub fn estimasi_garis(a: Koordinat, b: Koordinat, faktor: f64) -> GarisRute {
    let km = haversine_km(a, b) * faktor;
    GarisRute {
        km,
        menit: km / KECEPATAN_ESTIMASI_KMJ * 60.0,
        ringkasan: "Estimasi garis lurus, bukan jalan sebenarnya".to_string(),
        snap_asal_m: None,
        snap_tujuan_m: None,
        koordinat: vec![a.into(), b.into()],
    }
}

/// An estimate says nothing about roads, so it never claims that a disruption was avoided or hit.
pub fn susun_estimasi(a: Koordinat, b: Koordinat, faktor: f64) -> HasilDarat {
    let opsi = OpsiRute::baru("Jalur Utama", &estimasi_garis(a, b, faktor), &[]);
    HasilDarat {
        utama: opsi.clone(),
        terdampak: None,
        rute: vec![opsi],
        gangguan: Vec::new(),
        status_alternatif: StatusAlternatif::TidakPerlu,
        pesan_alternatif: None,
        sumber: SumberRute::Estimasi,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn garis(km: f64, menit: f64, koordinat: Vec<Titik>) -> GarisRute {
        GarisRute { km, menit, ringkasan: "Jalan A → Jalan B".into(), snap_asal_m: Some(12.4), snap_tujuan_m: None, koordinat }
    }

    pub(crate) fn gangguan(tingkat: &str, lat: f64, lng: f64, radius_m: i32) -> GangguanAktif {
        GangguanAktif {
            id: "g-1".into(),
            kode: "GJ-1".into(),
            judul: "Longsor Gunung Kulu".into(),
            jenis: "JEMBATAN_PUTUS".into(),
            tingkat: tingkat.into(),
            kabupaten_kode: None,
            kabupaten_nama: None,
            ruas_jalan: "Jalan Nasional 24".into(),
            lat,
            lng,
            radius_m,
            keterangan: String::new(),
            aktif: true,
            mulai: None,
            perkiraan_selesai: None,
        }
    }

    fn utama() -> GarisRute {
        garis(100.0, 130.0, vec![[95.0, 5.0], [96.0, 5.0]])
    }

    fn memutar() -> GarisRute {
        garis(148.25, 201.4, vec![[95.0, 5.0], [95.5, 5.5], [96.0, 5.0]])
    }

    #[test]
    fn risiko_food_loss_mengikuti_ambang() {
        assert_eq!(RisikoFoodLoss::dari_menit(119.9), RisikoFoodLoss::Rendah);
        assert_eq!(RisikoFoodLoss::dari_menit(120.0), RisikoFoodLoss::Sedang);
        assert_eq!(RisikoFoodLoss::dari_menit(240.0), RisikoFoodLoss::Tinggi);
    }

    #[test]
    fn jalan_bebas_memberi_utama_dan_alternatif() {
        let h = susun_darat(&[utama(), memutar()], &HasilAlihan::TidakDiminta, &[]).unwrap();
        assert_eq!(h.rute.len(), 2);
        assert_eq!((h.rute[0].tipe, h.rute[1].tipe), ("Jalur Utama", "Jalur Alternatif"));
        assert_eq!(h.rute[1].selisih_km, Some(48.3));
        assert_eq!(h.status_alternatif, StatusAlternatif::TidakPerlu);
        assert!(h.terdampak.is_none() && h.gangguan.is_empty());
    }

    #[test]
    fn tutup_total_mengalihkan_dengan_alasan_dan_selisih() {
        let g = [gangguan("TUTUP_TOTAL", 5.0, 95.5, 500)];
        assert!(perlu_alihan(&utama(), &g));
        let h = susun_darat(&[utama()], &HasilAlihan::Ditemukan(vec![memutar()]), &g).unwrap();
        let t = h.terdampak.unwrap();
        assert_eq!(t.tipe, "Jalur Terdampak");
        assert_eq!(t.alasan.as_deref(), Some("Longsor Gunung Kulu di Jalan Nasional 24 (jembatan putus, tutup total)"));
        assert_eq!(h.rute[0].tipe, "Jalur Pengalihan");
        assert_eq!((h.rute[0].selisih_km, h.rute[0].selisih_menit), (Some(48.3), Some(71)));
        assert!(!h.rute[0].terdampak_gangguan);
        assert_eq!(h.status_alternatif, StatusAlternatif::Tersedia);
    }

    #[test]
    fn gangguan_di_luar_radius_tidak_mengalihkan() {
        // 0.02 degree is 2.2 km away from the road.
        assert!(!perlu_alihan(&utama(), &[gangguan("TUTUP_TOTAL", 5.02, 95.5, 2000)]));
        assert!(perlu_alihan(&utama(), &[gangguan("TUTUP_TOTAL", 5.02, 95.5, 2300)]));
    }

    #[test]
    fn terhambat_hanya_memperingatkan() {
        let g = [gangguan("TERHAMBAT", 5.0, 95.5, 500)];
        assert!(!perlu_alihan(&utama(), &g));
        let h = susun_darat(&[utama()], &HasilAlihan::TidakDiminta, &g).unwrap();
        assert!(h.terdampak.is_none());
        assert!(h.rute[0].terdampak_gangguan);
        assert_eq!(h.gangguan.len(), 1);
    }

    #[test]
    fn tanpa_jalan_lain_dibedakan_dari_mesin_yang_diam() {
        let g = [gangguan("TUTUP_TOTAL", 5.0, 95.5, 500)];
        let buntu = susun_darat(&[utama()], &HasilAlihan::TidakAda, &g).unwrap();
        assert!(buntu.rute.is_empty() && buntu.terdampak.is_some());
        assert_eq!(buntu.status_alternatif, StatusAlternatif::TidakAda);
        let diam = susun_darat(&[utama()], &HasilAlihan::Gagal, &g).unwrap();
        assert_eq!(diam.status_alternatif, StatusAlternatif::GagalDihitung);
        assert_ne!(buntu.pesan_alternatif, diam.pesan_alternatif);
    }

    #[test]
    fn alternatif_yang_tertutup_tidak_ditawarkan() {
        let g = [gangguan("TUTUP_TOTAL", 5.5, 95.5, 500)];
        let h = susun_darat(&[utama(), memutar()], &HasilAlihan::TidakDiminta, &g).unwrap();
        assert_eq!(h.rute.len(), 1);
    }

    #[test]
    fn estimasi_jujur_soal_sumbernya() {
        let (a, b) = (Koordinat { lat: 5.55, lng: 95.32 }, Koordinat { lat: 5.18, lng: 97.14 });
        let h = susun_estimasi(a, b, 1.3);
        assert_eq!(h.sumber, SumberRute::Estimasi);
        assert_eq!(h.rute[0].geometry.coordinates.len(), 2);
        assert_eq!(h.rute[0].jarak_km, bulat1(haversine_km(a, b) * 1.3));
        assert_eq!(serde_json::to_value(h.sumber).unwrap(), "ESTIMASI_HAVERSINE");
    }
}

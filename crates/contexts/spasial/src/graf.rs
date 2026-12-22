//! Graph of neighbouring regencies: land borders and ferry crossings, the row-standardised weights of the spatial
//! models, and the fastest paths between any two regencies, which may cross the sea.
//!
//! Road disruptions penalise every edge that touches a disrupted regency: its weight is multiplied by
//! [`FAKTOR_TUTUP_TOTAL`] or [`FAKTOR_TERHAMBAT`], and its travel time and distance are divided by the same factor
//! (a detour assumption), so paths avoid the disrupted regency when another way exists.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::Koordinat;

/// Weight factor of an edge that touches a regency with a road fully closed.
pub const FAKTOR_TUTUP_TOTAL: f64 = 0.5;
/// Weight factor of an edge that touches a regency with a slowed road.
pub const FAKTOR_TERHAMBAT: f64 = 0.75;
/// Floor of an edge's travel time, so very close centroids keep a finite weight.
const JAM_MINIMUM: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Moda {
    Darat,
    Laut,
    Campuran,
}

/// One direction of an edge between two regencies.
#[derive(Debug, Clone, PartialEq)]
pub struct TepiWilayah {
    pub asal: String,
    pub tujuan: String,
    /// [`Moda::Darat`] or [`Moda::Laut`].
    pub moda: Moda,
    pub jarak_km: f64,
    pub jam: f64,
    /// Ports in travel order for a sea crossing, so map lines run through them.
    pub titik_antara: Vec<Koordinat>,
}

/// Factor of a disruption level; 1 for anything else.
pub fn faktor_gangguan(tingkat: &str) -> f64 {
    match tingkat {
        "TUTUP_TOTAL" => FAKTOR_TUTUP_TOTAL,
        "TERHAMBAT" => FAKTOR_TERHAMBAT,
        _ => 1.0,
    }
}

#[derive(Debug, Clone)]
struct Busur {
    ke: usize,
    moda: Moda,
    /// Distance and time after the disruption penalty.
    km: f64,
    jam: f64,
    titik_antara: Vec<Koordinat>,
}

/// A direct neighbour with its row-standardised weight.
#[derive(Debug, Clone, PartialEq)]
pub struct Tetangga {
    pub indeks: usize,
    /// Mode of the fastest edge to this neighbour.
    pub moda: Moda,
    /// Travel time of the fastest edge, after the disruption penalty.
    pub jam: f64,
    pub bobot: f64,
}

/// One leg of a path.
#[derive(Debug, Clone, PartialEq)]
pub struct Langkah {
    pub dari: usize,
    pub ke: usize,
    pub moda: Moda,
    pub titik_antara: Vec<Koordinat>,
}

/// Fastest path between two regencies.
#[derive(Debug, Clone, PartialEq)]
pub struct Lintasan {
    /// Node indices from origin to destination.
    pub simpul: Vec<usize>,
    pub langkah: Vec<Langkah>,
    pub km: f64,
    pub jam: f64,
    pub moda: Moda,
}

impl Lintasan {
    fn diam(asal: usize) -> Self {
        Self {
            simpul: vec![asal],
            langkah: Vec::new(),
            km: 0.0,
            jam: 0.0,
            moda: Moda::Darat,
        }
    }

    /// `true` when at least one leg crosses the sea.
    pub fn lewat_laut(&self) -> bool {
        self.langkah.iter().any(|l| l.moda == Moda::Laut)
    }
}

#[derive(Debug, Clone)]
pub struct Graf {
    kode: Vec<String>,
    indeks: HashMap<String, usize>,
    keluar: Vec<Vec<Busur>>,
}

impl Graf {
    /// Graph over `kode`. Edges with unknown ends, self loops or non-finite numbers are left out. `faktor` maps a
    /// regency to its disruption factor (see [`faktor_gangguan`]); an edge takes the smaller factor of its two ends.
    pub fn baru(kode: &[String], tepi: &[TepiWilayah], faktor: &HashMap<String, f64>) -> Self {
        let indeks: HashMap<String, usize> = kode.iter().enumerate().map(|(i, k)| (k.clone(), i)).collect();
        let mut keluar: Vec<Vec<Busur>> = vec![Vec::new(); kode.len()];
        let faktor_dari = |k: &str| {
            faktor
                .get(k)
                .copied()
                .filter(|f| f.is_finite() && *f > 0.0)
                .unwrap_or(1.0)
                .min(1.0)
        };
        for t in tepi {
            let (Some(&a), Some(&b)) = (indeks.get(&t.asal), indeks.get(&t.tujuan)) else {
                continue;
            };
            if a == b || !t.jarak_km.is_finite() || !t.jam.is_finite() || t.jarak_km < 0.0 || t.jam < 0.0 {
                continue;
            }
            let f = faktor_dari(&t.asal).min(faktor_dari(&t.tujuan));
            keluar[a].push(Busur {
                ke: b,
                moda: if t.moda == Moda::Laut {
                    Moda::Laut
                } else {
                    Moda::Darat
                },
                km: t.jarak_km / f,
                jam: t.jam.max(JAM_MINIMUM) / f,
                titik_antara: t.titik_antara.clone(),
            });
        }
        Self {
            kode: kode.to_vec(),
            indeks,
            keluar,
        }
    }

    pub fn len(&self) -> usize {
        self.kode.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kode.is_empty()
    }

    pub fn indeks(&self, kode: &str) -> Option<usize> {
        self.indeks.get(kode).copied()
    }

    pub fn kode(&self, i: usize) -> &str {
        self.kode.get(i).map_or("", String::as_str)
    }

    /// `true` when the regency has at least one land edge.
    pub fn punya_darat(&self, i: usize) -> bool {
        self.keluar
            .get(i)
            .is_some_and(|b| b.iter().any(|b| b.moda == Moda::Darat))
    }

    /// Direct neighbours of `i` with `w_ij ∝ 1 / fastest penalised time`, standardised so the row sums to 1.
    pub fn tetangga(&self, i: usize) -> Vec<Tetangga> {
        let mut tercepat: Vec<(usize, Moda, f64)> = Vec::new();
        for b in self.keluar.get(i).into_iter().flatten() {
            match tercepat.iter_mut().find(|(ke, ..)| *ke == b.ke) {
                Some(t) if b.jam < t.2 => *t = (b.ke, b.moda, b.jam),
                Some(_) => {}
                None => tercepat.push((b.ke, b.moda, b.jam)),
            }
        }
        tercepat.sort_by_key(|t| t.0);
        let jumlah: f64 = tercepat.iter().map(|t| 1.0 / t.2).sum();
        tercepat
            .into_iter()
            .map(|(indeks, moda, jam)| Tetangga {
                indeks,
                moda,
                jam,
                bobot: if jumlah > 0.0 { 1.0 / jam / jumlah } else { 0.0 },
            })
            .collect()
    }

    /// Row-standardised weight matrix as sparse rows of `(j, w_ij)`.
    pub fn bobot(&self) -> Vec<Vec<(usize, f64)>> {
        (0..self.len())
            .map(|i| {
                self.tetangga(i)
                    .into_iter()
                    .map(|t| (t.indeks, t.bobot))
                    .collect()
            })
            .collect()
    }

    /// Fastest paths from `asal` to every node (Dijkstra on penalised travel time; ties go to the lower index).
    pub fn lintasan_dari(&self, asal: usize) -> Vec<Option<Lintasan>> {
        let n = self.len();
        let mut jarak = vec![f64::INFINITY; n];
        let mut lewat: Vec<Option<(usize, usize)>> = vec![None; n];
        let mut selesai = vec![false; n];
        if asal >= n {
            return vec![None; n];
        }
        jarak[asal] = 0.0;
        loop {
            let mut pilih: Option<usize> = None;
            for v in 0..n {
                if !selesai[v] && jarak[v].is_finite() && pilih.is_none_or(|p| jarak[v] < jarak[p]) {
                    pilih = Some(v);
                }
            }
            let Some(u) = pilih else { break };
            selesai[u] = true;
            for (e, b) in self.keluar[u].iter().enumerate() {
                let baru = jarak[u] + b.jam;
                if !selesai[b.ke] && baru < jarak[b.ke] - 1e-12 {
                    jarak[b.ke] = baru;
                    lewat[b.ke] = Some((u, e));
                }
            }
        }
        (0..n)
            .map(|tujuan| self.susun(asal, tujuan, &jarak, &lewat))
            .collect()
    }

    /// All-pairs fastest paths: `hasil[a][b]`.
    pub fn semua_lintasan(&self) -> Vec<Vec<Option<Lintasan>>> {
        (0..self.len()).map(|a| self.lintasan_dari(a)).collect()
    }

    fn susun(
        &self,
        asal: usize,
        tujuan: usize,
        jarak: &[f64],
        lewat: &[Option<(usize, usize)>],
    ) -> Option<Lintasan> {
        if tujuan == asal {
            return Some(Lintasan::diam(asal));
        }
        if !jarak[tujuan].is_finite() {
            return None;
        }
        let mut langkah = Vec::new();
        let (mut km, mut jam) = (0.0, 0.0);
        let mut kini = tujuan;
        while let Some((dari, e)) = lewat[kini] {
            let b = &self.keluar[dari][e];
            km += b.km;
            jam += b.jam;
            langkah.push(Langkah {
                dari,
                ke: kini,
                moda: b.moda,
                titik_antara: b.titik_antara.clone(),
            });
            kini = dari;
            if langkah.len() > self.len() {
                return None;
            }
        }
        if kini != asal {
            return None;
        }
        langkah.reverse();
        let simpul: Vec<usize> = std::iter::once(asal)
            .chain(langkah.iter().map(|l| l.ke))
            .collect();
        let darat = langkah.iter().all(|l| l.moda == Moda::Darat);
        let laut = langkah.iter().all(|l| l.moda == Moda::Laut);
        let moda = match (darat, laut) {
            (true, _) => Moda::Darat,
            (false, true) => Moda::Laut,
            _ => Moda::Campuran,
        };
        Some(Lintasan {
            simpul,
            langkah,
            km,
            jam,
            moda,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tepi(a: &str, b: &str, moda: Moda, km: f64, jam: f64) -> [TepiWilayah; 2] {
        let satu = |a: &str, b: &str| TepiWilayah {
            asal: a.into(),
            tujuan: b.into(),
            moda,
            jarak_km: km,
            jam,
            titik_antara: Vec::new(),
        };
        [satu(a, b), satu(b, a)]
    }

    fn kode(k: &[&str]) -> Vec<String> {
        k.iter().map(|s| (*s).to_string()).collect()
    }

    /// A–B–C on land, island D reachable only by ferry from A, and a second (slow) ferry from C to B.
    fn contoh() -> (Vec<String>, Vec<TepiWilayah>) {
        let mut t = Vec::new();
        t.extend(tepi("A", "B", Moda::Darat, 90.0, 2.0));
        t.extend(tepi("B", "C", Moda::Darat, 45.0, 1.0));
        t.extend(tepi("A", "D", Moda::Laut, 100.0, 6.0));
        t.extend(tepi("B", "C", Moda::Laut, 30.0, 5.0));
        (kode(&["A", "B", "C", "D"]), t)
    }

    #[test]
    fn bobot_baris_berbanding_terbalik_dengan_jam_dan_berjumlah_satu() {
        let (k, t) = contoh();
        let g = Graf::baru(&k, &t, &HashMap::new());
        // A: B at 2 h and D at 6 h → 1/2 : 1/6 = 0.75 : 0.25.
        let a = g.tetangga(0);
        assert_eq!(a.iter().map(|t| t.indeks).collect::<Vec<_>>(), vec![1, 3]);
        assert!((a[0].bobot - 0.75).abs() < 1e-12 && (a[1].bobot - 0.25).abs() < 1e-12);
        assert_eq!(a[1].moda, Moda::Laut);
        // B–C keeps the faster land edge (1 h), not the 5 h ferry.
        let b = g.tetangga(1);
        let c = b.iter().find(|t| t.indeks == 2).unwrap();
        assert_eq!((c.moda, c.jam), (Moda::Darat, 1.0));
        // B: A at 2 h, C at 1 h → 1/3 and 2/3.
        assert!((b[0].bobot - 1.0 / 3.0).abs() < 1e-12 && (c.bobot - 2.0 / 3.0).abs() < 1e-12);
        for baris in g.bobot() {
            assert!((baris.iter().map(|x| x.1).sum::<f64>() - 1.0).abs() < 1e-12);
        }
    }

    #[test]
    fn dijkstra_menyeberang_ke_pulau_dan_mencatat_moda() {
        let (k, t) = contoh();
        let g = Graf::baru(&k, &t, &HashMap::new());
        let dari_c = g.lintasan_dari(2);
        let ke_d = dari_c[3].clone().unwrap();
        assert_eq!(ke_d.simpul, vec![2, 1, 0, 3]);
        assert_eq!((ke_d.km, ke_d.jam, ke_d.moda), (235.0, 9.0, Moda::Campuran));
        assert!(ke_d.lewat_laut());
        let ke_a = dari_c[0].clone().unwrap();
        assert_eq!((ke_a.jam, ke_a.moda), (3.0, Moda::Darat));
        assert_eq!(g.lintasan_dari(3)[0].as_ref().map(|l| l.moda), Some(Moda::Laut));
        assert_eq!(dari_c[2].as_ref().map(|l| l.simpul.clone()), Some(vec![2]));
        assert!(g.punya_darat(0) && !g.punya_darat(3));
    }

    #[test]
    fn gangguan_memperlambat_ruas_dan_membelokkan_jalur() {
        // Square A–B–C plus A–X–C: through B is faster until B's road is closed.
        let mut t = Vec::new();
        t.extend(tepi("A", "B", Moda::Darat, 45.0, 1.0));
        t.extend(tepi("B", "C", Moda::Darat, 45.0, 1.0));
        t.extend(tepi("A", "X", Moda::Darat, 67.5, 1.5));
        t.extend(tepi("X", "C", Moda::Darat, 67.5, 1.5));
        let k = kode(&["A", "B", "C", "X"]);
        let normal = Graf::baru(&k, &t, &HashMap::new());
        assert_eq!(
            normal.lintasan_dari(0)[2].as_ref().map(|l| l.simpul.clone()),
            Some(vec![0, 1, 2])
        );
        let tutup = HashMap::from([("B".to_string(), faktor_gangguan("TUTUP_TOTAL"))]);
        let g = Graf::baru(&k, &t, &tutup);
        let l = g.lintasan_dari(0)[2].clone().unwrap();
        assert_eq!((l.simpul, l.jam), (vec![0, 3, 2], 3.0));
        // B itself is still reachable, at twice the time and distance (detour).
        let ke_b = g.lintasan_dari(0)[1].clone().unwrap();
        assert_eq!((ke_b.jam, ke_b.km), (2.0, 90.0));
        // The closure halves B's weight in A's row: raw 1/2 (B, penalised) and 1/1.5 (X).
        let a = g.tetangga(0);
        let jumlah = 0.5 + 1.0 / 1.5;
        assert!((a[0].bobot - 0.5 / jumlah).abs() < 1e-12);
        assert_eq!(faktor_gangguan("TERHAMBAT"), 0.75);
        assert_eq!(faktor_gangguan("LAIN"), 1.0);
    }

    #[test]
    fn simpul_terpencil_tanpa_jalur_dan_tepi_rusak_diabaikan() {
        let mut t = tepi("A", "B", Moda::Darat, 45.0, 1.0).to_vec();
        t.push(TepiWilayah {
            asal: "A".into(),
            tujuan: "Z".into(),
            moda: Moda::Darat,
            jarak_km: f64::NAN,
            jam: 1.0,
            titik_antara: Vec::new(),
        });
        t.push(TepiWilayah {
            asal: "A".into(),
            tujuan: "A".into(),
            moda: Moda::Darat,
            jarak_km: 1.0,
            jam: 1.0,
            titik_antara: Vec::new(),
        });
        let g = Graf::baru(&kode(&["A", "B", "Z"]), &t, &HashMap::new());
        assert!(g.lintasan_dari(0)[2].is_none());
        assert!(g.tetangga(2).is_empty());
        assert_eq!(g.bobot()[2], Vec::<(usize, f64)>::new());
        assert_eq!((g.indeks("B"), g.kode(1), g.len()), (Some(1), "B", 3));
    }
}

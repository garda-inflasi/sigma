//! Distribution plan from surplus to deficit regions: minimum-cost flow, compared with a greedy plan.

use std::collections::VecDeque;

use serde::Serialize;

use crate::rute::bulat1;

pub const TARIF_BAWAAN_TON_KM: f64 = 4200.0;
pub const FAKTOR_JALAN_BAWAAN: f64 = 1.35;

/// Volume of one region (tonnes, always positive).
#[derive(Debug, Clone, PartialEq)]
pub struct Posisi {
    pub kode: String,
    pub ton: f64,
}

/// Distance and time between two regions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Jalur {
    pub km: f64,
    pub jam: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alokasi {
    pub asal_kode: String,
    pub tujuan_kode: String,
    pub volume_ton: f64,
    pub jarak_km: f64,
    pub jam_tempuh: f64,
    pub biaya: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rencana {
    pub alokasi: Vec<Alokasi>,
    pub total_volume_ton: f64,
    pub total_biaya: i64,
    pub belum_terpenuhi: Vec<Posisi>,
    pub surplus_sisa: Vec<Posisi>,
}

#[derive(Debug, Clone, Copy)]
pub struct Batas {
    pub tarif_ton_km: f64,
    /// 0 means no limit.
    pub maks_jam: f64,
}

/// Split net balances into supply and demand. Balances below 0.05 tonne are noise.
pub fn pisah_posisi(saldo: &[(String, f64)]) -> (Vec<Posisi>, Vec<Posisi>) {
    let ambil = |tanda: f64| {
        saldo
            .iter()
            .filter(|(_, t)| t * tanda >= 0.05)
            .map(|(k, t)| Posisi { kode: k.clone(), ton: t * tanda })
            .collect()
    };
    (ambil(1.0), ambil(-1.0))
}

/// Tenths of a tonne, so the flow works with whole numbers.
fn satuan(ton: f64) -> i64 {
    (ton * 10.0).round() as i64
}

type Pasangan = (usize, usize, Jalur);

fn pasangan_terjangkau(
    pasokan: &[Posisi],
    kebutuhan: &[Posisi],
    jalur: &impl Fn(&str, &str) -> Option<Jalur>,
    batas: Batas,
) -> Vec<Pasangan> {
    let mut hasil = Vec::with_capacity(pasokan.len() * kebutuhan.len());
    for (i, s) in pasokan.iter().enumerate() {
        for (j, d) in kebutuhan.iter().enumerate() {
            if let Some(l) = jalur(&s.kode, &d.kode)
                && (batas.maks_jam <= 0.0 || l.jam <= batas.maks_jam)
            {
                hasil.push((i, j, l));
            }
        }
    }
    hasil
}

fn susun_rencana(pasokan: &[Posisi], kebutuhan: &[Posisi], kirim: Vec<(Pasangan, i64)>, tarif: f64) -> Rencana {
    let mut sisa: Vec<i64> = pasokan.iter().map(|p| satuan(p.ton)).collect();
    let mut kurang: Vec<i64> = kebutuhan.iter().map(|p| satuan(p.ton)).collect();
    let mut rencana = Rencana::default();
    let mut total = 0;
    for ((i, j, l), v) in kirim {
        sisa[i] -= v;
        kurang[j] -= v;
        total += v;
        let ton = v as f64 / 10.0;
        let biaya = (ton * l.km * tarif).round() as i64;
        rencana.total_biaya += biaya;
        rencana.alokasi.push(Alokasi {
            asal_kode: pasokan[i].kode.clone(),
            tujuan_kode: kebutuhan[j].kode.clone(),
            volume_ton: ton,
            jarak_km: bulat1(l.km),
            jam_tempuh: bulat1(l.jam),
            biaya,
        });
    }
    rencana.total_volume_ton = total as f64 / 10.0;
    rencana
        .alokasi
        .sort_by(|a, b| b.biaya.cmp(&a.biaya).then_with(|| (&a.asal_kode, &a.tujuan_kode).cmp(&(&b.asal_kode, &b.tujuan_kode))));
    let tersisa = |daftar: &[Posisi], nilai: &[i64]| {
        daftar
            .iter()
            .zip(nilai)
            .filter(|(_, v)| **v > 0)
            .map(|(p, v)| Posisi { kode: p.kode.clone(), ton: *v as f64 / 10.0 })
            .collect()
    };
    rencana.surplus_sisa = tersisa(pasokan, &sisa);
    rencana.belum_terpenuhi = tersisa(kebutuhan, &kurang);
    rencana
}

struct Busur {
    ke: usize,
    kapasitas: i64,
    biaya: i64,
}

/// Move as much as possible at the lowest total distance (successive shortest paths with SPFA).
/// `jalur` returns `None` for regions that nothing connects.
pub fn optimalkan(
    pasokan: &[Posisi],
    kebutuhan: &[Posisi],
    jalur: impl Fn(&str, &str) -> Option<Jalur>,
    batas: Batas,
) -> Rencana {
    alirkan(pasokan, kebutuhan, &jalur, batas, |l| (l.km * 100.0).round() as i64)
}

/// Like [`optimalkan`], but the cheapest pair is the fastest one: each deficit is served by the surplus that
/// reaches it in the shortest travel time, which is what matters for perishable food and closed roads.
pub fn optimalkan_waktu(
    pasokan: &[Posisi],
    kebutuhan: &[Posisi],
    jalur: impl Fn(&str, &str) -> Option<Jalur>,
    batas: Batas,
) -> Rencana {
    alirkan(pasokan, kebutuhan, &jalur, batas, |l| (l.jam * 100.0).round() as i64)
}

fn alirkan(
    pasokan: &[Posisi],
    kebutuhan: &[Posisi],
    jalur: &impl Fn(&str, &str) -> Option<Jalur>,
    batas: Batas,
    bobot: impl Fn(&Jalur) -> i64,
) -> Rencana {
    let pasangan = pasangan_terjangkau(pasokan, kebutuhan, jalur, batas);
    let (s, d) = (pasokan.len(), kebutuhan.len());
    let (sumber, muara, n) = (s + d, s + d + 1, s + d + 2);
    // Edges come in pairs: edge `e ^ 1` is the reverse of edge `e`.
    let mut busur: Vec<Busur> = Vec::new();
    let mut keluar: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut tambah = |dari: usize, ke: usize, kapasitas: i64, biaya: i64| {
        keluar[dari].push(busur.len());
        busur.push(Busur { ke, kapasitas, biaya });
        keluar[ke].push(busur.len());
        busur.push(Busur { ke: dari, kapasitas: 0, biaya: -biaya });
        busur.len() - 2
    };
    for (i, p) in pasokan.iter().enumerate() {
        tambah(sumber, i, satuan(p.ton), 0);
    }
    for (j, p) in kebutuhan.iter().enumerate() {
        tambah(s + j, muara, satuan(p.ton), 0);
    }
    let busur_pasangan: Vec<usize> = pasangan
        .iter()
        .map(|(i, j, l)| {
            let muat = satuan(pasokan[*i].ton).min(satuan(kebutuhan[*j].ton));
            tambah(*i, s + j, muat, bobot(l))
        })
        .collect();

    loop {
        let mut jarak = vec![i64::MAX; n];
        let mut lewat: Vec<Option<usize>> = vec![None; n];
        let mut antre = vec![false; n];
        let mut antrean = VecDeque::from([sumber]);
        jarak[sumber] = 0;
        while let Some(u) = antrean.pop_front() {
            antre[u] = false;
            for &e in &keluar[u] {
                let b = &busur[e];
                let baru = jarak[u] + b.biaya;
                if b.kapasitas > 0 && baru < jarak[b.ke] {
                    jarak[b.ke] = baru;
                    lewat[b.ke] = Some(e);
                    if !antre[b.ke] {
                        antre[b.ke] = true;
                        antrean.push_back(b.ke);
                    }
                }
            }
        }
        if lewat[muara].is_none() {
            break;
        }
        let mut jejak = Vec::new();
        let mut kini = muara;
        while let Some(e) = lewat[kini] {
            jejak.push(e);
            kini = busur[e ^ 1].ke;
        }
        let aliran = jejak.iter().map(|&e| busur[e].kapasitas).min().unwrap_or(0);
        if aliran <= 0 {
            break;
        }
        for e in jejak {
            busur[e].kapasitas -= aliran;
            busur[e ^ 1].kapasitas += aliran;
        }
    }

    let kirim = pasangan
        .into_iter()
        .zip(busur_pasangan)
        .map(|(p, e)| (p, busur[e ^ 1].kapasitas))
        .filter(|(_, v)| *v > 0)
        .collect();
    susun_rencana(pasokan, kebutuhan, kirim, batas.tarif_ton_km)
}

/// Nearest pair first, without looking back: what a planner does by hand.
pub fn serakah(
    pasokan: &[Posisi],
    kebutuhan: &[Posisi],
    jalur: impl Fn(&str, &str) -> Option<Jalur>,
    batas: Batas,
) -> Rencana {
    let mut pasangan = pasangan_terjangkau(pasokan, kebutuhan, &jalur, batas);
    pasangan.sort_by(|a, b| a.2.km.total_cmp(&b.2.km).then((a.0, a.1).cmp(&(b.0, b.1))));
    let mut sisa: Vec<i64> = pasokan.iter().map(|p| satuan(p.ton)).collect();
    let mut kurang: Vec<i64> = kebutuhan.iter().map(|p| satuan(p.ton)).collect();
    let mut kirim = Vec::new();
    for p in pasangan {
        let v = sisa[p.0].min(kurang[p.1]);
        if v > 0 {
            sisa[p.0] -= v;
            kurang[p.1] -= v;
            kirim.push((p, v));
        }
    }
    susun_rencana(pasokan, kebutuhan, kirim, batas.tarif_ton_km)
}

/// Cost of the greedy plan and the saving in percent; `None` when the plans move different volumes.
pub fn bandingkan(optimal: &Rencana, pembanding: &Rencana) -> Option<(i64, f64)> {
    let sebanding = (pembanding.total_volume_ton - optimal.total_volume_ton).abs() < 0.05 && pembanding.total_biaya > 0;
    sebanding.then(|| {
        let hemat = 100.0 * (pembanding.total_biaya - optimal.total_biaya) as f64 / pembanding.total_biaya as f64;
        (pembanding.total_biaya, bulat1(hemat))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(kode: &str, ton: f64) -> Posisi {
        Posisi { kode: kode.into(), ton }
    }

    const BATAS: Batas = Batas { tarif_ton_km: 1000.0, maks_jam: 0.0 };

    /// A–X is the nearest pair, but using it forces B onto a very long road.
    fn jalur(a: &str, b: &str) -> Option<Jalur> {
        let km = match (a, b) {
            ("A", "X") => 10.0,
            ("A", "Y") => 20.0,
            ("B", "X") => 30.0,
            ("B", "Y") => 100.0,
            _ => return None,
        };
        Some(Jalur { km, jam: km / 45.0 })
    }

    #[test]
    fn aliran_biaya_minimum_mengalahkan_rencana_serakah() {
        let (s, d) = ([p("A", 5.0), p("B", 5.0)], [p("X", 5.0), p("Y", 5.0)]);
        let optimal = optimalkan(&s, &d, jalur, BATAS);
        let biasa = serakah(&s, &d, jalur, BATAS);
        assert_eq!(optimal.total_biaya, 5 * (20 + 30) * 1000);
        assert_eq!(biasa.total_biaya, 5 * (10 + 100) * 1000);
        assert_eq!(optimal.total_volume_ton, 10.0);
        assert_eq!(bandingkan(&optimal, &biasa), Some((550_000, 54.5)));
        assert!(optimal.belum_terpenuhi.is_empty() && optimal.surplus_sisa.is_empty());
    }

    #[test]
    fn volume_didahulukan_dan_sisa_dilaporkan() {
        let r = optimalkan(&[p("A", 7.3)], &[p("X", 2.0), p("Y", 9.0)], jalur, BATAS);
        assert_eq!(r.total_volume_ton, 7.3);
        assert_eq!(r.belum_terpenuhi, vec![p("Y", 3.7)]);
        assert!(r.surplus_sisa.is_empty());
        // The dearest route comes first.
        assert_eq!(r.alokasi[0].tujuan_kode, "Y");
    }

    #[test]
    fn batas_jam_dan_wilayah_tak_terhubung_membatasi_rute() {
        let batas = Batas { maks_jam: 0.5, ..BATAS };
        let r = optimalkan(&[p("A", 5.0), p("B", 5.0)], &[p("X", 5.0), p("Y", 5.0)], jalur, batas);
        // Only A–X (0.22 h) and A–Y (0.44 h) stay under half an hour.
        assert!(r.alokasi.iter().all(|a| a.asal_kode == "A"));
        assert_eq!(r.surplus_sisa, vec![p("B", 5.0)]);
        let r = optimalkan(&[p("C", 5.0)], &[p("X", 5.0)], jalur, BATAS);
        assert!(r.alokasi.is_empty());
        assert_eq!(r.belum_terpenuhi, vec![p("X", 5.0)]);
    }

    #[test]
    fn varian_waktu_memilih_rute_tercepat_bukan_terpendek() {
        // A–X is shorter, but B–X is faster (e.g. a highway against a mountain road).
        let jalur = |a: &str, b: &str| match (a, b) {
            ("A", "X") => Some(Jalur { km: 50.0, jam: 4.0 }),
            ("B", "X") => Some(Jalur { km: 80.0, jam: 1.5 }),
            _ => None,
        };
        let (s, d) = ([p("A", 5.0), p("B", 5.0)], [p("X", 5.0)]);
        assert_eq!(optimalkan(&s, &d, jalur, BATAS).alokasi[0].asal_kode, "A");
        let cepat = optimalkan_waktu(&s, &d, jalur, BATAS);
        assert_eq!(cepat.alokasi.len(), 1);
        assert_eq!((cepat.alokasi[0].asal_kode.as_str(), cepat.alokasi[0].volume_ton), ("B", 5.0));
        assert_eq!(cepat.alokasi[0].biaya, 5 * 80 * 1000);
        assert_eq!(cepat.surplus_sisa, vec![p("A", 5.0)]);
    }

    #[test]
    fn pembanding_kosong_bila_volume_berbeda() {
        let a = Rencana { total_volume_ton: 10.0, total_biaya: 100, ..Rencana::default() };
        let b = Rencana { total_volume_ton: 9.0, total_biaya: 90, ..Rencana::default() };
        assert_eq!(bandingkan(&a, &b), None);
        assert_eq!(bandingkan(&Rencana::default(), &Rencana::default()), None);
    }

    #[test]
    fn pisah_posisi_membuang_derau() {
        let (s, d) = pisah_posisi(&[("A".into(), 3.0), ("B".into(), -2.0), ("C".into(), 0.01), ("D".into(), 0.0)]);
        assert_eq!((s, d), (vec![p("A", 3.0)], vec![p("B", 2.0)]));
    }

    #[test]
    fn hasil_optimal_tidak_pernah_lebih_mahal_dari_serakah() {
        // Deterministic pseudo-random instances with every pair connected.
        let mut benih = 7u64;
        let mut acak = |maks: u64| {
            benih = benih.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (benih >> 33) % maks
        };
        for _ in 0..40 {
            let s: Vec<Posisi> = (0..6).map(|i| p(&format!("S{i}"), 1.0 + acak(500) as f64 / 10.0)).collect();
            let d: Vec<Posisi> = (0..7).map(|i| p(&format!("D{i}"), 1.0 + acak(500) as f64 / 10.0)).collect();
            let km: Vec<f64> = (0..42).map(|_| 5.0 + acak(6000) as f64 / 10.0).collect();
            let jalur = |a: &str, b: &str| {
                let (i, j): (usize, usize) = (a[1..].parse().ok()?, b[1..].parse().ok()?);
                Some(Jalur { km: km[i * 7 + j], jam: 1.0 })
            };
            let (o, g) = (optimalkan(&s, &d, jalur, BATAS), serakah(&s, &d, jalur, BATAS));
            assert!((o.total_volume_ton - g.total_volume_ton).abs() < 0.05);
            assert!(o.total_biaya <= g.total_biaya, "{} > {}", o.total_biaya, g.total_biaya);
        }
    }
}

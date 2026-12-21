//! Pure geometry helpers: Valhalla polyline6, point-to-line distance, line simplification and point-in-polygon.
//! Every coordinate pair is GeoJSON order `[lng, lat]`.

use crate::Koordinat;

/// GeoJSON position `[lng, lat]`.
pub type Titik = [f64; 2];

const METER_PER_DERAJAT: f64 = 111_320.0;

impl From<Koordinat> for Titik {
    fn from(k: Koordinat) -> Self {
        [k.lng, k.lat]
    }
}

/// Decode a Valhalla `shape` (encoded polyline, 6 digits). `None` means the text is damaged.
pub fn urai_polyline6(teks: &str) -> Option<Vec<Titik>> {
    let mut hasil = Vec::with_capacity(teks.len() / 6);
    let mut bita = teks.bytes();
    let (mut lat, mut lng) = (0i64, 0i64);
    while let Some(dlat) = urai_angka(&mut bita)? {
        let dlng = urai_angka(&mut bita)??;
        lat = lat.checked_add(dlat)?;
        lng = lng.checked_add(dlng)?;
        let titik = [lng as f64 / 1e6, lat as f64 / 1e6];
        if titik[1].abs() > 90.0 || titik[0].abs() > 180.0 {
            return None;
        }
        hasil.push(titik);
    }
    Some(hasil)
}

/// Outer `None`: damaged text. Inner `None`: the text ended before a new number started.
fn urai_angka(bita: &mut std::str::Bytes<'_>) -> Option<Option<i64>> {
    let (mut nilai, mut geser) = (0i64, 0u32);
    loop {
        let Some(b) = bita.next() else {
            return if geser == 0 { Some(None) } else { None };
        };
        let b = i64::from(b).checked_sub(63).filter(|v| (0..64).contains(v))?;
        if geser > 55 {
            return None;
        }
        nilai |= (b & 0x1f) << geser;
        geser += 5;
        if b < 0x20 {
            return Some(Some(if nilai & 1 == 1 { !(nilai >> 1) } else { nilai >> 1 }));
        }
    }
}

/// Encode a line as polyline6 (used by the engine stand-in of the tests).
pub fn sandi_polyline6(garis: &[Titik]) -> String {
    let mut teks = String::new();
    let (mut lat0, mut lng0) = (0i64, 0i64);
    for t in garis {
        let (lat, lng) = ((t[1] * 1e6).round() as i64, (t[0] * 1e6).round() as i64);
        for d in [lat - lat0, lng - lng0] {
            let mut v = if d < 0 { !(d << 1) } else { d << 1 };
            while v >= 0x20 {
                teks.push(char::from((((v & 0x1f) | 0x20) + 63) as u8));
                v >>= 5;
            }
            teks.push(char::from((v + 63) as u8));
        }
        (lat0, lng0) = (lat, lng);
    }
    teks
}

/// Shortest distance (metre) from a point to a line, on a local flat projection.
/// Aceh lies near the equator and disruption radii are at most 10 km, so the projection error is negligible.
pub fn jarak_titik_ke_garis_m(p: Koordinat, garis: &[Titik]) -> f64 {
    let skala_lng = METER_PER_DERAJAT * p.lat.to_radians().cos();
    let ke_meter = |t: &Titik| [(t[0] - p.lng) * skala_lng, (t[1] - p.lat) * METER_PER_DERAJAT];
    if let [satu] = garis {
        let m = ke_meter(satu);
        return m[0].hypot(m[1]);
    }
    garis
        .windows(2)
        .map(|s| {
            let (a, b) = (ke_meter(&s[0]), ke_meter(&s[1]));
            jarak_asal_ke_segmen(a, b)
        })
        .fold(f64::INFINITY, f64::min)
}

/// Distance from the origin to segment `a`–`b`.
fn jarak_asal_ke_segmen(a: Titik, b: Titik) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let panjang2 = dx * dx + dy * dy;
    let t = if panjang2 > 0.0 { (-(a[0] * dx + a[1] * dy) / panjang2).clamp(0.0, 1.0) } else { 0.0 };
    (a[0] + t * dx).hypot(a[1] + t * dy)
}

/// Douglas–Peucker simplification; `toleransi` in degrees. Both ends are always kept.
pub fn sederhanakan_garis(garis: &[Titik], toleransi: f64) -> Vec<Titik> {
    if toleransi <= 0.0 || garis.len() < 3 {
        return garis.to_vec();
    }
    let mut simpan = vec![false; garis.len()];
    simpan[0] = true;
    simpan[garis.len() - 1] = true;
    let mut tumpukan = vec![(0usize, garis.len() - 1)];
    while let Some((awal, akhir)) = tumpukan.pop() {
        let (mut terjauh, mut idx) = (0.0f64, 0usize);
        for i in awal + 1..akhir {
            let p = garis[i];
            let geser = |t: Titik| [t[0] - p[0], t[1] - p[1]];
            let d = jarak_asal_ke_segmen(geser(garis[awal]), geser(garis[akhir]));
            if d > terjauh {
                (terjauh, idx) = (d, i);
            }
        }
        if terjauh > toleransi {
            simpan[idx] = true;
            tumpukan.push((awal, idx));
            tumpukan.push((idx, akhir));
        }
    }
    garis.iter().zip(simpan).filter_map(|(t, s)| s.then_some(*t)).collect()
}

/// Simplify a closed polygon ring. A ring that would collapse below 4 positions keeps its original shape.
pub fn sederhanakan_cincin(cincin: &[Titik], toleransi: f64) -> Vec<Titik> {
    if cincin.len() < 5 {
        return cincin.to_vec();
    }
    // Both ends of a ring are the same point: split it at the middle so the line has two real anchors.
    let tengah = cincin.len() / 2;
    let mut hasil = sederhanakan_garis(&cincin[..=tengah], toleransi);
    hasil.extend(sederhanakan_garis(&cincin[tengah..], toleransi).into_iter().skip(1));
    if hasil.len() < 4 { cincin.to_vec() } else { hasil }
}

/// Even–odd ray casting. `poligon` holds the outer ring followed by its holes.
pub fn titik_di_poligon(p: Koordinat, poligon: &[Vec<Titik>]) -> bool {
    poligon.iter().fold(false, |dalam, cincin| dalam ^ titik_di_cincin(p, cincin))
}

fn titik_di_cincin(p: Koordinat, cincin: &[Titik]) -> bool {
    let mut dalam = false;
    let Some(mut b) = cincin.last() else { return false };
    for a in cincin {
        if (a[1] > p.lat) != (b[1] > p.lat) && p.lng < (b[0] - a[0]) * (p.lat - a[1]) / (b[1] - a[1]) + a[0] {
            dalam = !dalam;
        }
        b = a;
    }
    dalam
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polyline6_mengurai_dan_menyandi_bolak_balik() {
        let garis = vec![[95.323_812, 5.548_301], [95.4, 5.2], [96.123_457, 4.140_001], [-0.5, -1.25]];
        assert_eq!(urai_polyline6(&sandi_polyline6(&garis)), Some(garis));
        assert_eq!(urai_polyline6(""), Some(vec![]));
    }

    #[test]
    fn polyline6_rusak_ditolak() {
        // An odd count of numbers, an unfinished number, and a byte outside the alphabet.
        assert_eq!(urai_polyline6("?"), None);
        assert_eq!(urai_polyline6("_p~i"), None);
        assert_eq!(urai_polyline6("\u{1}\u{2}"), None);
        // A runaway continuation must not overflow the shift.
        assert_eq!(urai_polyline6(&"~".repeat(40)), None);
        // Coordinates outside the globe.
        assert_eq!(urai_polyline6(&sandi_polyline6(&[[200.0, 5.0]])), None);
    }

    #[test]
    fn jarak_ke_garis_memakai_segmen_bukan_hanya_titik_sudut() {
        let garis = [[96.0, 5.0], [97.0, 5.0]];
        // 0.01 degree north of the middle of a 111 km segment: far from both corners, close to the line.
        let d = jarak_titik_ke_garis_m(Koordinat { lat: 5.01, lng: 96.5 }, &garis);
        assert!((d - 1113.2).abs() < 1.0, "{d}");
        // Past the end the nearest place is the corner.
        let d = jarak_titik_ke_garis_m(Koordinat { lat: 5.0, lng: 97.01 }, &garis);
        assert!((d - 1109.0).abs() < 2.0, "{d}");
        assert_eq!(jarak_titik_ke_garis_m(Koordinat { lat: 5.0, lng: 96.0 }, &[]), f64::INFINITY);
    }

    #[test]
    fn penyederhanaan_membuang_titik_segaris_dan_menjaga_belokan() {
        let garis = [[0.0, 0.0], [1.0, 0.0001], [2.0, 0.0], [2.0, 1.0]];
        assert_eq!(sederhanakan_garis(&garis, 0.01), vec![[0.0, 0.0], [2.0, 0.0], [2.0, 1.0]]);
        assert_eq!(sederhanakan_garis(&garis, 0.0).len(), 4);
    }

    #[test]
    fn cincin_tetap_tertutup_setelah_disederhanakan() {
        let cincin: Vec<Titik> = (0..=360)
            .map(|d| f64::from(d % 360).to_radians())
            .map(|r| [r.cos(), r.sin()])
            .collect();
        let hasil = sederhanakan_cincin(&cincin, 0.05);
        assert!(hasil.len() >= 4 && hasil.len() < 40, "{}", hasil.len());
        assert_eq!(hasil.first(), hasil.last());
        // A tiny island must not disappear.
        let pulau = vec![[0.0, 0.0], [0.001, 0.0], [0.001, 0.001], [0.0, 0.001], [0.0, 0.0]];
        assert_eq!(sederhanakan_cincin(&pulau, 0.5), pulau);
    }

    #[test]
    fn titik_di_poligon_memperhitungkan_lubang() {
        let luar = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [0.0, 0.0]];
        let lubang = vec![[1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0], [1.0, 1.0]];
        let p = [luar, lubang];
        assert!(titik_di_poligon(Koordinat { lat: 3.0, lng: 3.0 }, &p));
        assert!(!titik_di_poligon(Koordinat { lat: 1.5, lng: 1.5 }, &p));
        assert!(!titik_di_poligon(Koordinat { lat: 5.0, lng: 3.0 }, &p));
    }
}

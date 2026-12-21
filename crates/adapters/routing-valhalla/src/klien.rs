//! HTTP client for the Valhalla engine: routes with real geometry, distance matrices, closures as
//! `exclude_polygons`, a bounded answer cache and a circuit breaker so that a dead engine never slows a page.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spasial::geometri::{Titik, jarak_titik_ke_garis_m, urai_polyline6};
use spasial::rute::GarisRute;
use spasial::{HasilJarak, Koordinat, haversine_fallback_distance};

const TENGGAT_SAMBUNG: Duration = Duration::from_secs(1);
const TENGGAT_RUTE: Duration = Duration::from_secs(5);
const TENGGAT_MATRIKS: Duration = Duration::from_secs(9);
/// Failures in a row before the breaker opens, and how long it stays open.
const GAGAL_MAKS: u32 = 2;
const JEDA_PUTUS: Duration = Duration::from_secs(30);
/// The road network only changes with a new tile set, so an answer may live long. The cap bounds the memory.
const UMUR_CACHE: Duration = Duration::from_secs(6 * 3600);
const ISI_CACHE: usize = 96;
/// How far a point may lie from the nearest road (metre).
const JARAK_CARI_JALAN: u32 = 5000;
/// Engine answers for "these points are not connected".
const KODE_TANPA_RUTE: [i64; 3] = [170, 171, 442];

/// Circle `(lat, lng, radius_m)` that a route must avoid.
pub type Lingkaran = (f64, f64, i32);
/// Kilometres and minutes per pair, `None` when no road connects the pair.
pub type Matriks = Vec<Vec<Option<(f64, f64)>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profil {
    Truk,
    Mobil,
}

impl Profil {
    fn costing(self) -> &'static str {
        match self {
            Self::Truk => "truck",
            Self::Mobil => "auto",
        }
    }

    /// A medium distribution truck (colt diesel double). The engine default is a 22 tonne American trailer.
    ///
    /// `teliti` also searches small roads halfway, where temporary roads around broken bridges are. It is cheap for
    /// one route, but needs over 1 GB for a matrix of all regions.
    fn opsi(self, teliti: bool) -> Value {
        match self {
            Self::Truk => json!({ "truck": {
                "height": 3.2, "width": 2.2, "length": 7.0, "weight": 8.25, "axle_load": 6.0,
                "disable_hierarchy_pruning": teliti,
            }}),
            Self::Mobil => json!({ "auto": { "disable_hierarchy_pruning": teliti } }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GalatMesin {
    /// `VALHALLA_URL` is not set.
    TidakAktif,
    /// Unreachable, too slow, or the breaker is open.
    TidakMerespons,
    /// The engine works, but no road connects the points.
    TanpaRute,
}

#[derive(Debug, Clone)]
enum Jawaban {
    Rute(Arc<Vec<GarisRute>>),
    Matriks(Arc<Matriks>),
    TanpaRute,
}

#[derive(Debug, Default)]
struct Keadaan {
    gagal_beruntun: u32,
    putus_sampai: Option<Instant>,
    cache: HashMap<String, (Instant, Jawaban)>,
}

#[derive(Debug, Clone)]
pub struct ValhallaAdapter {
    pub base_url: Option<String>,
    http: reqwest::Client,
    keadaan: Arc<Mutex<Keadaan>>,
}

impl ValhallaAdapter {
    pub fn from_env() -> Self {
        let base_url = std::env::var("VALHALLA_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty());
        Self::new(base_url)
    }

    pub fn new(base_url: Option<String>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(TENGGAT_SAMBUNG)
            .timeout(TENGGAT_MATRIKS)
            .build()
            .expect("reqwest valhalla client");
        Self { base_url, http, keadaan: Arc::default() }
    }

    pub fn is_live_enabled(&self) -> bool {
        self.base_url.is_some()
    }

    fn keadaan(&self) -> MutexGuard<'_, Keadaan> {
        self.keadaan.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Convert active road disruption circles `(lat, lng, radius_m)` into closed GeoJSON octagon rings for
    /// Valhalla `exclude_polygons`. The octagon encloses the circle, so a detour never touches the closed area.
    pub fn build_exclude_polygons(disruptions: &[Lingkaran]) -> Vec<Vec<Titik>> {
        let luaran = 1.0 / (std::f64::consts::PI / 8.0).cos();
        disruptions
            .iter()
            .map(|&(lat, lng, radius_m)| {
                let r_m = f64::from(radius_m.max(50)) * luaran;
                let dlat = r_m / 111_320.0;
                let dlng = r_m / (111_320.0 * lat.to_radians().cos().abs().max(0.1));
                let mut ring: Vec<Titik> = (0..8)
                    .map(|i| f64::from(i) * std::f64::consts::TAU / 8.0)
                    .map(|sudut| [lng + dlng * sudut.cos(), lat + dlat * sudut.sin()])
                    .collect();
                ring.push(ring[0]);
                ring
            })
            .collect()
    }

    /// Fastest road first, then up to `alternatif` other roads. `hindari` are closed areas.
    pub async fn rute(
        &self,
        a: Koordinat,
        b: Koordinat,
        profil: Profil,
        hindari: &[Lingkaran],
        alternatif: u8,
    ) -> Result<Arc<Vec<GarisRute>>, GalatMesin> {
        let mut badan = json!({
            "locations": [lokasi(a), lokasi(b)],
            "costing": profil.costing(),
            "costing_options": profil.opsi(true),
            "units": "kilometers",
            "alternates": alternatif,
        });
        tambah_larangan(&mut badan, hindari);
        let jawaban = self
            .tanya("route", &badan, TENGGAT_RUTE, |v| baca_rute(v, a, b).map(|r| Jawaban::Rute(Arc::new(r))))
            .await?;
        match jawaban {
            Jawaban::Rute(r) => Ok(r),
            _ => Err(GalatMesin::TanpaRute),
        }
    }

    /// Kilometres and minutes from every `asal` to every `tujuan`.
    pub async fn matriks(
        &self,
        asal: &[Koordinat],
        tujuan: &[Koordinat],
        profil: Profil,
        hindari: &[Lingkaran],
    ) -> Result<Arc<Matriks>, GalatMesin> {
        let daftar = |t: &[Koordinat]| t.iter().map(|k| lokasi(*k)).collect::<Vec<_>>();
        let mut badan = json!({
            "sources": daftar(asal),
            "targets": daftar(tujuan),
            "costing": profil.costing(),
            "costing_options": profil.opsi(false),
            "units": "kilometers",
        });
        tambah_larangan(&mut badan, hindari);
        let ukuran = (asal.len(), tujuan.len());
        let jawaban = self
            .tanya("sources_to_targets", &badan, TENGGAT_MATRIKS, |v| {
                baca_matriks(v, ukuran).map(|m| Jawaban::Matriks(Arc::new(m)))
            })
            .await?;
        match jawaban {
            Jawaban::Matriks(m) => Ok(m),
            _ => Err(GalatMesin::TanpaRute),
        }
    }

    async fn tanya(
        &self,
        jalan: &str,
        badan: &Value,
        tenggat: Duration,
        baca: impl Fn(&Value) -> Option<Jawaban>,
    ) -> Result<Jawaban, GalatMesin> {
        let dasar = self.base_url.as_ref().ok_or(GalatMesin::TidakAktif)?;
        let kunci = format!("{jalan}{badan}");
        {
            let keadaan = self.keadaan();
            if let Some((pada, j)) = keadaan.cache.get(&kunci)
                && pada.elapsed() < UMUR_CACHE
            {
                return Ok(j.clone());
            }
            if keadaan.putus_sampai.is_some_and(|t| Instant::now() < t) {
                return Err(GalatMesin::TidakMerespons);
            }
        }
        let hasil = self.kirim(&format!("{dasar}/{jalan}"), badan, tenggat, baca).await;
        let mut keadaan = self.keadaan();
        match hasil {
            Ok(jawaban) => {
                keadaan.gagal_beruntun = 0;
                keadaan.putus_sampai = None;
                if keadaan.cache.len() >= ISI_CACHE
                    && let Some(tertua) = keadaan.cache.iter().min_by_key(|(_, (pada, _))| *pada).map(|(k, _)| k.clone())
                {
                    keadaan.cache.remove(&tertua);
                }
                keadaan.cache.insert(kunci, (Instant::now(), jawaban.clone()));
                Ok(jawaban)
            }
            Err(sebab) => {
                keadaan.gagal_beruntun += 1;
                if keadaan.gagal_beruntun >= GAGAL_MAKS {
                    keadaan.putus_sampai = Some(Instant::now() + JEDA_PUTUS);
                }
                tracing::warn!(jalan, sebab, gagal_beruntun = keadaan.gagal_beruntun, "mesin rute gagal menjawab");
                Err(GalatMesin::TidakMerespons)
            }
        }
    }

    /// `Err` holds the technical cause for the log.
    async fn kirim(
        &self,
        url: &str,
        badan: &Value,
        tenggat: Duration,
        baca: impl Fn(&Value) -> Option<Jawaban>,
    ) -> Result<Jawaban, String> {
        let resp = self.http.post(url).timeout(tenggat).json(badan).send().await.map_err(|e| e.to_string())?;
        let status = resp.status();
        let isi: Value = resp.json().await.map_err(|e| format!("HTTP {status}: {e}"))?;
        if status.is_success() {
            return baca(&isi).ok_or_else(|| "bentuk jawaban tidak dikenali".to_string());
        }
        match isi["error_code"].as_i64() {
            Some(kode) if KODE_TANPA_RUTE.contains(&kode) => Ok(Jawaban::TanpaRute),
            _ => Err(format!("HTTP {status}: {isi}")),
        }
    }

    /// Distance only, with the haversine estimate when the engine cannot answer.
    pub async fn compute_distance_async(&self, a: Koordinat, b: Koordinat, disruptions: &[Lingkaran]) -> HasilJarak {
        match self.rute(a, b, Profil::Truk, disruptions, 0).await {
            Ok(r) if !r.is_empty() => HasilJarak {
                jarak_km: (r[0].km * 100.0).round() / 100.0,
                durasi_menit: (r[0].menit * 10.0).round() / 10.0,
                sumber: "valhalla".into(),
            },
            _ => haversine_fallback_distance(a, b),
        }
    }
}

fn lokasi(k: Koordinat) -> Value {
    let bulat = |v: f64| (v * 1e5).round() / 1e5;
    json!({ "lat": bulat(k.lat), "lon": bulat(k.lng), "search_cutoff": JARAK_CARI_JALAN })
}

fn tambah_larangan(badan: &mut Value, hindari: &[Lingkaran]) {
    if !hindari.is_empty() {
        badan["exclude_polygons"] = json!(ValhallaAdapter::build_exclude_polygons(hindari));
    }
}

fn baca_rute(v: &Value, a: Koordinat, b: Koordinat) -> Option<Vec<GarisRute>> {
    let mut hasil = vec![baca_perjalanan(&v["trip"], a, b)?];
    for lain in v["alternates"].as_array().into_iter().flatten() {
        hasil.extend(baca_perjalanan(&lain["trip"], a, b));
    }
    Some(hasil)
}

fn baca_perjalanan(trip: &Value, a: Koordinat, b: Koordinat) -> Option<GarisRute> {
    let ringkas = &trip["summary"];
    let (km, detik) = (ringkas["length"].as_f64()?, ringkas["time"].as_f64()?);
    let mut koordinat = Vec::new();
    let mut nama: Vec<(String, f64)> = Vec::new();
    for leg in trip["legs"].as_array().into_iter().flatten() {
        koordinat.extend(leg["shape"].as_str().and_then(urai_polyline6)?);
        for m in leg["maneuvers"].as_array().into_iter().flatten() {
            let panjang = m["length"].as_f64().unwrap_or(0.0);
            // A bare number is a route number, not a name that a reader knows.
            let mut nama_jalan = m["street_names"].as_array().into_iter().flatten().filter_map(Value::as_str);
            if let Some(n) = nama_jalan.find(|n| n.chars().any(char::is_alphabetic)) {
                match nama.iter_mut().find(|(ada, _)| ada == n) {
                    Some((_, p)) => *p += panjang,
                    None => nama.push((n.to_string(), panjang)),
                }
            }
        }
    }
    let ujung = |k: Koordinat, t: Option<&Titik>| t.map(|t| jarak_titik_ke_garis_m(k, &[*t]));
    Some(GarisRute {
        km,
        menit: detik / 60.0,
        ringkasan: ringkas_jalan(nama),
        snap_asal_m: ujung(a, koordinat.first()),
        snap_tujuan_m: ujung(b, koordinat.last()),
        koordinat,
    })
}

/// The three roads with the most kilometres, in driving order.
fn ringkas_jalan(nama: Vec<(String, f64)>) -> String {
    let mut panjang: Vec<f64> = nama.iter().map(|(_, p)| *p).collect();
    panjang.sort_by(|a, b| b.total_cmp(a));
    let ambang = panjang.get(2).copied().unwrap_or(0.0);
    let pilihan: Vec<String> = nama.into_iter().filter(|(_, p)| *p >= ambang).take(3).map(|(n, _)| n).collect();
    if pilihan.is_empty() { "Jalan tanpa nama di OSM".to_string() } else { pilihan.join(" → ") }
}

fn baca_matriks(v: &Value, (baris, kolom): (usize, usize)) -> Option<Matriks> {
    let mut hasil = vec![vec![None; kolom]; baris];
    let isi = v["sources_to_targets"].as_array()?;
    for sel in isi.iter().filter_map(Value::as_array).flatten() {
        let (i, j) = (sel["from_index"].as_u64()? as usize, sel["to_index"].as_u64()? as usize);
        let tempat = hasil.get_mut(i)?.get_mut(j)?;
        if let (Some(km), Some(detik)) = (sel["distance"].as_f64(), sel["time"].as_f64()) {
            *tempat = Some((km, detik / 60.0));
        }
    }
    Some(hasil)
}

#[cfg(test)]
mod tests {
    use super::*;
    use spasial::geometri::sandi_polyline6;

    const A: Koordinat = Koordinat { lat: 5.55, lng: 95.32 };
    const B: Koordinat = Koordinat { lat: 5.18, lng: 97.14 };

    #[test]
    fn poligon_larangan_tertutup_dan_menutup_seluruh_lingkaran() {
        let polys = ValhallaAdapter::build_exclude_polygons(&[(5.55, 95.32, 500)]);
        assert_eq!((polys.len(), polys[0].len()), (1, 9));
        assert_eq!(polys[0][0], polys[0][8]);
        // The nearest edge of the octagon lies on the circle, never inside it.
        let d = jarak_titik_ke_garis_m(A, &polys[0]);
        assert!((499.9..501.0).contains(&d), "{d}");
    }

    #[test]
    fn jawaban_rute_dibaca_beserta_alternatif_dan_nama_jalan() {
        let bentuk = sandi_polyline6(&[[95.3201, 5.5503], [96.2, 5.4], [97.1402, 5.1799]]);
        let perjalanan = |km: f64| {
            json!({ "summary": { "length": km, "time": km * 90.0 }, "legs": [{ "shape": bentuk, "maneuvers": [
                { "street_names": ["Jalan Kecil"], "length": 0.2 },
                { "street_names": ["1", "Jalan Lintas Sumatra"], "length": 200.0 },
                { "street_names": ["1"], "length": 90.0 },
                { "length": 9.0 },
                { "street_names": ["Jalan Merdeka"], "length": 3.0 },
                { "street_names": ["Jalan Darussalam"], "length": 1.0 },
                { "street_names": ["Jalan Lintas Sumatra"], "length": 40.0 },
            ]}] })
        };
        let v = json!({ "trip": perjalanan(271.3), "alternates": [{ "trip": perjalanan(301.0) }, { "trip": {} }] });
        let r = baca_rute(&v, A, B).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].km, r[0].menit.round()), (271.3, 407.0));
        assert_eq!(r[0].ringkasan, "Jalan Lintas Sumatra → Jalan Merdeka → Jalan Darussalam");
        assert_eq!(r[0].koordinat.len(), 3);
        assert!(r[0].snap_asal_m.unwrap() < 50.0);
        assert_eq!(baca_rute(&json!({ "trip": { "summary": {} } }), A, B), None);
    }

    #[test]
    fn matriks_membedakan_pasangan_tanpa_jalan() {
        let v = json!({ "sources_to_targets": [[
            { "from_index": 0, "to_index": 0, "distance": 0.0, "time": 0 },
            { "from_index": 0, "to_index": 1, "distance": null, "time": null },
        ]] });
        assert_eq!(baca_matriks(&v, (1, 2)), Some(vec![vec![Some((0.0, 0.0)), None]]));
        // An index outside the asked size is a damaged answer.
        assert_eq!(baca_matriks(&v, (1, 1)), None);
    }
}

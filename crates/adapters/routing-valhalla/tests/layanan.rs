//! Trip service against a stand-in for the Valhalla engine (real HTTP, no road data).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use routing_valhalla::{JaringanLaut, Moda, PermintaanRute, Profil, StatusMesin, TitikBernama, ValhallaAdapter};
use serde_json::{Value, json};
use spasial::feri::{Pelabuhan, Penyeberangan};
use spasial::geometri::sandi_polyline6;
use spasial::rute::{GangguanAktif, StatusAlternatif, SumberRute};
use spasial::{Koordinat, haversine_km};

/// How the stand-in answers a request that carries closures.
#[derive(Clone, Copy, PartialEq)]
enum Memutar {
    Bisa,
    Buntu,
    Galat,
}

#[derive(Clone)]
struct Mesin {
    memutar: Memutar,
    selalu_galat: bool,
    panggilan: Arc<AtomicUsize>,
}

type Jawab = (StatusCode, Json<Value>);

fn titik(v: &Value) -> Koordinat {
    Koordinat { lat: v["lat"].as_f64().unwrap(), lng: v["lon"].as_f64().unwrap() }
}

fn galat(kode: i64) -> Jawab {
    (StatusCode::BAD_REQUEST, Json(json!({ "error_code": kode, "error": "uji" })))
}

async fn rute(State(m): State<Mesin>, Json(b): Json<Value>) -> Jawab {
    m.panggilan.fetch_add(1, Ordering::SeqCst);
    if m.selalu_galat {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "rusak" })));
    }
    let (a, z) = (titik(&b["locations"][0]), titik(&b["locations"][1]));
    let memutar = b.get("exclude_polygons").is_some();
    if memutar && m.memutar != Memutar::Bisa {
        return if m.memutar == Memutar::Buntu { galat(442) } else { (StatusCode::BAD_GATEWAY, Json(json!({}))) };
    }
    // The detour bends 0.4 degree away from the direct road.
    let geser = if memutar { 0.4 } else { 0.0 };
    let tengah = Koordinat { lat: (a.lat + z.lat) / 2.0 + geser, lng: (a.lng + z.lng) / 2.0 + geser };
    let km = haversine_km(a, tengah) + haversine_km(tengah, z);
    let bentuk = sandi_polyline6(&[[a.lng, a.lat], [tengah.lng, tengah.lat], [z.lng, z.lat]]);
    let jalan = if memutar { "Jalan Pengganti" } else { "Jalan Lintas" };
    (
        StatusCode::OK,
        Json(json!({ "trip": {
            "summary": { "length": km, "time": km * 72.0 },
            "legs": [{ "shape": bentuk, "maneuvers": [{ "street_names": [jalan], "length": km }] }],
        }})),
    )
}

async fn matriks(State(m): State<Mesin>, Json(b): Json<Value>) -> Jawab {
    m.panggilan.fetch_add(1, Ordering::SeqCst);
    if m.selalu_galat {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "rusak" })));
    }
    let ambil = |k: &str| b[k].as_array().unwrap().iter().map(titik).collect::<Vec<_>>();
    let (dari, ke) = (ambil("sources"), ambil("targets"));
    let tutup = b.get("exclude_polygons").map(|p| Koordinat { lng: p[0][0][0].as_f64().unwrap(), lat: p[0][0][1].as_f64().unwrap() });
    let baris: Vec<Value> = dari
        .iter()
        .enumerate()
        .map(|(i, a)| {
            ke.iter()
                .enumerate()
                .map(|(j, z)| {
                    // A place within 20 km of a closure cannot be reached at all.
                    let putus = i != j && tutup.is_some_and(|t| haversine_km(t, *a) < 20.0 || haversine_km(t, *z) < 20.0);
                    let km = haversine_km(*a, *z);
                    if putus {
                        json!({ "from_index": i, "to_index": j, "distance": null, "time": null })
                    } else {
                        json!({ "from_index": i, "to_index": j, "distance": km, "time": km * 72.0 })
                    }
                })
                .collect()
        })
        .collect();
    (StatusCode::OK, Json(json!({ "sources_to_targets": baris })))
}

async fn nyalakan(memutar: Memutar, selalu_galat: bool) -> (ValhallaAdapter, Arc<AtomicUsize>) {
    let panggilan = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/route", post(rute))
        .route("/sources_to_targets", post(matriks))
        .with_state(Mesin { memutar, selalu_galat, panggilan: panggilan.clone() });
    let telinga = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = telinga.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(telinga, app).await.unwrap() });
    (ValhallaAdapter::new(Some(format!("http://{alamat}"))), panggilan)
}

fn tempat(nama: &str, lat: f64, lng: f64) -> TitikBernama {
    TitikBernama { nama: nama.into(), titik: Koordinat { lat, lng } }
}

fn banda_aceh() -> TitikBernama {
    tempat("Banda Aceh", 5.55, 95.32)
}

fn meulaboh() -> TitikBernama {
    tempat("Meulaboh", 4.14, 96.13)
}

fn sinabang() -> TitikBernama {
    tempat("Simeulue", 2.50, 96.36)
}

fn pelabuhan() -> Vec<Pelabuhan> {
    [
        ("ULEE_LHEUE", "Ulee Lheue", 5.565, 95.29),
        ("BALOHAN", "Balohan", 5.834, 95.38),
        ("LABUHAN_HAJI", "Labuhan Haji", 3.54, 97.0),
        ("MEULABOH", "Meulaboh", 4.13, 96.12),
        ("SINABANG", "Sinabang", 2.47, 96.39),
    ]
    .map(|(kode, nama, lat, lng)| Pelabuhan { kode: kode.into(), nama: nama.into(), lat, lng })
    .into()
}

fn lintas(asal: &str, tujuan: &str, km: f64, layar: f64) -> Penyeberangan {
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
        frekuensi_harian: 0.5,
        kolom_estimasi: vec!["waktu_tunggu_menit".into()],
        sumber: "https://contoh.test".into(),
        keterangan: String::new(),
        jejak: vec![],
    }
}

fn semua_lintas() -> Vec<Penyeberangan> {
    vec![
        lintas("ULEE_LHEUE", "BALOHAN", 33.3, 120.0),
        lintas("LABUHAN_HAJI", "SINABANG", 148.2, 540.0),
        lintas("MEULABOH", "SINABANG", 222.2, 560.0),
    ]
}

fn tutup(lat: f64, lng: f64) -> GangguanAktif {
    GangguanAktif {
        id: "g1".into(),
        kode: "GJ-1".into(),
        judul: "Longsor Geurutee".into(),
        jenis: "LONGSOR".into(),
        tingkat: "TUTUP_TOTAL".into(),
        kabupaten_kode: Some("1116".into()),
        kabupaten_nama: Some("Aceh Jaya".into()),
        ruas_jalan: "Jalan Lintas Barat".into(),
        lat,
        lng,
        radius_m: 1000,
        keterangan: String::new(),
        aktif: true,
        mulai: None,
        perkiraan_selesai: None,
    }
}

struct Bahan {
    pelabuhan: Vec<Pelabuhan>,
    lintas: Vec<Penyeberangan>,
}

impl Bahan {
    fn baru() -> Self {
        Self { pelabuhan: pelabuhan(), lintas: semua_lintas() }
    }

    fn laut(&self) -> JaringanLaut<'_> {
        JaringanLaut { pelabuhan: &self.pelabuhan, lintas: &self.lintas }
    }

    fn minta<'a>(&'a self, asal: &'a TitikBernama, tujuan: &'a TitikBernama, gangguan: &'a [GangguanAktif]) -> PermintaanRute<'a> {
        PermintaanRute { asal, tujuan, profil: Profil::Truk, faktor: 1.3, gangguan, laut: self.laut(), alternatif: 2 }
    }
}

#[tokio::test]
async fn jalan_terbuka_memakai_geometri_mesin_dan_cache() {
    let (mesin, panggilan) = nyalakan(Memutar::Bisa, false).await;
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), meulaboh());
    let h = mesin.hitung(&bahan.minta(&a, &b, &[])).await;
    assert_eq!((h.moda, h.sumber_rute, h.status_mesin), (Moda::Darat, SumberRute::Valhalla, StatusMesin::Terhubung));
    assert_eq!(h.rute_utama.as_ref().unwrap().ringkasan_jalan, "Jalan Lintas");
    assert!(!h.jalur_utama_diblokir && h.rute_terdampak.is_none());
    assert_eq!(h.segmen.len(), 1);
    assert_eq!(h.rincian_waktu.total_menit, h.menit_tempuh.unwrap());
    mesin.hitung(&bahan.minta(&a, &b, &[])).await;
    assert_eq!(panggilan.load(Ordering::SeqCst), 1, "the second answer must come from the cache");
}

#[tokio::test]
async fn jalan_tertutup_memberi_terdampak_dan_alternatif() {
    let (mesin, _) = nyalakan(Memutar::Bisa, false).await;
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), meulaboh());
    // Halfway on the direct road.
    let g = [tutup(4.845, 95.725)];
    let h = mesin.hitung(&bahan.minta(&a, &b, &g)).await;
    assert!(h.jalur_utama_diblokir);
    assert_eq!(h.status_alternatif, StatusAlternatif::Tersedia);
    let (t, l) = (h.rute_terdampak.unwrap(), h.rute_alternatif.unwrap());
    assert_eq!((t.tipe, l.tipe, l.ringkasan_jalan.as_str()), ("Jalur Terdampak", "Jalur Pengalihan", "Jalan Pengganti"));
    assert!(h.delta_km.unwrap() > 0.0 && h.delta_menit.unwrap() > 0);
    assert!((l.jarak_km - t.jarak_km - h.delta_km.unwrap()).abs() < 0.11);
    assert_eq!(h.alasan_dampak.as_deref(), Some("Longsor Geurutee di Jalan Lintas Barat (longsor, tutup total)"));
    assert_eq!(h.gangguan_terkait[0].kode, "GJ-1");
    assert!(h.segmen[0].dialihkan);
}

#[tokio::test]
async fn tanpa_pengalihan_dikatakan_terus_terang() {
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), meulaboh());
    let g = [tutup(4.845, 95.725)];
    for (sikap, harap) in [(Memutar::Buntu, StatusAlternatif::TidakAda), (Memutar::Galat, StatusAlternatif::GagalDihitung)] {
        let (mesin, _) = nyalakan(sikap, false).await;
        let h = mesin.hitung(&bahan.minta(&a, &b, &g)).await;
        assert_eq!(h.status_alternatif, harap);
        assert!(h.rute.is_empty() && h.rute_alternatif.is_none() && h.pesan_alternatif.is_some());
        assert!(h.segmen[0].terblokir);
        // The closed road is still shown.
        assert_eq!(h.rute_terdampak.unwrap().ringkasan_jalan, "Jalan Lintas");
    }
}

#[tokio::test]
async fn mesin_rusak_menjadi_estimasi_dan_sekring_memutus() {
    let (mesin, panggilan) = nyalakan(Memutar::Bisa, true).await;
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), meulaboh());
    for _ in 0..5 {
        let h = mesin.hitung(&bahan.minta(&a, &b, &[tutup(4.845, 95.725)])).await;
        assert_eq!((h.sumber_rute, h.status_mesin), (SumberRute::Estimasi, StatusMesin::TidakMerespons));
        assert_eq!(h.rute[0].geometry.coordinates.len(), 2, "an estimate is a straight line");
        assert!(!h.jalur_utama_diblokir && h.gangguan_terkait.is_empty());
        assert!(h.keterangan_sumber.contains("estimasi"));
    }
    assert_eq!(panggilan.load(Ordering::SeqCst), 2, "the open breaker must stop further calls");
}

#[tokio::test]
async fn mesin_tidak_aktif_tetap_menjawab() {
    let mesin = ValhallaAdapter::new(None);
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), sinabang());
    let h = mesin.hitung(&bahan.minta(&a, &b, &[])).await;
    assert_eq!((h.moda, h.sumber_rute, h.status_mesin), (Moda::Multimoda, SumberRute::Estimasi, StatusMesin::TidakAktif));
    // The sea leg keeps its real data, only the roads are estimates.
    let sumber: Vec<_> = h.segmen.iter().map(|s| s.sumber).collect();
    assert_eq!(sumber, ["ESTIMASI_HAVERSINE", "DATA_PENYEBERANGAN", "ESTIMASI_HAVERSINE"]);
}

#[tokio::test]
async fn antar_pulau_menyusun_darat_laut_darat() {
    let (mesin, _) = nyalakan(Memutar::Bisa, false).await;
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), tempat("Sabang", 5.89, 95.32));
    let h = mesin.hitung(&bahan.minta(&a, &b, &[])).await;
    let moda: Vec<_> = h.segmen.iter().map(|s| s.moda).collect();
    assert_eq!(moda, [Moda::Darat, Moda::Laut, Moda::Darat]);
    assert_eq!((h.segmen[1].dari.as_str(), h.segmen[1].ke.as_str()), ("Ulee Lheue", "Balohan"));
    let r = h.rincian_waktu;
    assert_eq!((r.tunggu_menit, r.layar_menit, r.bongkar_muat_menit), (60, 120, 45));
    assert_eq!(r.total_menit, r.darat_asal_menit + 225 + r.darat_tujuan_menit);
    assert_eq!(Some(r.total_menit), h.menit_tempuh);
    let laut = h.segmen[1].penyeberangan.as_ref().unwrap();
    assert_eq!((laut.jeda_jadwal_jam, laut.kolom_estimasi.len()), (48.0, 1));
    let km: f64 = h.segmen.iter().map(|s| s.jarak_km).sum();
    assert!((km - h.jarak_jalan_km.unwrap()).abs() < 0.11);
    // On the way back the ship sails the other direction.
    let p = mesin.hitung(&bahan.minta(&b, &a, &[])).await;
    assert_eq!(p.segmen[1].dari, "Balohan");
    assert_eq!(p.segmen[1].geometry.coordinates[0], [95.38, 5.834]);
}

#[tokio::test]
async fn pelabuhan_yang_terputus_diganti_pelabuhan_lain() {
    let (mesin, _) = nyalakan(Memutar::Buntu, false).await;
    let (bahan, a, b) = (Bahan::baru(), tempat("Tapaktuan", 3.75, 96.72), sinabang());
    let normal = mesin.hitung(&bahan.minta(&a, &b, &[])).await;
    assert_eq!(normal.segmen[1].dari, "Labuhan Haji");
    // Close the road at Labuhan Haji; the stand-in knows no detour, so Meulaboh takes over.
    let g = [tutup(3.56, 96.97)];
    let h = mesin.hitung(&bahan.minta(&a, &b, &g)).await;
    assert!(h.jalur_utama_diblokir);
    assert_eq!(h.segmen[1].dari, "Meulaboh");
    assert_eq!(h.status_alternatif, StatusAlternatif::Tersedia);
    assert!(h.rute_terdampak.unwrap().ringkasan_jalan.contains("Labuhan Haji"));
    assert!(h.rute_alternatif.unwrap().ringkasan_jalan.contains("Meulaboh"));
    assert!(h.delta_menit.unwrap() > 0);
}

#[tokio::test]
async fn pulau_tanpa_lintas_tidak_dikarang() {
    let (mesin, _) = nyalakan(Memutar::Bisa, false).await;
    let (bahan, a, b) = (Bahan::baru(), banda_aceh(), tempat("Pulau Balai", 2.31, 97.40));
    let h = mesin.hitung(&bahan.minta(&a, &b, &[])).await;
    assert!(h.rute.is_empty() && h.segmen.is_empty() && h.menit_tempuh.is_none());
    assert!(h.keterangan_sumber.contains("Pulau Banyak"));
}

#[tokio::test]
async fn jarak_wilayah_memakai_kapal_hanya_bila_perlu() {
    let (mesin, panggilan) = nyalakan(Memutar::Bisa, false).await;
    let bahan = Bahan::baru();
    let wilayah = [
        ("1171".to_string(), banda_aceh().titik),
        ("1107".to_string(), meulaboh().titik),
        ("1101".to_string(), sinabang().titik),
        ("1199".to_string(), Koordinat { lat: 2.31, lng: 97.40 }),
    ];
    let h = mesin.jarak_wilayah(&wilayah, 1.35, &[], bahan.laut()).await;
    assert_eq!(h.status_mesin, StatusMesin::Terhubung);
    let darat = h.jalur("1171", "1107").unwrap();
    assert!((darat.km - haversine_km(wilayah[0].1, wilayah[1].1)).abs() < 0.01);
    assert!(!h.lewat_laut("1171", "1107") && h.lewat_laut("1107", "1101"));
    let laut = h.jalur("1107", "1101").unwrap();
    assert!(laut.km > 222.2 && laut.jam > 11.0, "{laut:?}");
    assert_eq!(h.jalur("1171", "1199"), None, "no crossing reaches this island");
    assert_eq!(h.jalur("1171", "9999"), None);
    // The mainland and Simeulue with its port; one place alone needs no table.
    assert_eq!(panggilan.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn fasilitas_terdekat_hanya_di_pulau_yang_sama() {
    let (mesin, _) = nyalakan(Memutar::Bisa, false).await;
    let kandidat = [
        sinabang().titik,
        meulaboh().titik,
        Koordinat { lat: 5.56, lng: 95.33 },
        Koordinat { lat: 5.89, lng: 95.32 },
        Koordinat { lat: 5.38, lng: 95.96 },
        Koordinat { lat: 5.18, lng: 97.14 },
    ];
    let h = mesin.terdekat(banda_aceh().titik, &kandidat, Profil::Truk, 1.3).await;
    assert_eq!(h.iter().map(|x| x.0).collect::<Vec<_>>(), [2, 4, 1]);
    assert!(mesin.terdekat(banda_aceh().titik, &[], Profil::Truk, 1.3).await.is_empty());
}

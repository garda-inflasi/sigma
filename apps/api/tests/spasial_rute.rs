//! `/v1/spasial/*` over HTTP with a stand-in for the Valhalla engine: real road lines, detours around road
//! disruptions, trips with a ferry, the distribution plan, and the honest estimate when the engine is off.
//! Needs `TEST_DATABASE_URL` with all migrations applied.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::body::{Body, to_bytes};
use axum::routing::post;
use axum::{Json, Router};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use postgres_primary::{PgConfig, PgOps1116, connect_pool};
use routing_valhalla::ValhallaAdapter;
use serde_json::{Value, json};
use spasial::geometri::sandi_polyline6;
use spasial::{Koordinat, haversine_km};
use sqlx::PgPool;
use tokio::sync::Mutex;
use tower::ServiceExt;

/// Active disruptions change the answer of every other test, so the tests take turns.
static GILIRAN: Mutex<()> = Mutex::const_new(());

fn titik(v: &Value) -> Koordinat {
    Koordinat { lat: v["lat"].as_f64().unwrap(), lng: v["lon"].as_f64().unwrap() }
}

/// Every road runs along the direct line, or 0.4 degree beside it when a closure is sent.
async fn mesin_uji() -> ValhallaAdapter {
    let rute = |Json(b): Json<Value>| async move {
        let (a, z) = (titik(&b["locations"][0]), titik(&b["locations"][1]));
        let geser = if b.get("exclude_polygons").is_some() { 0.4 } else { 0.0 };
        let tengah = Koordinat { lat: (a.lat + z.lat) / 2.0 + geser, lng: (a.lng + z.lng) / 2.0 + geser };
        let km = haversine_km(a, tengah) + haversine_km(tengah, z);
        Json(json!({ "trip": { "summary": { "length": km, "time": km * 72.0 }, "legs": [{
            "shape": sandi_polyline6(&[[a.lng, a.lat], [tengah.lng, tengah.lat], [z.lng, z.lat]]),
            "maneuvers": [{ "street_names": ["Jalan Lintas"], "length": km }],
        }]}}))
    };
    let matriks = |Json(b): Json<Value>| async move {
        let ambil = |k: &str| b[k].as_array().unwrap().iter().map(titik).collect::<Vec<_>>();
        let (dari, ke) = (ambil("sources"), ambil("targets"));
        let sel = |i: usize, j: usize| {
            let km = haversine_km(dari[i], ke[j]);
            json!({ "from_index": i, "to_index": j, "distance": km, "time": km * 72.0 })
        };
        let isi: Vec<Vec<Value>> = (0..dari.len()).map(|i| (0..ke.len()).map(|j| sel(i, j)).collect()).collect();
        Json(json!({ "sources_to_targets": isi }))
    };
    let app = Router::new().route("/route", post(rute)).route("/sources_to_targets", post(matriks));
    let telinga = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = telinga.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(telinga, app).await.unwrap() });
    ValhallaAdapter::new(Some(format!("http://{alamat}")))
}

struct Uji {
    app: Router,
    pool: PgPool,
    pengguna: String,
}

impl Uji {
    async fn siapkan(mesin: ValhallaAdapter) -> Option<Self> {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("SKIP: TEST_DATABASE_URL not set");
            return None;
        };
        let pool = connect_pool(&PgConfig::new(&url)).await.expect("koneksi basis data uji");
        let pengguna = sqlx::query_scalar("SELECT id::text FROM pengguna ORDER BY id LIMIT 1").fetch_one(&pool).await.unwrap();
        let deps = G1LiveDeps {
            ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
            valhalla: Some(Arc::new(mesin)),
            ..G1LiveDeps::default()
        };
        let app = build_live_router(AdminAccessConfig::default(), None, deps, None, 1000).unwrap();
        Some(Self { app, pool, pengguna })
    }

    /// Request in the staging data environment: the balances of the dev copy are seed rows, which production
    /// reads leave out.
    async fn minta(&self, metode: &str, alamat: &str, badan: Option<Value>, izin: &[&str]) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(metode)
            .uri(alamat)
            .header("content-type", "application/json")
            .header("x-garda-data-env", "staging")
            .body(badan.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        req.extensions_mut().insert(Principal {
            user_id: self.pengguna.clone(),
            role: "ADMIN_SISTEM".into(),
            permissions: izin.iter().map(|s| (*s).to_string()).collect(),
            session_id: Some("s-spasial".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: chrono::Utc::now(),
        });
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let isi = to_bytes(resp.into_body(), 32 * 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice(&isi).unwrap_or_default())
    }

    /// `data` of a successful GET.
    async fn ambil(&self, alamat: &str) -> Value {
        let (status, isi) = self.minta("GET", alamat, None, &["spasial.lihat"]).await;
        assert_eq!(status, StatusCode::OK, "{alamat}: {isi}");
        isi["data"].clone()
    }
}

const BNA_MBO: &str = "/v1/spasial/jarak?asal_lat=5.55&asal_lng=95.32&tujuan_lat=4.14&tujuan_lng=96.13&profil=truck";

#[tokio::test]
async fn gangguan_jalan_mengalihkan_rute_dan_dapat_dicabut() {
    let _giliran = GILIRAN.lock().await;
    let Some(u) = Uji::siapkan(mesin_uji().await).await else { return };
    let kelola = &["logistik.kelola"];

    let j = u.ambil(BNA_MBO).await;
    assert_eq!((&j["sumber_rute"], &j["moda"]), (&json!("VALHALLA_OSM"), &json!("DARAT")));
    assert_eq!(j["jalur_utama_diblokir"], false);
    assert_eq!(j["rute_utama"]["geometry"]["type"], "LineString");
    assert_eq!((&j["rute_diblokir"], &j["status_alternatif"]), (&Value::Null, &json!("TIDAK_PERLU")));
    assert!(j["pasar_terdekat"].as_array().unwrap().len() <= 3 && j["cold_storage_terdekat"].is_array());

    // The middle of the direct road, in the form the web sends.
    let badan = json!({
        "judul": "Longsor uji", "jenis": "LONGSOR", "tingkat": "TUTUP_TOTAL", "ruas_jalan": "Jalan Lintas km 120",
        "lat": 4.845, "lng": 95.725, "radius_m": 450, "keterangan": "",
    });
    let (status, buat) = u.minta("POST", "/v1/spasial/gangguan-jalan", Some(badan), kelola).await;
    assert_eq!(status, StatusCode::CREATED, "{buat}");
    let id = buat["data"]["id"].as_str().unwrap().to_string();
    assert!(buat["data"]["kode"].as_str().unwrap().starts_with("GJ-"));

    let aktif = u.ambil("/v1/spasial/gangguan-jalan?aktif=true").await;
    let baris = aktif.as_array().unwrap().iter().find(|g| g["id"] == json!(id)).unwrap();
    assert!(baris["kabupaten_nama"].is_string() && baris["mulai"].is_string() && baris["ruas_jalan"].is_string());

    let j = u.ambil(BNA_MBO).await;
    assert_eq!(j["jalur_utama_diblokir"], true);
    assert_eq!(j["rute_terdampak"]["tipe"], "Jalur Terdampak");
    assert_eq!(j["rute_diblokir"], j["rute_terdampak"]);
    assert_eq!((&j["rute_alternatif"]["tipe"], &j["status_alternatif"]), (&json!("Jalur Pengalihan"), &json!("TERSEDIA")));
    assert!(j["delta_km"].as_f64().unwrap() > 0.0 && j["delta_menit"].as_i64().unwrap() > 0);
    assert!(j["alasan_dampak"].as_str().unwrap().contains("Longsor uji di Jalan Lintas km 120"));
    assert_eq!(j["gangguan_terkait"][0]["id"], json!(id));

    let alamat = format!("/v1/spasial/gangguan-jalan/{id}");
    let (status, ubah) = u.minta("PATCH", &alamat, Some(json!({ "aktif": false })), kelola).await;
    assert_eq!((status, &ubah["data"]), (StatusCode::OK, &json!({ "id": id, "updated": true })));
    assert_eq!(u.ambil(BNA_MBO).await["jalur_utama_diblokir"], false);

    let (status, _) = u.minta("PATCH", &alamat, Some(json!({ "radius_m": 20 })), kelola).await;
    assert!(status.is_client_error());
    let (status, hapus) = u.minta("DELETE", &alamat, None, kelola).await;
    assert_eq!((status, &hapus["data"]), (StatusCode::OK, &json!({ "id": id, "deleted": true })));
    assert_eq!(u.minta("DELETE", &alamat, None, kelola).await.0, StatusCode::NOT_FOUND);

    let audit: Vec<String> = sqlx::query_scalar("SELECT aksi FROM audit_log WHERE entitas_id = $1 ORDER BY id")
        .bind(&id)
        .fetch_all(&u.pool)
        .await
        .unwrap();
    assert_eq!(audit, ["TAMBAH_GANGGUAN_JALAN", "UBAH_GANGGUAN_JALAN", "HAPUS_GANGGUAN_JALAN"]);
}

#[tokio::test]
async fn beda_pulau_memakai_kapal_dengan_rincian_waktu() {
    let _giliran = GILIRAN.lock().await;
    let Some(u) = Uji::siapkan(mesin_uji().await).await else { return };
    let j = u.ambil("/v1/spasial/jarak?asal_kode=1171&tujuan_kode=1172").await;
    assert_eq!(j["moda"], "MULTIMODA");
    let moda: Vec<&str> = j["segmen"].as_array().unwrap().iter().map(|s| s["moda"].as_str().unwrap()).collect();
    assert_eq!(moda, ["DARAT", "LAUT", "DARAT"]);
    let laut = &j["segmen"][1];
    assert_eq!((&laut["sumber"], &laut["jarak_km"]), (&json!("DATA_PENYEBERANGAN"), &json!(33.3)));
    assert!(laut["geometry"]["coordinates"].as_array().unwrap().len() > 2);
    let kapal = &laut["penyeberangan"];
    assert!(kapal["sumber"].as_str().unwrap().starts_with("https://"));
    assert!(kapal["kolom_estimasi"].as_array().unwrap().contains(&json!("waktu_tunggu_pelabuhan_menit")));

    let r = &j["rincian_waktu"];
    let menit = |k: &str| r[k].as_i64().unwrap();
    assert_eq!((menit("tunggu_menit"), menit("layar_menit"), menit("bongkar_muat_menit")), (60, 120, 60));
    let jumlah: i64 = ["darat_asal_menit", "tunggu_menit", "layar_menit", "bongkar_muat_menit", "darat_antara_menit", "darat_tujuan_menit"]
        .iter()
        .map(|k| menit(k))
        .sum();
    assert_eq!(jumlah, menit("total_menit"));
    assert_eq!(j["menit_tempuh"], r["total_menit"]);

    // Every island region is reachable, and every crossing says where its numbers come from.
    let ke_simeulue = u.ambil("/v1/spasial/jarak?asal_kode=1115&tujuan_kode=1101").await;
    assert_eq!(ke_simeulue["moda"], "MULTIMODA");
    assert!(ke_simeulue["menit_tempuh"].as_i64().unwrap() > 9 * 60);
}

#[tokio::test]
async fn mesin_mati_memberi_estimasi_yang_jujur() {
    let _giliran = GILIRAN.lock().await;
    for (mesin, status) in [
        (ValhallaAdapter::new(None), "TIDAK_AKTIF"),
        (ValhallaAdapter::new(Some("http://127.0.0.1:1".into())), "TIDAK_MERESPONS"),
    ] {
        let Some(u) = Uji::siapkan(mesin).await else { return };
        let j = u.ambil(BNA_MBO).await;
        assert_eq!((&j["sumber_rute"], &j["status_mesin"]), (&json!("ESTIMASI_HAVERSINE"), &json!(status)));
        assert_eq!(j["rute_utama"]["geometry"]["coordinates"].as_array().unwrap().len(), 2);
        assert!(j["keterangan_sumber"].as_str().unwrap().contains("bukan jalan sebenarnya"));
    }
}

#[tokio::test]
async fn rencana_distribusi_menerima_badan_web_dan_menyimpan_usulan() {
    let _giliran = GILIRAN.lock().await;
    let Some(u) = Uji::siapkan(mesin_uji().await).await else { return };
    // The commodity with the most regions on both sides.
    let komoditas: String = sqlx::query_scalar(
        "SELECT komoditas_kode FROM neraca_wilayah GROUP BY 1
          ORDER BY LEAST(COUNT(*) FILTER (WHERE surplus_defisit_ton > 0), COUNT(*) FILTER (WHERE surplus_defisit_ton < 0)) DESC, 1
          LIMIT 1",
    )
    .fetch_optional(&u.pool)
    .await
    .unwrap()
    // Nothing stored: the plan comes from the estimate and is saved the same way.
    .unwrap_or_else(|| "BRS-MED".into());
    let alamat = "/v1/spasial/optimasi-rute";
    let (lihat, kelola) = (&["spasial.lihat"], &["spasial.lihat", "logistik.kelola"]);
    let kirim = |b: Value, izin| u.minta("POST", alamat, Some(b), izin);

    let (status, h) = kirim(json!({ "komoditas_kode": komoditas, "maks_jam_tempuh": 60 }), lihat).await;
    assert_eq!(status, StatusCode::OK, "{h}");
    let d = &h["data"];
    assert_eq!((&d["komoditas_kode"], &d["status_mesin"]), (&json!(komoditas), &json!("TERHUBUNG")));
    assert!(d["optimasi_id"].is_null() && d["komoditas_nama"].is_string());
    let rute = d["rute"].as_array().unwrap();
    assert!(!rute.is_empty());
    for r in rute {
        assert_ne!(r["asal"], r["asal_kode"], "nama, bukan kode");
        assert!(["VALHALLA", "MULTIMODA"].contains(&r["sumber_jarak"].as_str().unwrap()), "{r}");
        assert!(r["segmen"][0]["geometry"]["coordinates"].as_array().unwrap().len() >= 2);
    }
    let volume: f64 = rute.iter().map(|r| r["volume_ton"].as_f64().unwrap()).sum();
    assert!((volume - d["total_volume_ton"].as_f64().unwrap()).abs() < 0.05);
    if let Some(p) = d["penghematan_persen"].as_f64() {
        assert!(p >= 0.0, "rencana optimal tidak boleh lebih mahal dari rencana serakah");
    }

    // A scenario changes the plan but may not be saved; saving needs the logistics permission.
    let kode = rute[0]["tujuan_kode"].clone();
    let skenario = json!({ "komoditas_kode": komoditas, "penyesuaian": [{ "kabupaten_kode": kode, "ton": -25.0 }] });
    let (status, s) = kirim(skenario.clone(), lihat).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_ne!(s["data"]["total_biaya"], d["total_biaya"]);
    let mut simpan_skenario = skenario;
    simpan_skenario["simpan"] = json!(true);
    assert!(kirim(simpan_skenario, kelola).await.0.is_client_error());
    let simpan = json!({ "komoditas_kode": komoditas, "simpan": true });
    assert_eq!(kirim(simpan.clone(), lihat).await.0, StatusCode::FORBIDDEN);
    assert_eq!(kirim(json!({ "komoditas_kode": "TIDAK-ADA" }), lihat).await.0, StatusCode::NOT_FOUND);

    let mulai: chrono::DateTime<chrono::Utc> = sqlx::query_scalar("SELECT now()").fetch_one(&u.pool).await.unwrap();
    let mut id = Vec::new();
    for _ in 0..2 {
        let (status, h) = kirim(simpan.clone(), kelola).await;
        assert_eq!(status, StatusCode::OK, "{h}");
        assert!(h["data"]["optimasi_kode"].as_str().unwrap().starts_with("OPT-"));
        id.push(h["data"]["optimasi_id"].as_str().unwrap().to_string());
    }
    let riwayat = u.ambil(alamat).await;
    assert_eq!(riwayat[0]["id"], json!(id[1]));
    assert!(riwayat[0]["dibuat_oleh"].is_string() && riwayat[0]["komoditas_nama"].is_string());
    let hitung = |status: &'static str, id: &str| {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM rute_distribusi WHERE optimasi_id = $1::bigint AND status = $2")
            .bind(id.to_string())
            .bind(status)
            .fetch_one(&u.pool)
    };
    let lama = (hitung("USULAN", &id[0]).await.unwrap(), hitung("DIGANTIKAN", &id[0]).await.unwrap());
    let baru = hitung("USULAN", &id[1]).await.unwrap();
    assert!(lama.0 == 0 && lama.1 > 0 && baru > 0, "{lama:?} {baru}");
    for i in &id {
        for hapus in ["DELETE FROM rute_distribusi WHERE optimasi_id = $1::bigint", "DELETE FROM optimasi_rute WHERE id = $1::bigint"] {
            sqlx::query(hapus).bind(i).execute(&u.pool).await.unwrap();
        }
    }
    // The distances of the stand-in must not stay.
    let jarak = sqlx::query("DELETE FROM jarak_antar_wilayah WHERE diperbarui_pada >= $1 AND sumber <> 'ESTIMASI'")
        .bind(mulai)
        .execute(&u.pool)
        .await
        .unwrap();
    assert!(jarak.rows_affected() > 0);
}

#[tokio::test]
async fn data_peta_mengikuti_bentuk_yang_dibaca_web() {
    let _giliran = GILIRAN.lock().await;
    let Some(u) = Uji::siapkan(ValhallaAdapter::new(None)).await else { return };
    let g = u.ambil("/v1/spasial/geometri?zoom=11").await;
    assert_eq!(g["type"], "FeatureCollection");
    let fitur = &g["features"][0];
    assert!(fitur["id"].is_string() && fitur["properties"]["perkiraan"].is_boolean());
    assert!(["Polygon", "MultiPolygon"].contains(&fitur["geometry"]["type"].as_str().unwrap()));
    let ringan = u.ambil("/v1/spasial/geometri?zoom=6").await;
    assert_eq!(ringan["features"].as_array().unwrap().len(), g["features"].as_array().unwrap().len());
    assert!(ringan.to_string().len() < g.to_string().len());

    let l = u.ambil("/v1/spasial/lokasi?lat=5.55&lng=95.32").await;
    assert_eq!((&l["kode"], &l["di_dalam"]), (&json!("1171"), &json!(true)));
    assert!(l["jarak_pusat_km"].is_number());

    for r in u.ambil("/v1/spasial/rute").await.as_array().unwrap() {
        assert!(r["id"].is_string() && r["asal"].is_string() && r["komoditas_nama"].is_string() && r["jam_tempuh"].is_number());
    }
    for k in u.ambil("/v1/spasial/kandidat-cold-storage").await.as_array().unwrap() {
        assert!(k["id"].is_string() && k["lokasi"].is_string() && k["skor"].is_number() && k["alasan"].is_string());
    }
    let n = u.ambil("/v1/spasial/neraca").await;
    let periode: std::collections::HashSet<_> = n.as_array().unwrap().iter().map(|b| b["periode"].to_string()).collect();
    assert!(periode.len() <= 1, "tanpa periode hanya periode terbaru: {periode:?}");
    assert!(u.ambil("/v1/spasial/titik-desa?jenis=PERTANIAN").await.is_array());

    for salah in ["/v1/spasial/jarak", "/v1/spasial/jarak?asal_lat=5.5", "/v1/spasial/geometri?bbox=1,2", "/v1/spasial/lokasi?lat=5"] {
        assert!(u.minta("GET", salah, None, &["spasial.lihat"]).await.0.is_client_error(), "{salah}");
    }
}

/// Without a stored balance the pages show the estimate, labelled as such, and nothing is written.
#[tokio::test]
async fn neraca_kosong_memakai_perkiraan_berlabel() {
    let _giliran = GILIRAN.lock().await;
    let Some(u) = Uji::siapkan(mesin_uji().await).await else { return };
    let kosong: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM neraca_wilayah) AND NOT EXISTS (SELECT 1 FROM rute_distribusi)
            AND EXISTS (SELECT 1 FROM v_neraca_perkiraan WHERE komoditas_kode = 'BRS-MED')",
    )
    .fetch_one(&u.pool)
    .await
    .unwrap();
    if !kosong {
        eprintln!("SKIP: neraca atau rute sudah terisi, atau seri konsumsi belum ada");
        return;
    }

    let n = u.ambil("/v1/spasial/neraca?komoditas=BRS-MED").await;
    let n = n.as_array().unwrap();
    assert_eq!(n.len(), 23);
    for r in n {
        assert_eq!(r["sumber"], "PERKIRAAN");
        assert!(r["delta_harga_pct"].is_null());
        let selisih = r["produksi_ton"].as_f64().unwrap() - r["konsumsi_ton"].as_f64().unwrap();
        assert!((selisih - r["surplus_defisit_ton"].as_f64().unwrap()).abs() < 0.11, "{r}");
    }
    // An explicit period asks for a stored balance; red chili has no usable production figures.
    assert_eq!(u.ambil("/v1/spasial/neraca?komoditas=BRS-MED&periode=2026-01-01").await, json!([]));
    assert_eq!(u.ambil("/v1/spasial/neraca?komoditas=CBM-KRT").await, json!([]));

    let alamat = "/v1/spasial/optimasi-rute";
    let badan = json!({ "komoditas_kode": "BRS-MED" });
    let (status, h) = u.minta("POST", alamat, Some(badan), &["spasial.lihat"]).await;
    assert_eq!(status, StatusCode::OK, "{h}");
    assert_eq!(h["data"]["sumber_neraca"], "PERKIRAAN");
    let (status, _) = u.minta("POST", alamat, Some(json!({ "komoditas_kode": "CBM-KRT" })), &["spasial.lihat"]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The proposals are the plans of the optimiser with its defaults.
    let rute = u.ambil("/v1/spasial/rute").await;
    let rute = rute.as_array().unwrap();
    assert!(rute.iter().all(|r| r["perkiraan"] == true && r["sumber"] == "PERKIRAAN" && r["optimasi_id"].is_null()));
    let id: std::collections::HashSet<_> = rute.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(id.len(), rute.len());
    let volume: f64 =
        rute.iter().filter(|r| r["komoditas_kode"] == "BRS-MED").map(|r| r["volume_ton"].as_f64().unwrap()).sum();
    assert!((volume - h["data"]["total_volume_ton"].as_f64().unwrap()).abs() < 0.5, "{volume}");
    let tersimpan: i64 = sqlx::query_scalar("SELECT (SELECT count(*) FROM rute_distribusi) + (SELECT count(*) FROM neraca_wilayah)")
        .fetch_one(&u.pool)
        .await
        .unwrap();
    assert_eq!(tersimpan, 0);
}

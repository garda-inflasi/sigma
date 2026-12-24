//! `/v1/spasial/pemerataan-inflasi` (spillover and equalisation plan) and the regency blocks of
//! `/v1/dashboard/eksekutif` over HTTP against PostgreSQL. Needs `TEST_DATABASE_URL` with migrations up to 000146
//! (neighbour graph and population). The analysis tests only read, in the staging data environment, because the
//! balances of the dev copy are seed rows; the data-environment test writes its own rows and removes them.
#![allow(deprecated)]

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use postgres_primary::{PgConfig, PgG1Repo, PgOps1116, connect_pool};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tower::ServiceExt;

const RUTE: &str = "/v1/spasial/pemerataan-inflasi";
const SIMULASI: &str = "/v1/spasial/pemerataan-inflasi/simulasi";
const LIHAT: &[&str] = &["spasial.lihat"];

struct Uji {
    app: Router,
    pool: PgPool,
    pengguna: String,
}

impl Uji {
    async fn siapkan() -> Option<Self> {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("SKIP: TEST_DATABASE_URL not set");
            return None;
        };
        let pool = connect_pool(&PgConfig::new(&url))
            .await
            .expect("koneksi basis data uji");
        let pengguna = sqlx::query_scalar("SELECT id::text FROM pengguna ORDER BY id LIMIT 1")
            .fetch_one(&pool)
            .await
            .unwrap();
        let deps = G1LiveDeps {
            pg: Some(Arc::new(PgG1Repo::new(pool.clone()))),
            ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
            ..G1LiveDeps::default()
        };
        let app = build_live_router(AdminAccessConfig::default(), None, deps, None, 1000).unwrap();
        Some(Self { app, pool, pengguna })
    }

    /// Request in the staging data environment, where seed rows are read.
    async fn minta(
        &self,
        metode: &str,
        alamat: &str,
        badan: Option<Value>,
        izin: &[&str],
    ) -> (StatusCode, Value) {
        self.minta_di(metode, alamat, badan, izin, Some("staging")).await
    }

    /// Request in the data environment `env`; `None` sends no header, which means production.
    async fn minta_di(
        &self,
        metode: &str,
        alamat: &str,
        badan: Option<Value>,
        izin: &[&str],
        env: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder()
            .method(metode)
            .uri(alamat)
            .header("content-type", "application/json");
        if let Some(env) = env {
            req = req.header("x-garda-data-env", env);
        }
        let mut req = req
            .body(badan.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        req.extensions_mut().insert(Principal {
            user_id: self.pengguna.clone(),
            role: "ADMIN_SISTEM".into(),
            permissions: izin.iter().map(|s| (*s).to_string()).collect(),
            session_id: Some("s-pemerataan".into()),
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

    async fn data(&self, metode: &str, alamat: &str, badan: Option<Value>) -> Value {
        let (status, isi) = self.minta(metode, alamat, badan, LIHAT).await;
        assert_eq!(status, StatusCode::OK, "{alamat}: {isi}");
        isi["data"].clone()
    }

    async fn jumlah_kabupaten(&self) -> usize {
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kabupaten WHERE provinsi_kode = '11'")
            .fetch_one(&self.pool)
            .await
            .unwrap();
        usize::try_from(n).unwrap()
    }

    /// Balance of the period as `(regency, commodity) → tonnes`.
    async fn neraca(&self, periode: &str) -> HashMap<(String, String), f64> {
        sqlx::query(
            "SELECT kabupaten_kode, komoditas_kode, surplus_defisit_ton::float8 AS ton
               FROM neraca_wilayah WHERE periode = $1::date",
        )
        .bind(periode)
        .fetch_all(&self.pool)
        .await
        .unwrap()
        .into_iter()
        .map(|r| ((r.get("kabupaten_kode"), r.get("komoditas_kode")), r.get("ton")))
        .collect()
    }
}

fn daftar(v: &Value) -> &Vec<Value> {
    v.as_array().unwrap_or_else(|| panic!("bukan larik: {v}"))
}

fn angka(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("bukan angka: {v}"))
}

#[tokio::test]
async fn pemerataan_menjawab_semua_kab_kota_dan_aliran_dalam_kapasitas() {
    let Some(u) = Uji::siapkan().await else { return };
    let n = u.jumlah_kabupaten().await;
    assert_eq!(n, 23);
    let d = u.data("GET", RUTE, None).await;

    let wilayah = daftar(&d["wilayah"]);
    assert_eq!(wilayah.len(), n);
    let kategori = ["EPICENTER", "TERDAMPAK_RAMBATAN", "PENYANGGA_SURPLUS", "NETRAL"];
    for w in wilayah {
        assert!(kategori.contains(&w["kategori"].as_str().unwrap()), "{w}");
        assert!(["SURPLUS", "SEIMBANG", "DEFISIT"].contains(&w["status_neraca"].as_str().unwrap()));
        assert!(["BPS_RESMI", "PROKSI_HARGA_PANGAN"].contains(&w["metode_inflasi"].as_str().unwrap()));
        // Every regency has a land or sea neighbour, and its weights sum to one.
        let tetangga = daftar(&w["tetangga"]);
        assert!(!tetangga.is_empty(), "{} tanpa tetangga", w["kode"]);
        let jumlah: f64 = tetangga.iter().map(|t| angka(&t["bobot"])).sum();
        assert!((jumlah - 1.0).abs() < 0.01, "{}: {jumlah}", w["kode"]);
        for k in [
            "tekanan_pct",
            "inflasi_mtm_pct",
            "z",
            "lag_z",
            "moran_i_lokal",
            "skor_rambatan",
            "lat",
            "lng",
        ] {
            assert!(w[k].is_number(), "{k} di {w}");
        }
        assert!(
            w.get("inflasi_yoy_pct").is_some()
                && w["penyebab"].is_array()
                && w["komoditas_pemicu"].is_array()
        );
    }
    // Simeulue and Sabang are islands: their only neighbours are across the sea.
    for pulau in ["1101", "1172"] {
        let w = wilayah.iter().find(|w| w["kode"] == pulau).unwrap();
        assert!(daftar(&w["tetangga"]).iter().all(|t| t["jenis"] == "LAUT"), "{w}");
    }

    let p = angka(&d["moran_global"]["p_kira"]);
    assert!((0.0..=1.0).contains(&p));
    assert!(
        d["moran_global"]["interpretasi"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    for k in ["tekanan", "bobot_wilayah", "bobot_komoditas", "elastisitas"] {
        assert!(
            d["metode"][k].as_str().is_some_and(|s| !s.is_empty()),
            "metode.{k}"
        );
    }
    assert!(
        daftar(&d["asumsi"])
            .iter()
            .any(|a| a.as_str().unwrap().contains("ASUMSI"))
    );

    // Flows never move more than the surplus of the origin or the deficit of the destination.
    let neraca = u.neraca(d["periode"].as_str().unwrap()).await;
    assert!(!neraca.is_empty(), "salinan uji tanpa neraca_wilayah");
    let mut keluar: HashMap<(String, String), f64> = HashMap::new();
    let mut masuk: HashMap<(String, String), f64> = HashMap::new();
    let aliran = daftar(&d["aliran"]);
    assert!(!aliran.is_empty());
    for a in aliran {
        let (asal, tujuan, kom) = (
            a["asal_kode"].as_str().unwrap().to_string(),
            a["tujuan_kode"].as_str().unwrap().to_string(),
            a["komoditas_kode"].as_str().unwrap().to_string(),
        );
        let v = angka(&a["volume_ton"]);
        assert!(v > 0.0);
        *keluar.entry((asal.clone(), kom.clone())).or_default() += v;
        *masuk.entry((tujuan.clone(), kom.clone())).or_default() += v;
        let jalur = daftar(&a["jalur"]);
        assert_eq!(
            (jalur.first().unwrap(), jalur.last().unwrap()),
            (&json!(asal), &json!(tujuan))
        );
        assert!(daftar(&a["koordinat"]).len() >= 2);
        assert!(["DARAT", "LAUT", "CAMPURAN"].contains(&a["moda"].as_str().unwrap()));
        assert!(a["biaya_rp"].is_i64() && angka(&a["jam_tempuh"]) > 0.0);
    }
    for ((kab, kom), v) in &keluar {
        let surplus = neraca[&(kab.clone(), kom.clone())];
        assert!(*v <= surplus + 0.05, "{kab}/{kom} kirim {v} > surplus {surplus}");
    }
    for ((kab, kom), v) in &masuk {
        let defisit = -neraca[&(kab.clone(), kom.clone())];
        assert!(*v <= defisit + 0.05, "{kab}/{kom} terima {v} > defisit {defisit}");
    }

    let paket = daftar(&d["paket"]);
    assert!(!paket.is_empty());
    let urutan: Vec<u64> = paket.iter().map(|p| p["prioritas"].as_u64().unwrap()).collect();
    assert_eq!(urutan, (1..=paket.len() as u64).collect::<Vec<_>>());
    let jenis: BTreeSet<&str> = paket
        .iter()
        .flat_map(|p| daftar(&p["langkah"]).iter().map(|l| l["jenis"].as_str().unwrap()))
        .collect();
    assert!(jenis.contains("REDISTRIBUSI"), "{jenis:?}");
    assert!(jenis.iter().all(|j| {
        [
            "REDISTRIBUSI",
            "COLD_STORAGE",
            "OPERASI_PASAR",
            "SUBSIDI_ONGKOS",
            "MITIGASI",
        ]
        .contains(j)
    }));

    let dampak = &d["dampak"];
    assert_eq!(daftar(&dampak["per_kabupaten"]).len(), n);
    let provinsi = angka(&dampak["provinsi_pp"]);
    assert!(provinsi >= 0.0 && angka(&dampak["nasional_bps"]) >= 0.0);
    let kab_maks = daftar(&dampak["per_kabupaten"])
        .iter()
        .map(|x| angka(&x["penurunan_inflasi_pp"]))
        .fold(0.0, f64::max);
    assert!(
        provinsi <= kab_maks + 1e-9,
        "provinsi {provinsi} > kab terbesar {kab_maks}"
    );
    assert!(d.get("skenario").is_none());

    // One commodity narrows the scope.
    let kom = aliran[0]["komoditas_kode"].as_str().unwrap();
    let satu = u.data("GET", &format!("{RUTE}?komoditas={kom}"), None).await;
    assert_eq!(satu["cakupan_komoditas"], json!([kom]));
    assert!(daftar(&satu["aliran"]).iter().all(|a| a["komoditas_kode"] == kom));
}

#[tokio::test]
async fn simulasi_gangguan_tambahan_mengubah_aliran_tanpa_menulis() {
    let Some(u) = Uji::siapkan().await else { return };
    // The commodity and regency with the largest deficit of the newest balance.
    let r = sqlx::query(
        "SELECT komoditas_kode, kabupaten_kode FROM neraca_wilayah
          WHERE periode = (SELECT MAX(periode) FROM neraca_wilayah)
          ORDER BY surplus_defisit_ton, komoditas_kode, kabupaten_kode LIMIT 1",
    )
    .fetch_one(&u.pool)
    .await
    .unwrap();
    let (kom, kab): (String, String) = (r.get("komoditas_kode"), r.get("kabupaten_kode"));
    let audit_sebelum: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log")
        .fetch_one(&u.pool)
        .await
        .unwrap();

    let dasar = u
        .data("POST", SIMULASI, Some(json!({ "komoditas_kode": kom })))
        .await;
    let skenario = u
        .data(
            "POST",
            SIMULASI,
            Some(json!({ "komoditas_kode": kom, "gangguan_tambahan": [kab] })),
        )
        .await;
    assert_eq!(skenario["skenario"]["gangguan_tambahan"], json!([kab]));
    assert_eq!(skenario["skenario"]["komoditas_kode"], json!(kom));
    assert_eq!(angka(&skenario["skenario"]["efektivitas"]), 0.8);
    assert_ne!(
        dasar["aliran"], skenario["aliran"],
        "gangguan di {kab} tidak mengubah aliran"
    );
    // Every road into the closed regency is slower now.
    let jam_masuk = |d: &Value| -> f64 {
        daftar(&d["aliran"])
            .iter()
            .filter(|a| a["tujuan_kode"] == kab.as_str())
            .map(|a| angka(&a["jam_tempuh"]))
            .fold(f64::INFINITY, f64::min)
    };
    assert!(
        jam_masuk(&skenario) > jam_masuk(&dasar),
        "{} <= {}",
        jam_masuk(&skenario),
        jam_masuk(&dasar)
    );
    let pk = daftar(&skenario["paket"])
        .iter()
        .find(|p| p["kabupaten_kode"] == kab.as_str())
        .unwrap();
    assert!(
        daftar(&pk["langkah"])
            .iter()
            .any(|l| l["jenis"] == "MITIGASI" && l["rincian"].as_str().unwrap().contains("skenario"))
    );

    // A scenario surplus in the deficit regency removes its package's redistribution.
    let tutup = u
        .data(
            "POST",
            SIMULASI,
            Some(
                json!({ "komoditas_kode": kom, "efektivitas": 0.5, "maks_jam_tempuh": 12,
                         "penyesuaian": [{ "kabupaten_kode": kab, "ton": 100_000 }] }),
            ),
        )
        .await;
    assert!(
        daftar(&tutup["aliran"])
            .iter()
            .all(|a| a["tujuan_kode"] != kab.as_str())
    );
    assert!(
        daftar(&tutup["aliran"])
            .iter()
            .all(|a| angka(&a["jam_tempuh"]) <= 12.0)
    );
    assert!(tutup["asumsi"].to_string().contains("0,50"));

    let audit_sesudah: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM audit_log")
        .fetch_one(&u.pool)
        .await
        .unwrap();
    assert_eq!(audit_sebelum, audit_sesudah, "simulasi tidak boleh menulis");
}

#[tokio::test]
async fn tanpa_izin_ditolak_dan_masukan_divalidasi() {
    let Some(u) = Uji::siapkan().await else { return };
    for (metode, alamat, badan) in [("GET", RUTE, None), ("POST", SIMULASI, Some(json!({})))] {
        let (status, _) = u.minta(metode, alamat, badan, &["harga.lihat"]).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{metode} {alamat}");
    }
    let kom: String = sqlx::query_scalar(
        "SELECT komoditas_kode FROM neraca_wilayah ORDER BY periode DESC, komoditas_kode LIMIT 1",
    )
    .fetch_one(&u.pool)
    .await
    .unwrap();
    let get = |q: &str| format!("{RUTE}?{q}");
    for (alamat, harus) in [
        (get("komoditas=ZZZ-TIDAK-ADA"), StatusCode::NOT_FOUND),
        (get("komoditas=%3Cscript%3E"), StatusCode::BAD_REQUEST),
        (get("periode=2026-13-01"), StatusCode::BAD_REQUEST),
        (get("periode=kemarin"), StatusCode::BAD_REQUEST),
    ] {
        let (status, isi) = u.minta("GET", &alamat, None, LIHAT).await;
        assert_eq!(status, harus, "{alamat}: {isi}");
    }
    for badan in [
        json!({ "efektivitas": 1.5 }),
        json!({ "efektivitas": -0.1 }),
        json!({ "maks_jam_tempuh": 500 }),
        json!({ "komoditas_kode": kom, "penyesuaian": [{ "kabupaten_kode": "9999", "ton": 5 }] }),
        json!({ "komoditas_kode": kom, "penyesuaian": [{ "kabupaten_kode": "1171", "ton": 1e9 }] }),
        json!({ "komoditas_kode": kom, "penyesuaian": [{ "kabupaten_kode": "1171", "ton": 1 }, { "kabupaten_kode": "1171", "ton": 2 }] }),
        json!({ "penyesuaian": [{ "kabupaten_kode": "1171", "ton": 5 }] }),
        json!({ "gangguan_tambahan": ["11;DROP"] }),
        json!({ "gangguan_tambahan": ["9999"] }),
        json!({ "komoditas_kode": "<b>" }),
        json!({ "efektivitas": "tinggi" }),
    ] {
        let (status, isi) = u.minta("POST", SIMULASI, Some(badan.clone()), LIHAT).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{badan}: {isi}");
        assert!(!isi.to_string().contains("sqlx") && !isi.to_string().contains("SELECT"));
    }
}

#[tokio::test]
async fn eksekutif_memuat_semua_daerah_dan_menolak_wilayah_cacat() {
    let Some(u) = Uji::siapkan().await else { return };
    let izin = &["dashboard.eksekutif"];
    let (status, _) = u
        .minta("GET", "/v1/dashboard/eksekutif", None, &["spasial.lihat"])
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, isi) = u.minta("GET", "/v1/dashboard/eksekutif", None, izin).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let d = &isi["data"];
    // Existing blocks stay.
    for k in ["demo", "ews", "intervensi", "siklus_dominan"] {
        assert!(d.get(k).is_some(), "{k}");
    }
    let daerah = daftar(&d["daerah"]);
    assert_eq!(daerah.len(), 23);
    for x in daerah {
        assert!(
            ["BPS_RESMI", "PROKSI_HARGA_PANGAN"].contains(&x["metode"].as_str().unwrap()),
            "{x}"
        );
        assert!((0..=100).contains(&x["skor_risiko"].as_u64().unwrap()));
        assert!(
            x["kategori_spasial"].is_string()
                && x["komoditas_pemicu"].is_array()
                && x["penyebab_ringkas"].is_array()
        );
        for k in [
            "lat",
            "lng",
            "inflasi_mtm_pct",
            "andil_provinsi_pct",
            "surplus_defisit_ton",
        ] {
            assert!(x[k].is_number(), "{k} di {x}");
        }
        assert!(x.get("inflasi_yoy_pct").is_some());
    }
    let prioritas = daftar(&d["prioritas"]);
    assert!(!prioritas.is_empty() && prioritas.len() <= 10);
    for p in prioritas {
        for k in [
            "kabupaten_kode",
            "komoditas_nama",
            "penyebab_utama",
            "aksi_rekomendasi",
            "status_neraca",
        ] {
            assert!(p[k].as_str().is_some_and(|s| !s.is_empty()), "{k} di {p}");
        }
        assert!(p["estimasi_biaya_intervensi"].is_i64() && p["target_penurunan_inflasi_pct"].is_number());
    }
    let dampak = &d["dampak_agregat"];
    assert_eq!(daftar(&dampak["penurunan_inflasi_kab_pp"]).len(), 23);
    assert!(dampak["penurunan_inflasi_provinsi_pp"].is_number() && dampak["andil_nasional_bps"].is_number());
    assert!(!daftar(&dampak["asumsi"]).is_empty());
    let ringkas = &d["pemerataan_ringkas"];
    assert!(daftar(&ringkas["aliran_teratas"]).len() <= 5);
    assert!(ringkas["total_volume_ton"].is_number() && ringkas["total_biaya_rp"].is_i64());

    // One regency narrows the priorities to it.
    let (status, isi) = u
        .minta("GET", "/v1/dashboard/eksekutif?wilayah=1171", None, izin)
        .await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    assert!(
        daftar(&isi["data"]["prioritas"])
            .iter()
            .all(|p| p["kabupaten_kode"] == "1171")
    );
    assert_eq!(daftar(&isi["data"]["daerah"]).len(), 23);

    for cacat in ["11%3BDROP", "..%2F11", "abcd", "111", "%27%20OR%201%3D1"] {
        let (status, isi) = u
            .minta(
                "GET",
                &format!("/v1/dashboard/eksekutif?wilayah={cacat}"),
                None,
                izin,
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{cacat}: {isi}");
    }
}

/// A fallback series repeats the last price. Counted as a projection it would report 0% pressure and hide what prices
/// really did in the last 30 days.
#[tokio::test]
async fn harga_yang_dipertahankan_bukan_proyeksi() {
    let Some(u) = Uji::siapkan().await else { return };
    let cadangan: BTreeSet<(String, String)> = sqlx::query_as(
        "SELECT kode_bps::text, komoditas_kode::text FROM ml_forecast_series
          WHERE is_fallback AND cycle_id = (
                SELECT cycle_id FROM ml_training_cycles
                 WHERE status IN ('BERHASIL', 'SEBAGIAN') AND NOT is_synthetic AND run_origin = 'live'
                   AND cycle_id NOT LIKE '%-SHADOW'
                 ORDER BY cycle_timestamp DESC LIMIT 1)",
    )
    .fetch_all(&u.pool)
    .await
    .unwrap()
    .into_iter()
    .collect();
    if cadangan.is_empty() {
        eprintln!("SKIP: siklus terbaru tanpa deret cadangan");
        return;
    }
    let (status, isi) = u.minta_di("GET", RUTE, None, LIHAT, None).await;
    assert_eq!(status, StatusCode::OK, "{isi}");
    let mut aktual = 0;
    for w in daftar(&isi["data"]["wilayah"]) {
        for t in daftar(&w["rincian_tekanan"]) {
            let kunci = (
                w["kode"].as_str().unwrap().to_string(),
                t["komoditas_kode"].as_str().unwrap().to_string(),
            );
            assert!(!(t["sumber"] == "PROYEKSI_ML" && cadangan.contains(&kunci)), "{kunci:?}: {t}");
            aktual += usize::from(t["sumber"] == "HARGA_AKTUAL");
        }
    }
    assert!(aktual > 0, "tidak ada tekanan dari harga aktual");
}

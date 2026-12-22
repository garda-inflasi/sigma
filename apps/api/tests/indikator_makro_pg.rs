//! Indicator catalogue, data schedule and the macro tab of the executive summary over HTTP: the permission gate and
//! ids refused before any read, and against PostgreSQL indicators published the way the crawler publishes them
//! (`pg_shared::upsert_indikator_makro`), listed with filters, in detail, scheduled per dataset with every status, and
//! grouped for the executive summary with the province aggregates BPS does not publish.
//!
//! The database part needs `TEST_DATABASE_URL` with migrations up to 000149 and the regency master; it rewrites the
//! BPS rows of `indikator_makro` and adds crawl runs, so give it a throwaway database.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::{Datelike, Duration, NaiveDate, Utc};
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use ingestion::jadwal_rilis::hari_ini_wib;
use kernel::Principal;
use pg_shared::{IndikatorMakroRow, KatalogIndikatorRow, upsert_indikator_makro};
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

const LIHAT: &[&str] = &["sumber.lihat"];
const EKSEKUTIF: &[&str] = &["dashboard.eksekutif"];
const SUMBER_UJI: &str = "UJIJD";
const RUN_UJI: &str = "uji-makro";

fn principal(perms: &[&str]) -> Principal {
    Principal {
        user_id: uuid::Uuid::new_v4().to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: perms.iter().map(|p| (*p).to_string()).collect(),
        session_id: Some("s-makro".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    }
}

async fn get(app: &Router, alamat: &str, siapa: Option<&[&str]>, staging: bool) -> (StatusCode, Value) {
    let mut req = Request::builder().method("GET").uri(alamat);
    if staging {
        req = req.header("x-garda-data-env", "staging");
    }
    let mut req = req.body(Body::empty()).unwrap();
    if let Some(perms) = siapa {
        req.extensions_mut().insert(principal(perms));
    }
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let isi = to_bytes(resp.into_body(), 32 * 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&isi).unwrap_or(Value::Null))
}

fn router(live: G1LiveDeps) -> Router {
    build_live_router(AdminAccessConfig::default(), None, live, None, 1000).unwrap()
}

#[tokio::test]
async fn gate_and_bad_requests_are_refused_before_any_read() {
    let app = router(G1LiveDeps::default());
    let rute = [
        ("/v1/indikator", LIHAT),
        ("/v1/indikator/BPS%3Antp", LIHAT),
        ("/v1/jadwal-data", LIHAT),
        ("/v1/dashboard/eksekutif/makro", EKSEKUTIF),
    ];
    for (alamat, izin) in rute {
        let (status, isi) = get(&app, alamat, None, false).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{alamat}: {isi}");
        let lain: &[&str] = if izin == LIHAT { &["harga.lihat"] } else { LIHAT };
        let (status, isi) = get(&app, alamat, Some(lain), false).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{alamat}: {isi}");
        // With the permission the request is fine; only the database is missing.
        let (status, isi) = get(&app, alamat, Some(izin), false).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{alamat}: {isi}");
    }
    for alamat in [
        "/v1/indikator?status=SEGAR",
        "/v1/indikator?kategori=CUACA",
        "/v1/indikator?sumber=BPS%3BDROP",
        "/v1/indikator?q=%3Cscript%3E",
    ] {
        let (status, isi) = get(&app, alamat, Some(LIHAT), false).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{alamat}: {isi}");
    }
    for alamat in ["/v1/indikator/ntp", "/v1/indikator/bps%3Antp", "/v1/indikator/BPS%3A..%2Fx"] {
        let (status, isi) = get(&app, alamat, Some(LIHAT), false).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{alamat}: {isi}");
    }
}

fn bulan(d: NaiveDate, mundur: u32) -> NaiveDate {
    d.with_day(1).unwrap().checked_sub_months(chrono::Months::new(mundur)).unwrap()
}

fn tahun(y: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, 1, 1).unwrap()
}

#[allow(clippy::too_many_arguments)]
fn baris(dataset: &str, kunci: &str, indikator: &str, wilayah: &str, periode: NaiveDate, frek: &str, nilai: f64, satuan: &str) -> IndikatorMakroRow {
    IndikatorMakroRow {
        dataset: dataset.into(),
        kunci: kunci.into(),
        indikator: indikator.into(),
        wilayah_kode: wilayah.into(),
        periode,
        frekuensi: frek.into(),
        nilai,
        satuan: satuan.into(),
        url_sumber: format!("https://webapi.bps.go.id/v1/api/list/model/data/lang/ind/domain/1100/var/1/th/{}", periode.year() - 1900),
    }
}

fn katalog(dataset: &str, kunci: &str, indikator: &str, nama: &str, kategori: &str, satuan: &str, frek: &str) -> KatalogIndikatorRow {
    KatalogIndikatorRow {
        kunci: kunci.into(),
        dataset: dataset.into(),
        indikator: indikator.into(),
        nama: nama.into(),
        kategori: kategori.into(),
        satuan: satuan.into(),
        frekuensi: frek.into(),
        domain_bps: Some("1100".into()),
        var_id: Some("1741".into()),
        turvar: Some("6".into()),
        judul_tabel: Some(format!("Tabel {nama}")),
        url_tabel: Some("https://webapi.bps.go.id/v1/api/list/model/data/lang/ind/domain/1100/var/1741".into()),
    }
}

/// One crawl run, `jam_lalu` hours ago.
#[allow(clippy::too_many_arguments)]
async fn run(pool: &PgPool, id: &str, sumber: &str, dataset: &str, jam_lalu: i64, status: &str, data: Option<NaiveDate>, pesan: &str) {
    let mulai = Utc::now() - Duration::hours(jam_lalu);
    sqlx::query(
        "INSERT INTO crawl_runs (run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status, jumlah_baru,
                                 last_available_date, pesan, pemicu)
         VALUES ($1, 'garda-crawler', $2, $3, $4, $5, $5 + interval '20 seconds', $6, 3, $7, $8, 'MANUAL')",
    )
    .bind(format!("{RUN_UJI}:{id}"))
    .bind(sumber)
    .bind(dataset)
    .bind(mulai.date_naive())
    .bind(mulai)
    .bind(status)
    .bind(data)
    .bind(pesan)
    .execute(pool)
    .await
    .unwrap();
}

async fn bersihkan(pool: &PgPool) {
    for sql in [
        "DELETE FROM indikator_makro WHERE sumber IN ('BPS', 'BPS_TABLES')",
        "DELETE FROM katalog_indikator WHERE sumber = 'BPS_TABLES' AND kunci LIKE 'uji_%'",
        "DELETE FROM crawl_runs WHERE run_id LIKE 'uji-makro:%'",
    ] {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
}

fn item<'a>(isi: &'a Value, id: &str) -> &'a Value {
    isi["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id)
        .unwrap_or_else(|| panic!("{id} tidak ada: {isi}"))
}

fn dataset_jadwal<'a>(isi: &'a Value, sumber: &str, dataset: &str) -> &'a Value {
    isi["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["sumber"] == sumber && i["dataset"] == dataset)
        .unwrap_or_else(|| panic!("{sumber}/{dataset} tidak ada: {isi}"))
}

#[tokio::test]
async fn published_indicators_are_listed_scheduled_and_summarised_for_the_board() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(&url)).await.expect("koneksi basis data uji");
    bersihkan(&pool).await;
    let app = router(G1LiveDeps { ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))), ..G1LiveDeps::default() });

    let hari = hari_ini_wib(Utc::now());
    let y = hari.year();
    let (m0, m1, m2) = (bulan(hari, 0), bulan(hari, 1), bulan(hari, 2));

    // Runs of this morning make the BPS datasets fresh, whatever the copied database holds.
    for ds in ["bps_pertanian", "bps_neraca", "bps_inflasi", "bps_tenaga_kerja"] {
        run(&pool, ds, "BPS", ds, 0, "FRESH", Some(m0), "baru 9").await;
    }

    // Published the way the crawler does it, run after run.
    let pertanian = [
        baris("bps_pertanian", "ntp", "nilai_tukar_petani", "11", m2, "BULANAN", 127.5, "indeks"),
        baris("bps_pertanian", "ntp", "nilai_tukar_petani", "11", m1, "BULANAN", 128.9, "indeks"),
        baris("bps_pertanian", "ntp", "nilai_tukar_petani", "11", m0, "BULANAN", 128.92, "indeks"),
        baris("bps_pertanian", "ntp", "nilai_tukar_petani", "0000", m0, "BULANAN", 123.1, "indeks"),
        baris("bps_pertanian", "produksi_padi", "produksi_padi", "11", tahun(y - 6), "TAHUNAN", 1_600_000.0, "ton"),
        baris("bps_pertanian", "produksi_padi", "produksi_padi", "11", tahun(y - 5), "TAHUNAN", 1_500_000.0, "ton"),
    ];
    let katalog_pertanian = [
        katalog("bps_pertanian", "ntp", "nilai_tukar_petani", "Nilai Tukar Petani (NTP, 2018=100)", "PERTANIAN", "indeks", "BULANAN"),
        katalog("bps_pertanian", "produksi_padi", "produksi_padi", "Produksi padi (ton)", "PERTANIAN", "ton", "TAHUNAN"),
    ];
    let ditulis = upsert_indikator_makro(&pool, "BPS", "uji-makro:r1", &pertanian, &katalog_pertanian).await.unwrap();
    assert_eq!(ditulis, 6);
    // The same crawl again writes nothing; a revision by BPS replaces one figure.
    assert_eq!(upsert_indikator_makro(&pool, "BPS", "uji-makro:r2", &pertanian, &katalog_pertanian).await.unwrap(), 0);
    let mut revisi = pertanian.clone();
    revisi[1].nilai = 128.9;
    revisi[0].nilai = 127.6;
    assert_eq!(upsert_indikator_makro(&pool, "BPS", "uji-makro:r3", &revisi, &[]).await.unwrap(), 1);
    let (run_id, diubah): (String, bool) = sqlx::query_as(
        "SELECT run_id::text, diperbarui_pada > diambil_pada FROM indikator_makro
          WHERE sumber = 'BPS' AND kunci = 'ntp' AND wilayah_kode = '11' AND periode = $1",
    )
    .bind(m2)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((run_id.as_str(), diubah), ("uji-makro:r3", true));

    let mut neraca = Vec::new();
    for (kode, adhb, adhk) in [("1101", [1_000.0, 1_100.0], [800.0, 840.0]), ("1171", [3_000.0, 3_300.0], [2_200.0, 2_310.0])] {
        for (i, yy) in [y - 3, y - 2].into_iter().enumerate() {
            neraca.push(baris("bps_neraca", "pdrb_adhb", "pdrb_atas_dasar_harga_berlaku", kode, tahun(yy), "TAHUNAN", adhb[i], "miliar Rp"));
            neraca.push(baris("bps_neraca", "pdrb_adhk", "pdrb_atas_dasar_harga_konstan", kode, tahun(yy), "TAHUNAN", adhk[i], "miliar Rp"));
        }
        neraca.push(baris("bps_neraca", "pertumbuhan_ekonomi", "laju_pertumbuhan_pdrb", kode, tahun(y - 2), "TAHUNAN", 5.0, "persen"));
    }
    neraca.push(baris("bps_inflasi", "inflasi_yoy", "inflasi_year_on_year", "11", m1, "BULANAN", 2.4, "persen"));
    neraca.push(baris("bps_inflasi", "inflasi_yoy", "inflasi_year_on_year", "11", m0, "BULANAN", 2.14, "persen"));
    upsert_indikator_makro(&pool, "BPS", "uji-makro:r4", &neraca, &[]).await.unwrap();

    let tabel = [IndikatorMakroRow {
        dataset: "bps_tbl_35_konsumsi_padi_padian".into(),
        kunci: "uji_konsumsi_padi:beras".into(),
        indikator: "uji_konsumsi_padi_beras".into(),
        wilayah_kode: "1171".into(),
        periode: tahun(y - 1),
        frekuensi: "TAHUNAN".into(),
        nilai: 1.62,
        satuan: "kg".into(),
        url_sumber: "https://www.bps.go.id/id/statistics-table/2/uji.html".into(),
    }];
    let katalog_tabel = [KatalogIndikatorRow {
        domain_bps: None,
        var_id: None,
        turvar: None,
        url_tabel: Some("https://www.bps.go.id/id/statistics-table/2/uji.html".into()),
        ..katalog("bps_tbl_35_konsumsi_padi_padian", "uji_konsumsi_padi:beras", "uji_konsumsi_padi_beras", "Konsumsi padi-padian — Beras", "KONSUMSI", "kg", "TAHUNAN")
    }];
    upsert_indikator_makro(&pool, "BPS_TABLES", "uji-makro:r5", &tabel, &katalog_tabel).await.unwrap();

    // Datasets of a test source, one per status (unknown datasets are daily with a three-day SLA).
    let hari_lalu = |n: i64| hari - Duration::days(n);
    run(&pool, "valid", SUMBER_UJI, "ds_valid", 0, "FRESH", Some(hari_lalu(1)), "baru 3").await;
    run(&pool, "tempo", SUMBER_UJI, "ds_tempo", 72, "FRESH", Some(hari_lalu(5)), "baru 3").await;
    run(&pool, "basi", SUMBER_UJI, "ds_basi", 240, "FRESH", Some(hari_lalu(11)), "baru 3").await;
    run(&pool, "gagal-1", SUMBER_UJI, "ds_gagal", 48, "FRESH", Some(hari_lalu(2)), "baru 3").await;
    run(&pool, "gagal-2", SUMBER_UJI, "ds_gagal", 1, "ERROR", None, "HTTP 503 dari sumber uji").await;
    run(&pool, "skip", SUMBER_UJI, "ds_skip", 1, "SKIPPED", None, "DILEWATI: kunci uji belum diisi; tindakan: isi KUNCI_UJI").await;
    run(&pool, "kosong", SUMBER_UJI, "ds_kosong", 1, "STALE_CARRIED_FORWARD", None, "baru 0").await;

    // ── /v1/indikator ──
    let (status, semua) = get(&app, "/v1/indikator", Some(LIHAT), false).await;
    assert_eq!(status, StatusCode::OK, "{semua}");
    let items = semua["data"]["items"].as_array().unwrap();
    let ringkasan = &semua["data"]["ringkasan"];
    assert_eq!(ringkasan["indikator"].as_u64(), Some(items.len() as u64));
    let per_status: u64 = ["valid", "menunggu_sumber", "jatuh_tempo", "kedaluwarsa", "gagal", "tidak_aktif", "belum_ada_data"]
        .iter()
        .map(|k| ringkasan[*k].as_u64().unwrap())
        .sum();
    assert_eq!(per_status, items.len() as u64, "{ringkasan}");
    // Every BPS key of the catalogue is listed, with or without data.
    assert!(items.iter().filter(|i| i["sumber"] == "BPS").count() >= 17);
    let ntp = item(&semua, "BPS:ntp");
    println!(
        "CONTOH /v1/indikator: {}",
        serde_json::json!({ "code": semua["code"], "data": { "dihitung_pada": semua["data"]["dihitung_pada"],
            "ringkasan": ringkasan, "items": [ntp] } })
    );
    assert_eq!(ntp["nama"], "Nilai Tukar Petani (NTP, 2018=100)");
    assert_eq!((ntp["kategori"].as_str(), ntp["frekuensi"].as_str()), (Some("PERTANIAN"), Some("BULANAN")));
    assert_eq!(ntp["tabel_sumber"]["var_id"], "1741");
    assert_eq!(ntp["tabel_sumber"]["domain"], "1100");
    assert_eq!(ntp["cakupan_wilayah"], serde_json::json!(["0000", "11"]));
    assert_eq!((ntp["jumlah_wilayah"].as_u64(), ntp["jumlah_observasi"].as_u64()), (Some(2), Some(4)));
    assert_eq!(ntp["periode_awal"], m2.to_string());
    assert_eq!(ntp["periode_terakhir"], m0.to_string());
    let nt = &ntp["nilai_terakhir"];
    assert_eq!((nt["wilayah_kode"].as_str(), nt["wilayah_nama"].as_str()), (Some("11"), Some("Provinsi Aceh")));
    assert_eq!((nt["nilai"].as_f64(), nt["nilai_sebelumnya"].as_f64()), (Some(128.92), Some(128.9)));
    assert_eq!((nt["perubahan"].as_f64(), nt["jenis_perubahan"].as_str()), (Some(0.02), Some("PERSEN")));
    assert_eq!(ntp["jadwal"]["status"], "VALID");
    assert_eq!(ntp["jadwal"]["wajib_tarik"], false);
    assert_eq!(ntp["jadwal"]["sla_hari"], 35);
    assert_eq!(ntp["jadwal"]["jadwal_rilis"], "Bulanan, sekitar tanggal 5 bulan berikutnya");
    let padi = item(&semua, "BPS:produksi_padi");
    assert_eq!(padi["jadwal"]["status"], "MENUNGGU_SUMBER");
    assert_eq!(padi["jadwal"]["tarik_ulang_pada"], (hari + Duration::days(1)).to_string());
    let yoy = item(&semua, "BPS:inflasi_yoy");
    assert_eq!((yoy["nilai_terakhir"]["perubahan"].as_f64(), yoy["nilai_terakhir"]["jenis_perubahan"].as_str()), (Some(-0.26), Some("POIN")));
    // Without a province row the headline is the smallest region code.
    assert_eq!(item(&semua, "BPS:pdrb_adhk")["nilai_terakhir"]["wilayah_kode"], "1101");
    assert_eq!(item(&semua, "BPS:pdrb_adhk")["nilai_terakhir"]["wilayah_nama"], "Kabupaten Simeulue");
    // A key without data, and the one left out of the crawl on purpose.
    let ihk = item(&semua, "BPS:ihk");
    assert_eq!((ihk["jumlah_observasi"].as_u64(), &ihk["nilai_terakhir"]), (Some(0), &Value::Null));
    assert_eq!(ihk["jadwal"]["status"], "BELUM_ADA_DATA");
    assert_eq!(item(&semua, "BPS:pengeluaran_makanan")["jadwal"]["status"], "TIDAK_AKTIF");
    let tbl = item(&semua, "BPS_TABLES:uji_konsumsi_padi:beras");
    assert_eq!((tbl["tabel_sumber"]["var_id"].as_str(), tbl["tabel_sumber"]["judul"].as_str()), (None, Some("Tabel Konsumsi padi-padian — Beras")));
    assert_eq!(tbl["nilai_terakhir"]["wilayah_nama"], "Kota Banda Aceh");

    let (_, saring) = get(&app, "/v1/indikator?kategori=pertanian&sumber=bps", Some(LIHAT), false).await;
    let id: Vec<&str> = saring["data"]["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(id, ["BPS:ntp", "BPS:produksi_padi"]);
    let (_, cari) = get(&app, "/v1/indikator?q=TUKAR%20petani", Some(LIHAT), false).await;
    assert_eq!(cari["data"]["items"].as_array().unwrap().len(), 1);
    let (_, tabel_saja) = get(&app, "/v1/indikator?sumber=BPS_TABLES", Some(LIHAT), false).await;
    assert!(tabel_saja["data"]["items"].as_array().unwrap().iter().all(|i| i["sumber"] == "BPS_TABLES"));
    // A status narrows the items but not the summary.
    let (_, menunggu) = get(&app, "/v1/indikator?status=menunggu_sumber", Some(LIHAT), false).await;
    let daftar = menunggu["data"]["items"].as_array().unwrap();
    assert!(daftar.iter().all(|i| i["jadwal"]["status"] == "MENUNGGU_SUMBER") && daftar.iter().any(|i| i["id"] == "BPS:produksi_padi"));
    assert_eq!(menunggu["data"]["ringkasan"], semua["data"]["ringkasan"]);

    // ── /v1/indikator/{id} ──
    let (status, detail) = get(&app, "/v1/indikator/BPS%3Antp", Some(LIHAT), false).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    println!("CONTOH /v1/indikator/BPS%3Antp: {}", serde_json::to_string(&detail["data"]).unwrap());
    let d = &detail["data"];
    assert_eq!(d["id"], "BPS:ntp");
    let seri = d["seri"].as_array().unwrap();
    assert_eq!((seri[0]["wilayah_kode"].as_str(), seri[1]["wilayah_kode"].as_str()), (Some("11"), Some("0000")));
    assert_eq!(seri[1]["wilayah_nama"], "Indonesia");
    let titik: Vec<(String, f64)> = seri[0]["titik"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["periode"].as_str().unwrap().to_string(), t["nilai"].as_f64().unwrap()))
        .collect();
    assert_eq!(titik, [(m2.to_string(), 127.6), (m1.to_string(), 128.9), (m0.to_string(), 128.92)]);
    let riwayat = d["riwayat_tarik"].as_array().unwrap();
    assert!(!riwayat.is_empty() && riwayat.len() <= 10);
    assert_eq!(riwayat[0]["run_id"], "uji-makro:bps_pertanian");
    assert!(d["deskripsi"].as_str().unwrap().contains("variabel 1741 domain 1100"), "{}", d["deskripsi"]);
    let (status, _) = get(&app, "/v1/indikator/BPS_TABLES%3Auji_konsumsi_padi%3Aberas", Some(LIHAT), false).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get(&app, "/v1/indikator/BPS%3Atidak_ada", Some(LIHAT), false).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // ── /v1/jadwal-data ──
    let (status, jadwal) = get(&app, "/v1/jadwal-data", Some(LIHAT), false).await;
    assert_eq!(status, StatusCode::OK, "{jadwal}");
    let items = jadwal["data"]["items"].as_array().unwrap();
    assert_eq!(jadwal["data"]["ringkasan"]["dataset"].as_u64(), Some(items.len() as u64));
    assert!(items.iter().all(|i| i["dataset"] != "mlv2-shadow-seed"));
    let cek = |ds: &str, status: &str, wajib: bool| {
        let j = &dataset_jadwal(&jadwal, SUMBER_UJI, ds)["jadwal"];
        assert_eq!((j["status"].as_str(), j["wajib_tarik"].as_bool()), (Some(status), Some(wajib)), "{ds}: {j}");
        j.clone()
    };
    cek("ds_valid", "VALID", false);
    let tempo = cek("ds_tempo", "JATUH_TEMPO", true);
    assert_eq!(tempo["tarik_ulang_pada"], hari.to_string());
    cek("ds_basi", "KEDALUWARSA", true);
    let gagal = cek("ds_gagal", "GAGAL", true);
    assert!(gagal["rekomendasi"].as_str().unwrap().contains("HTTP 503 dari sumber uji"), "{gagal}");
    let skip = cek("ds_skip", "TIDAK_AKTIF", false);
    assert_eq!(skip["rekomendasi"], "Isi KUNCI_UJI. Alasan dilewati: kunci uji belum diisi.");
    assert_eq!(skip["tarik_ulang_pada"], Value::Null);
    cek("ds_kosong", "BELUM_ADA_DATA", false);
    // What must be pulled comes first.
    let urutan: Vec<&str> = items
        .iter()
        .filter(|i| i["sumber"] == SUMBER_UJI)
        .map(|i| i["dataset"].as_str().unwrap())
        .collect();
    assert_eq!(urutan, ["ds_gagal", "ds_basi", "ds_tempo", "ds_kosong", "ds_valid", "ds_skip"]);
    let wajib: Vec<bool> = items.iter().map(|i| i["jadwal"]["wajib_tarik"].as_bool().unwrap()).collect();
    assert!(wajib.windows(2).all(|w| w[0] >= w[1]), "wajib_tarik first");
    // A BPS dataset takes its most urgent indicator: rice production waits for BPS while NTP is current.
    let pertanian = dataset_jadwal(&jadwal, "BPS", "bps_pertanian");
    println!(
        "CONTOH /v1/jadwal-data: {}",
        serde_json::json!({ "code": jadwal["code"], "data": { "dihitung_pada": jadwal["data"]["dihitung_pada"],
            "ringkasan": jadwal["data"]["ringkasan"], "items": [pertanian, dataset_jadwal(&jadwal, SUMBER_UJI, "ds_gagal"),
            dataset_jadwal(&jadwal, SUMBER_UJI, "ds_skip")] } })
    );
    assert_eq!(pertanian["nama"], "NTP & produksi padi (BPS WebAPI)");
    assert_eq!(pertanian["jumlah_indikator"], 2);
    assert_eq!(pertanian["jadwal"]["status"], "MENUNGGU_SUMBER");
    assert!(pertanian["jadwal"]["rekomendasi"].as_str().unwrap().starts_with("Produksi padi (ton): Periode tahun"));
    // A BPS dataset nothing was published for yet is judged on its crawl runs: wages were pulled this morning.
    let kerja = &dataset_jadwal(&jadwal, "BPS", "bps_tenaga_kerja")["jadwal"];
    assert_eq!(dataset_jadwal(&jadwal, "BPS", "bps_tenaga_kerja")["jumlah_indikator"], 3);
    assert_eq!(kerja["periode_terakhir"], m0.to_string(), "{kerja}");
    assert_ne!(kerja["status"], "BELUM_ADA_DATA", "{kerja}");

    // ── /v1/dashboard/eksekutif/makro ──
    let (status, makro) = get(&app, "/v1/dashboard/eksekutif/makro", Some(EKSEKUTIF), false).await;
    assert_eq!(status, StatusCode::OK, "{makro}");
    let (_, makro_staging) = get(&app, "/v1/dashboard/eksekutif/makro", Some(EKSEKUTIF), true).await;
    assert_eq!(makro_staging["data"]["kelompok"], makro["data"]["kelompok"], "same macro data in both modes");
    let kelompok = makro["data"]["kelompok"].as_array().unwrap();
    let urut: Vec<&str> = kelompok.iter().map(|k| k["kategori"].as_str().unwrap()).collect();
    assert_eq!(urut, ["INFLASI_HARGA", "PERTANIAN", "EKONOMI_REGIONAL"]);
    assert_eq!(kelompok[1]["judul"], "Pertanian & pangan");
    let semua_id: Vec<&str> = kelompok
        .iter()
        .flat_map(|k| k["indikator"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()))
        .collect();
    assert_eq!(
        semua_id,
        ["BPS:inflasi_yoy", "BPS:ntp", "BPS:produksi_padi", "BPS:pdrb_adhb", "BPS:pdrb_adhk", "BPS:pertumbuhan_ekonomi"]
    );
    let ntp = &kelompok[1]["indikator"][0];
    println!("CONTOH /v1/dashboard/eksekutif/makro: {}", serde_json::to_string(&makro["data"]).unwrap());
    assert_eq!((ntp["wilayah_kode"].as_str(), ntp["nilai"].as_f64(), ntp["agregat"].as_str()), (Some("11"), Some(128.92), None));
    assert_eq!(ntp["pembanding"]["nama"], "Indonesia");
    assert_eq!(ntp["pembanding"]["nilai"], 123.1);
    assert_eq!(ntp["tren"].as_array().unwrap().len(), 3);
    assert_eq!(ntp["per_wilayah"], serde_json::json!([]));
    assert_eq!(ntp["jadwal"]["status"], "VALID");
    let ekonomi = kelompok[2]["indikator"].as_array().unwrap();
    let adhk = &ekonomi[1];
    assert_eq!((adhk["wilayah_kode"].as_str(), adhk["agregat"].as_str()), (Some("11"), Some("JUMLAH_KABKOTA")));
    assert_eq!((adhk["nilai"].as_f64(), adhk["nilai_sebelumnya"].as_f64()), (Some(3_150.0), Some(3_000.0)));
    assert_eq!((adhk["perubahan"].as_f64(), adhk["jenis_perubahan"].as_str()), (Some(5.0), Some("PERSEN")));
    let wilayah: Vec<(&str, f64)> = adhk["per_wilayah"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| (w["wilayah_kode"].as_str().unwrap(), w["nilai"].as_f64().unwrap()))
        .collect();
    assert_eq!(wilayah, [("1171", 2_310.0), ("1101", 840.0)]);
    assert_eq!(adhk["per_wilayah"][0]["wilayah_nama"], "Kota Banda Aceh");
    let tumbuh = &ekonomi[2];
    assert_eq!((tumbuh["agregat"].as_str(), tumbuh["nilai"].as_f64(), tumbuh["satuan"].as_str()), (Some("DIHITUNG_DARI_ADHK"), Some(5.0), Some("persen")));
    assert_eq!(tumbuh["periode"], tahun(y - 2).to_string());
    let catatan = makro["data"]["catatan"].as_array().unwrap();
    assert!(catatan.iter().any(|c| c == "PDRB provinsi = jumlah 2 kab/kota (BPS tidak menerbitkan baris provinsi di tabel ini)."), "{catatan:?}");
    assert!(catatan.iter().any(|c| c.as_str().unwrap().starts_with("Pertumbuhan ekonomi provinsi dihitung dari jumlah PDRB ADHK")));

    bersihkan(&pool).await;
    sqlx::query("DELETE FROM crawl_runs WHERE sumber = $1").bind(SUMBER_UJI).execute(&pool).await.unwrap();
}

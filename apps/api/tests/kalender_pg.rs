//! Kalender Aceh (`/v1/kalender/*`) over HTTP: permissions, refusals with their codes, the two-person flow, revisions
//! of approved rows, disaster phases, copying a year, import, and the calendar version the ML cycles record.
//!
//! The database part needs `TEST_DATABASE_URL` with every migration and the reference seeds, and writes into it, so
//! give it a throwaway database.
#![allow(deprecated)]

use std::sync::Arc;

use api::build_live_router;
use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

const LIHAT: &[&str] = &["kalender.lihat"];
const KELOLA: &[&str] = &["kalender.lihat", "kalender.kelola"];
const SEMUA: &[&str] = &["kalender.lihat", "kalender.kelola", "kalender.setujui"];

#[derive(Clone)]
struct Orang(String, &'static [&'static str]);

impl Orang {
    fn principal(&self) -> Principal {
        Principal {
            user_id: self.0.clone(),
            role: "MANAJER_DATA".into(),
            permissions: self.1.iter().map(|p| (*p).to_string()).collect(),
            session_id: Some("s-kalender".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        }
    }
}

async fn mentah(
    app: &Router,
    metode: &str,
    alamat: &str,
    badan: Option<Value>,
    siapa: Option<&Orang>,
    kunci: Option<&str>,
) -> (StatusCode, http::HeaderMap, Vec<u8>) {
    let mut req = Request::builder()
        .method(metode)
        .uri(alamat)
        .header("content-type", "application/json");
    if let Some(k) = kunci {
        req = req.header("idempotency-key", k);
    }
    let mut req = req
        .body(badan.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    if let Some(o) = siapa {
        req.extensions_mut().insert(o.principal());
    }
    let resp = app.clone().oneshot(req).await.unwrap();
    let (status, kepala) = (resp.status(), resp.headers().clone());
    (
        status,
        kepala,
        to_bytes(resp.into_body(), 8 * 1024 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
}

async fn kirim(
    app: &Router,
    metode: &str,
    alamat: &str,
    badan: Option<Value>,
    siapa: &Orang,
) -> (StatusCode, Value) {
    let (status, _, isi) = mentah(app, metode, alamat, badan, Some(siapa), None).await;
    (status, serde_json::from_slice(&isi).unwrap_or(Value::Null))
}

/// The `data` of an answer that must have this status.
async fn harus(
    app: &Router,
    metode: &str,
    alamat: &str,
    badan: Option<Value>,
    siapa: &Orang,
    status: u16,
) -> Value {
    let (ada, isi) = kirim(app, metode, alamat, badan, siapa).await;
    assert_eq!(ada.as_u16(), status, "{metode} {alamat}: {isi}");
    isi["data"].clone()
}

async fn ditolak(
    app: &Router,
    metode: &str,
    alamat: &str,
    badan: Option<Value>,
    siapa: &Orang,
    status: u16,
    kode: &str,
) {
    let (ada, isi) = kirim(app, metode, alamat, badan, siapa).await;
    assert_eq!(
        (ada.as_u16(), isi["code"].as_str()),
        (status, Some(kode)),
        "{metode} {alamat}: {isi}"
    );
}

fn router(live: G1LiveDeps) -> Router {
    build_live_router(AdminAccessConfig::default(), None, live, None, 1000).unwrap()
}

#[tokio::test]
async fn every_route_asks_for_its_permission() {
    let app = router(G1LiveDeps::default());
    let id = Uuid::new_v4().to_string();
    for (metode, jalur, izin, ..) in http_api::kalender::KALENDER_ROUTE_SPECS {
        let alamat = jalur.replace("{id}", &Uuid::new_v4().to_string());
        // Behind the authentication layer of the server; here the handler itself refuses once the body is read.
        if matches!(metode.as_str(), "GET" | "DELETE") {
            let (status, ..) = mentah(&app, metode.as_str(), &alamat, None, None, None).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{metode} {jalur}");
        }
        let kurang: &[&str] = match *izin {
            "kalender.lihat" => &["harga.lihat"],
            "kalender.kelola" => LIHAT,
            _ => KELOLA,
        };
        let (status, _) = kirim(
            &app,
            metode.as_str(),
            &alamat,
            Some(json!({})),
            &Orang(id.clone(), kurang),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{metode} {jalur}");
    }
}

async fn siapkan() -> Option<(Router, PgPool, Orang, Orang)> {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("TEST_DATABASE_URL kosong; bagian PostgreSQL dilewati");
        return None;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let mut id = Vec::new();
    for nama in ["Pengaju Uji", "Penyetuju Uji"] {
        let uid: Uuid = sqlx::query_scalar(
            "INSERT INTO pengguna (nama, email, peran, lapis, lembaga)
             VALUES ($1, $2, 'MANAJER_DATA', 'MANAJERIAL', 'Uji') RETURNING id",
        )
        .bind(nama)
        .bind(format!("{}@uji.invalid", Uuid::new_v4()))
        .fetch_one(&pool)
        .await
        .unwrap();
        id.push(uid.to_string());
    }
    let live = G1LiveDeps {
        ops_05_10: Some(Arc::new(PgOps0510::new(pool.clone()))),
        ..G1LiveDeps::default()
    };
    // Both hold every permission: only the four-eyes rule keeps them apart.
    Some((
        router(live),
        pool,
        Orang(id[0].clone(), SEMUA),
        Orang(id[1].clone(), SEMUA),
    ))
}

fn seri(awalan: &str) -> String {
    format!(
        "{awalan}_{}",
        Uuid::new_v4().simple().to_string()[..8].to_uppercase()
    )
}

fn acara(seri: &str, mulai: &str, selesai: &str) -> Value {
    json!({ "seri_kode": seri, "nama": format!("Acara {seri}"), "kategori": "EVENT", "tanggal_mulai": mulai,
        "tanggal_selesai": selesai, "kepastian": "PERKIRAAN", "diketahui_pada": "2026-01-01", "cakupan": "PROVINSI" })
}

async fn versi_kalender(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT versi FROM kalender_versi")
        .fetch_one(pool)
        .await
        .unwrap()
}

fn jalur(p: &Value, akhir: &str) -> String {
    format!("/v1/kalender/{}{akhir}", p["id"].as_str().unwrap())
}

async fn setujui(app: &Router, p: &Value, a: &Orang, b: &Orang) -> Value {
    let p = harus(
        app,
        "POST",
        &jalur(p, "/ajukan"),
        Some(json!({ "versi": p["versi"] })),
        a,
        200,
    )
    .await;
    harus(
        app,
        "POST",
        &jalur(&p, "/setujui"),
        Some(json!({ "versi": p["versi"] })),
        b,
        200,
    )
    .await
}

/// One test function: the parts share the calendar version, so they run in order.
#[tokio::test]
async fn calendar_against_postgres() {
    let Some((app, pool, a, b)) = siapkan().await else {
        return;
    };
    alur_dua_orang(&app, &pool, &a, &b).await;
    dasar_hukum(&app, &a).await;
    fase_bencana(&app, &pool, &a, &b).await;
    salin_dan_kelengkapan(&app, &pool, &a).await;
    impor_dan_ekspor(&app, &pool, &a).await;
    dampak(&app, &a).await;
}

async fn alur_dua_orang(app: &Router, pool: &PgPool, a: &Orang, b: &Orang) {
    let s = seri("ACARA");
    let awal = versi_kalender(pool).await;
    let p = harus(
        app,
        "POST",
        "/v1/kalender",
        Some(acara(&s, "2027-07-01", "2027-07-03")),
        a,
        201,
    )
    .await;
    assert_eq!(
        (p["status"].as_str(), p["asal"].as_str()),
        (Some("DRAF"), Some("MANUAL"))
    );
    ditolak(
        app,
        "POST",
        "/v1/kalender",
        Some(acara(&s, "2027-07-01", "2027-07-02")),
        a,
        409,
        "KALENDER_DUPLIKAT",
    )
    .await;
    let (status, _) = kirim(
        app,
        "POST",
        "/v1/kalender",
        Some(acara(&s, "2027-07-05", "2027-07-02")),
        a,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let hilang = format!("/v1/kalender/{}", Uuid::new_v4());
    assert_eq!(kirim(app, "GET", &hilang, None, a).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        kirim(app, "GET", "/v1/kalender/bukan-uuid", None, a).await.0,
        StatusCode::NOT_FOUND
    );

    let u = harus(
        app,
        "PATCH",
        &jalur(&p, ""),
        Some(json!({ "versi": 1, "nama": "Acara diubah" })),
        a,
        200,
    )
    .await;
    ditolak(
        app,
        "PATCH",
        &jalur(&p, ""),
        Some(json!({ "versi": 1, "nama": "Terlambat" })),
        b,
        409,
        "KALENDER_VERSI_BASI",
    )
    .await;
    ditolak(
        app,
        "POST",
        &jalur(&p, "/setujui"),
        Some(json!({ "versi": u["versi"] })),
        b,
        409,
        "KALENDER_STATUS",
    )
    .await;
    let u = harus(
        app,
        "POST",
        &jalur(&p, "/ajukan"),
        Some(json!({ "versi": u["versi"] })),
        a,
        200,
    )
    .await;
    ditolak(
        app,
        "POST",
        &jalur(&p, "/setujui"),
        Some(json!({ "versi": u["versi"] })),
        a,
        403,
        "KALENDER_PENGAJU",
    )
    .await;
    assert_eq!(versi_kalender(pool).await, awal, "belum ada yang disetujui");
    let (status, _) = kirim(
        app,
        "POST",
        &jalur(&p, "/tolak"),
        Some(json!({ "versi": u["versi"] })),
        b,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "menolak wajib beralasan");
    let u = harus(
        app,
        "POST",
        &jalur(&p, "/setujui"),
        Some(json!({ "versi": u["versi"] })),
        b,
        200,
    )
    .await;
    assert_eq!(u["status"], "DISETUJUI");
    let disetujui = versi_kalender(pool).await;
    assert_eq!(disetujui, awal + 1);

    // A change of an approved row is a revision; the approved one counts until the revision is approved.
    let r = harus(
        app,
        "PATCH",
        &jalur(&u, ""),
        Some(json!({ "versi": u["versi"], "tanggal_selesai": "2027-07-04" })),
        a,
        200,
    )
    .await;
    assert_eq!(
        (r["status"].as_str(), &r["menggantikan_id"]),
        (Some("DRAF"), &u["id"])
    );
    assert!(r["kode"].as_str().unwrap().ends_with("-R2"), "{}", r["kode"]);
    ditolak(
        app,
        "PATCH",
        &jalur(&u, ""),
        Some(json!({ "versi": u["versi"], "nama": "Dua kali" })),
        a,
        409,
        "KALENDER_STATUS",
    )
    .await;
    let hapus = jalur(&u, &format!("?versi={}&alasan=batal", u["versi"]));
    ditolak(app, "DELETE", &hapus, None, a, 409, "KALENDER_STATUS").await;
    let d = harus(app, "GET", &jalur(&r, ""), None, a, 200).await;
    assert_eq!(d["sebelumnya"]["tanggal_selesai"], "2027-07-03");
    let r = setujui(app, &r, a, b).await;
    let lama = harus(app, "GET", &jalur(&u, ""), None, a, 200).await;
    assert_eq!(
        (lama["status"].as_str(), r["status"].as_str()),
        (Some("DIARSIPKAN"), Some("DISETUJUI"))
    );

    // A cycle belongs to the row that counted at its version.
    for (id, versi) in [("UJI-KAL-1", disetujui), ("UJI-KAL-2", disetujui + 1)] {
        sqlx::query(
            "INSERT INTO ml_training_cycles (cycle_id, cycle_timestamp, data_cutoff, status, kalender_versi)
             VALUES ($1, now(), CURRENT_DATE, 'BERHASIL', $2)
             ON CONFLICT (cycle_id) DO UPDATE SET kalender_versi = EXCLUDED.kalender_versi",
        )
        .bind(id)
        .bind(versi)
        .execute(pool)
        .await
        .unwrap();
    }
    for (p, cycle) in [(&u, "UJI-KAL-1"), (&r, "UJI-KAL-2")] {
        let d = harus(app, "GET", &jalur(p, ""), None, a, 200).await;
        assert_eq!(
            (&d["siklus_ml"]["jumlah"], &d["siklus_ml"]["terakhir"]["cycle_id"]),
            (&json!(1), &json!(cycle))
        );
    }
    sqlx::query("DELETE FROM ml_training_cycles WHERE cycle_id LIKE 'UJI-KAL-%'")
        .execute(pool)
        .await
        .unwrap();

    let riwayat = harus(app, "GET", &jalur(&r, "/riwayat"), None, a, 200).await;
    let aksi: Vec<&str> = riwayat
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["aksi"].as_str().unwrap())
        .collect();
    assert_eq!(
        aksi,
        ["SETUJUI", "AJUKAN", "REVISI", "SETUJUI", "AJUKAN", "UBAH", "BUAT"]
    );
    assert_eq!(riwayat[0]["sebelum"]["tanggal_selesai"], "2027-07-03");
    assert_eq!(riwayat[0]["sesudah"]["tanggal_selesai"], "2027-07-04");
    assert_eq!(riwayat[0]["aktor_nama"], "Penyetuju Uji");

    // An approved row is archived, with a reason; a draft is deleted.
    let tanpa = jalur(&r, &format!("?versi={}", r["versi"]));
    assert_eq!(
        kirim(app, "DELETE", &tanpa, None, a).await.0,
        StatusCode::BAD_REQUEST
    );
    let h = harus(app, "DELETE", &format!("{tanpa}&alasan=batal"), None, a, 200).await;
    assert_eq!(h["hasil"], "DIARSIPKAN");
    let versi = versi_kalender(pool).await;
    let d = harus(
        app,
        "POST",
        "/v1/kalender",
        Some(acara(&s, "2027-07-01", "2027-07-03")),
        a,
        201,
    )
    .await;
    let h = harus(app, "DELETE", &jalur(&d, "?versi=1"), None, a, 200).await;
    assert_eq!(h["hasil"], "DIHAPUS");
    assert_eq!(
        versi_kalender(pool).await,
        versi,
        "draf tidak mengubah kalender model"
    );
}

async fn dasar_hukum(app: &Router, a: &Orang) {
    let mut libur = acara(&seri("LIBUR"), "2027-09-01", "2027-09-01");
    libur["kategori"] = json!("LIBUR_DAERAH");
    let p = harus(app, "POST", "/v1/kalender", Some(libur), a, 201).await;
    ditolak(
        app,
        "POST",
        &jalur(&p, "/ajukan"),
        Some(json!({ "versi": 1 })),
        a,
        400,
        "KALENDER_REGULASI_WAJIB",
    )
    .await;
    let nomor = Uuid::new_v4().to_string();
    let isi = json!({ "jenis": "KEPGUB", "nomor": nomor, "tahun": 2027, "tentang": "Libur uji" });
    let r = harus(app, "POST", "/v1/kalender/regulasi", Some(isi.clone()), a, 201).await;
    ditolak(
        app,
        "POST",
        "/v1/kalender/regulasi",
        Some(isi.clone()),
        a,
        409,
        "KALENDER_DUPLIKAT",
    )
    .await;
    let alamat = format!("/v1/kalender/regulasi/{}", r["id"].as_str().unwrap());
    let mut ubah = isi;
    ubah["versi"] = json!(1);
    ubah["status"] = json!("DIUBAH");
    assert_eq!(
        harus(app, "PATCH", &alamat, Some(ubah.clone()), a, 200).await["status"],
        "DIUBAH"
    );
    ditolak(app, "PATCH", &alamat, Some(ubah), a, 409, "KALENDER_VERSI_BASI").await;
    let p = harus(
        app,
        "PATCH",
        &jalur(&p, ""),
        Some(json!({ "versi": 1, "regulasi_id": r["id"] })),
        a,
        200,
    )
    .await;
    ditolak(app, "DELETE", &alamat, None, a, 409, "KALENDER_DIRUJUK").await;
    let p = harus(
        app,
        "POST",
        &jalur(&p, "/ajukan"),
        Some(json!({ "versi": p["versi"] })),
        a,
        200,
    )
    .await;
    let hapus = jalur(&p, &format!("?versi={}", p["versi"]));
    ditolak(app, "DELETE", &hapus, None, a, 409, "KALENDER_STATUS").await;
    let cari = harus(
        app,
        "GET",
        &format!("/v1/kalender/regulasi?q={nomor}"),
        None,
        a,
        200,
    )
    .await;
    assert_eq!(cari[0]["jumlah_peristiwa"], 1);
    let salah = json!({ "versi": p["versi"], "regulasi_id": Uuid::new_v4() });
    assert_ne!(
        kirim(app, "PATCH", &jalur(&p, ""), Some(salah), a).await.0,
        StatusCode::OK
    );
}

async fn fase_bencana(app: &Router, pool: &PgPool, a: &Orang, b: &Orang) {
    let mut isi = acara(&seri("BENCANA"), "2026-03-01", "2026-03-01");
    isi["kategori"] = json!("BENCANA");
    isi["tanggal_selesai"] = Value::Null;
    isi["diketahui_pada"] = json!("2026-03-01");
    isi["cakupan"] = json!("KABUPATEN");
    isi["kabupaten"] = json!(["1106", "1114"]);
    isi["bencana"] = json!({ "jenis": "BANJIR", "keparahan": "BERAT" });
    let p = harus(app, "POST", "/v1/kalender", Some(isi), a, 201).await;
    let fase = |kab: Value, mulai: &str, selesai: Value| {
        json!({ "kabupaten": kab, "fase": "TANGGAP_DARURAT", "mulai": mulai, "selesai": selesai,
            "diketahui_pada": "2026-03-01" })
    };
    let alamat = jalur(&p, "/fase");
    let f = harus(
        app,
        "POST",
        &alamat,
        Some(fase(json!(["1114", "1106"]), "2026-03-01", json!("2026-03-14"))),
        a,
        201,
    )
    .await;
    assert_eq!(f.as_array().unwrap().len(), 2);
    ditolak(
        app,
        "POST",
        &alamat,
        Some(fase(json!(["1106"]), "2026-03-14", Value::Null)),
        a,
        409,
        "KALENDER_FASE_TUMPANG_TINDIH",
    )
    .await;
    for salah in [
        fase(json!(["1171"]), "2026-04-01", Value::Null),
        fase(json!([]), "2026-04-01", Value::Null),
    ] {
        assert_eq!(
            kirim(app, "POST", &alamat, Some(salah), a).await.0,
            StatusCode::BAD_REQUEST
        );
    }
    let versi = versi_kalender(pool).await;
    let p = setujui(app, &p, a, b).await;
    let satu = format!("/v1/kalender/fase/{}", f[0]["id"].as_str().unwrap());
    let badan = json!({ "selesai": "2026-03-28", "diketahui_pada": "2026-03-13" });
    let baru = harus(app, "POST", &format!("{satu}/perpanjang"), Some(badan), a, 201).await;
    assert_eq!(
        (baru["mulai"].as_str(), &baru["perpanjangan_dari"]),
        (Some("2026-03-15"), &f[0]["id"])
    );
    assert_eq!(
        versi_kalender(pool).await,
        versi + 2,
        "persetujuan dan perpanjangan masing-masing menaikkan versi"
    );
    let kedua = format!("/v1/kalender/fase/{}", f[1]["id"].as_str().unwrap());
    let mundur = json!({ "versi": 1, "selesai": "2026-04-30" });
    assert_eq!(
        kirim(app, "PATCH", &kedua, Some(mundur), a).await.0,
        StatusCode::BAD_REQUEST
    );
    let f2 = harus(
        app,
        "PATCH",
        &kedua,
        Some(json!({ "versi": 1, "selesai": "2026-03-10" })),
        a,
        200,
    )
    .await;
    assert_eq!(f2["selesai"], "2026-03-10");
    ditolak(
        app,
        "DELETE",
        &format!("{kedua}?versi=2"),
        None,
        a,
        409,
        "KALENDER_STATUS",
    )
    .await;

    // Phases and road disruptions follow an approved revision.
    sqlx::query(
        "INSERT INTO gangguan_jalan (kode, judul, jenis, tingkat, lat, lng, radius_m, aktif, mulai, bencana_id)
         VALUES ($1, 'Jembatan uji', 'BANJIR', 'TUTUP_TOTAL', 5.0, 96.0, 500, true, '2026-03-01', $2)",
    )
    .bind(seri("UJI"))
    .bind(p["id"].as_str().unwrap().parse::<Uuid>().unwrap())
    .execute(pool)
    .await
    .unwrap();
    let r = harus(
        app,
        "PATCH",
        &jalur(&p, ""),
        Some(json!({ "versi": p["versi"], "nama": "Banjir uji" })),
        a,
        200,
    )
    .await;
    let r = setujui(app, &r, a, b).await;
    let d = harus(app, "GET", &jalur(&r, ""), None, a, 200).await;
    assert_eq!(
        (
            d["fase"].as_array().unwrap().len(),
            d["gangguan_jalan"].as_array().unwrap().len()
        ),
        (3, 1)
    );
    let semua = harus(app, "GET", "/v1/kalender/bencana", None, a, 200).await;
    let ini = semua
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == r["id"])
        .unwrap();
    assert_eq!(ini["fase"].as_array().unwrap().len(), 3);
}

async fn salin_dan_kelengkapan(app: &Router, pool: &PgPool, a: &Orang) {
    let hitung = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM kalender_peristiwa")
            .fetch_one(pool)
            .await
            .unwrap()
    };
    let awal = hitung().await;
    let badan = |pratinjau| Some(json!({ "dari_tahun": 2027, "pratinjau": pratinjau }));
    let coba = harus(app, "POST", "/v1/kalender/salin-tahun", badan(true), a, 200).await;
    assert_eq!(hitung().await, awal, "pratinjau tidak menulis");
    let hasil = harus(app, "POST", "/v1/kalender/salin-tahun", badan(false), a, 200).await;
    assert_eq!(hasil["dibuat"], coba["dibuat"]);
    let dibuat = hasil["dibuat"].as_array().unwrap();
    assert!(!dibuat.is_empty() && hitung().await == awal + dibuat.len() as i64);
    assert!(
        dibuat
            .iter()
            .all(|p| p["tanggal_mulai"].as_str().unwrap().starts_with("2028"))
    );
    assert!(
        dibuat
            .iter()
            .all(|p| p["kategori"] != "CUTI_BERSAMA" && p["kategori"] != "BENCANA")
    );
    let ulang = harus(app, "POST", "/v1/kalender/salin-tahun", badan(false), a, 200).await;
    assert_eq!(ulang["dibuat"], json!([]), "menyalin dua kali tidak menggandakan");

    let k = harus(app, "GET", "/v1/kalender/kelengkapan?tahun=2027", None, a, 200).await;
    assert_eq!(
        (k["jumlah"]["libur_nasional"].as_i64(), &k["perlu_perhatian"]),
        (Some(17), &json!(true)),
        "{k}"
    );
    assert!(
        k["belum_ada"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["seri_kode"] == "TAHUN_AJARAN_BARU")
    );
}

async fn impor_dan_ekspor(app: &Router, pool: &PgPool, a: &Orang) {
    let s = seri("IMPOR");
    let baris = json!({ "seri_kode": s, "nama": "=1+1 festival", "kategori": "EVENT", "hari_libur": "tidak",
        "tanggal_mulai": "2027-08-20", "tanggal_selesai": "2027-08-22", "tanggal_hijriah": "", "kepastian": "PERKIRAAN",
        "diketahui_pada": "2026-12-01", "cakupan": "KABUPATEN", "kabupaten": "1106;1171", "komoditas": "" });
    let badan =
        |b: Value, pratinjau: bool| json!({ "nama_berkas": "uji.csv", "baris": b, "pratinjau": pratinjau });
    let mut rusak = baris.clone();
    rusak["tanggal_mulai"] = json!("20/08/2027");
    let alamat = "/v1/kalender/impor";
    let p = harus(
        app,
        "POST",
        alamat,
        Some(badan(json!([baris, rusak]), true)),
        a,
        200,
    )
    .await;
    assert_eq!(
        (&p["valid"], &p["galat"][0]["baris"], &p["galat"][0]["kolom"]),
        (&json!(false), &json!(3), &json!("tanggal_mulai"))
    );
    let tulis = badan(json!([baris]), false);
    assert_eq!(
        kirim(app, "POST", alamat, Some(tulis.clone()), a).await.0,
        StatusCode::BAD_REQUEST,
        "tanpa kunci"
    );
    let kunci = Uuid::new_v4().to_string();
    for _ in 0..2 {
        let (status, _, isi) = mentah(app, "POST", alamat, Some(tulis.clone()), Some(a), Some(&kunci)).await;
        let isi: Value = serde_json::from_slice(&isi).unwrap();
        assert_eq!(
            (status, &isi["data"]["ditambah"]),
            (StatusCode::OK, &json!(1)),
            "{isi}"
        );
    }
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM kalender_peristiwa WHERE seri_kode = $1 AND asal = 'IMPOR'")
            .bind(&s)
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(n, 1, "kunci yang sama menulis sekali");
    let p = harus(app, "POST", alamat, Some(badan(json!([baris]), true)), a, 200).await;
    assert_eq!(p["valid"], false, "sudah ada di kalender");

    let (status, kepala, isi) = mentah(
        app,
        "GET",
        &format!("/v1/kalender/ekspor?q={s}"),
        None,
        Some(a),
        None,
    )
    .await;
    let csv = String::from_utf8(isi).unwrap();
    assert_eq!(status, StatusCode::OK);
    assert!(kepala["content-type"].to_str().unwrap().starts_with("text/csv"));
    assert!(
        csv.contains("'=1+1 festival") && csv.contains("\"1106;1171\""),
        "{csv}"
    );

    let ada = |kab: &str| format!("/v1/kalender?q={s}&kabupaten={kab}&tahun=2027");
    assert_eq!(
        harus(app, "GET", &ada("1106"), None, a, 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        harus(app, "GET", &ada("1114"), None, a, 200)
            .await
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

async fn dampak(app: &Router, a: &Orang) {
    let d = harus(
        app,
        "GET",
        "/v1/kalender/dampak?seri=MEUGANG_RAMADAN",
        None,
        a,
        200,
    )
    .await;
    assert!(d["versi"].as_i64().unwrap() >= 1);
    assert!(d["pergerakan"].is_array() && d["seri"].is_array());
}

#![allow(clippy::unwrap_used, deprecated)]
//! `/v1/lapangan/kode-etik`: acceptance criteria E1 to E7 of task 05. Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use axum::Router;
use axum::http::Method;
use bantu::*;
use postgres_primary::sesi_ops::Klien;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

const KODE: &str = "/v1/lapangan/kode-etik";

/// The version in force is the same for everybody, so tests that change it take turns.
async fn giliran() -> MutexGuard<'static, ()> {
    static KUNCI: Mutex<()> = Mutex::const_new(());
    KUNCI.lock().await
}

async fn setuju(app: &Router, token: &str, versi: &str) -> Balasan {
    let isi = json!({ "versi": versi });
    minta(
        app,
        Method::POST,
        "/v1/lapangan/kode-etik/setuju",
        Some(token),
        &[],
        Some(isi),
    )
    .await
}

async fn aktifkan(pool: &PgPool, versi: Option<&str>) {
    sqlx::query("UPDATE kode_etik SET aktif = (versi IS NOT DISTINCT FROM $1)")
        .bind(versi)
        .execute(pool)
        .await
        .unwrap();
}

async fn jejak(pool: &PgPool, id: Uuid) -> (i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM persetujuan_kode_etik WHERE user_id = $1),
                (SELECT COUNT(*) FROM audit_log WHERE aktor_id = $1 AND aksi = 'SETUJUI_KODE_ETIK')",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn e1_e2_e7_one_agreement_opens_the_way_for_one_officer() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let ((id, token), (_, lain), t) = (
        petugas_baru(&pool).await,
        petugas_baru(&pool).await,
        tempat(&pool).await,
    );
    let isi = harga(&t, 60_000, 0);
    let b = kirim(&app, &token, &isi).await;
    assert_eq!((b.status, b.kode()), (422, "KODE_ETIK_BELUM"));

    let (a, b) = tokio::join!(setuju(&app, &token, "v1.0"), setuju(&app, &token, "v1.0"));
    assert_eq!((a.status, b.status), (200, 200), "{a:?} {b:?}");
    assert_eq!(a.isi["data"], b.isi["data"]);
    assert!(a.isi["data"]["disetujui_pada"].is_string());
    assert_eq!(setuju(&app, &token, "v1.0").await.isi["data"], a.isi["data"]);
    assert_eq!(jejak(&pool, id).await, (1, 1));

    assert_eq!(kirim(&app, &token, &isi).await.status, 201);
    assert_eq!(
        kirim(&app, &lain, &harga(&t, 60_000, 0)).await.kode(),
        "KODE_ETIK_BELUM"
    );
}

#[tokio::test]
async fn e3_e4_a_new_version_must_be_agreed_to_again() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let lama = harga(&t, 60_000, 0);
    assert_eq!(kirim(&app, &token, &lama).await.status, 201);
    sqlx::query("INSERT INTO kode_etik (versi, judul, isi, aktif) VALUES ('uji-2', 'Baru', 'x', FALSE)")
        .execute(&pool)
        .await
        .unwrap();
    aktifkan(&pool, Some("uji-2")).await;

    // Recorded before the change, received after it.
    let isi = harga(&t, 60_000, 120);
    assert_eq!(kirim(&app, &token, &isi).await.kode(), "KODE_ETIK_BELUM");
    assert_eq!(
        kirim(&app, &token, &lama).await.status,
        200,
        "what was stored stays confirmed"
    );
    for versi in ["v1.0", "tidak-ada"] {
        let b = setuju(&app, &token, versi).await;
        assert_eq!((b.status, b.kode()), (422, "KODE_ETIK_VERSI_LAMA"));
        assert_eq!(b.isi["error"]["details"], json!({ "versi_aktif": "uji-2" }));
    }
    assert_eq!(jejak(&pool, id).await, (1, 0));
    assert_eq!(setuju(&app, &token, "uji-2").await.status, 200);
    assert_eq!(kirim(&app, &token, &isi).await.status, 201);
    aktifkan(&pool, Some("v1.0")).await;
}

#[tokio::test]
async fn e5_all_points_are_shown_and_the_etag_follows_the_agreement() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let (_, token) = petugas_baru(&pool).await;
    let b = ambil(&app, &token, KODE).await;
    let d = &b.isi["data"];
    assert_eq!(
        (b.status, &d["versi"], &d["disetujui_pada"]),
        (200, &json!("v1.0"), &Value::Null)
    );
    let judul: Vec<_> = d["poin"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["judul"].as_str().unwrap())
        .collect();
    assert_eq!(
        judul,
        [
            "Kejujuran & Akurasi Data",
            "Kehadiran Fisik (Geofence)",
            "Kerahasiaan Narasumber",
            "Bebas Konflik Kepentingan",
            "Kepatuhan Jadwal"
        ]
    );
    let asli: String = sqlx::query_scalar("SELECT isi FROM kode_etik WHERE versi = 'v1.0'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let gabung = |(i, p): (usize, &Value)| {
        format!(
            "{}. {}: {}",
            i + 1,
            p["judul"].as_str().unwrap(),
            p["isi"].as_str().unwrap()
        )
    };
    let kembali: Vec<_> = d["poin"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(gabung)
        .collect();
    assert_eq!(kembali, asli.lines().map(str::trim).collect::<Vec<_>>());

    let etag = b.headers["etag"].to_str().unwrap().to_owned();
    let bersyarat = async || {
        minta(
            &app,
            Method::GET,
            KODE,
            Some(&token),
            &[("if-none-match", &etag)],
            None,
        )
        .await
    };
    let sama = bersyarat().await;
    assert_eq!((sama.status, &sama.isi), (304, &Value::Null));
    let pada = setuju(&app, &token, "v1.0").await.isi["data"]["disetujui_pada"].clone();
    let b = bersyarat().await;
    assert_eq!((b.status, &b.isi["data"]["disetujui_pada"]), (200, &pada));
}

#[tokio::test]
async fn e6_without_a_code_of_ethics_prices_are_accepted() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let ((_, token), t) = (petugas_baru(&pool).await, tempat(&pool).await);
    aktifkan(&pool, None).await;
    let b = ambil(&app, &token, KODE).await;
    assert_eq!((b.status, b.kode()), (404, "TIDAK_DITEMUKAN"));
    assert_eq!(kirim(&app, &token, &harga(&t, 60_000, 0)).await.status, 201);
    let b = setuju(&app, &token, "v1.0").await;
    assert_eq!(
        (b.status, &b.isi["error"]["details"]["versi_aktif"]),
        (422, &Value::Null)
    );
    aktifkan(&pool, Some("v1.0")).await;
}

#[tokio::test]
async fn callers_and_input_are_checked() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let id = Uuid::new_v4();
    for (token, status) in [
        (
            token(Klien::Mobile, id, "OPS_MAHASISWA", &["dashboard.lihat"]),
            403,
        ),
        (token(Klien::Web, id, "OPS_MAHASISWA", IZIN_PETUGAS), 401),
    ] {
        assert_eq!(ambil(&app, &token, KODE).await.status, status);
        assert_eq!(setuju(&app, &token, "v1.0").await.status, status);
    }
    let token = petugas_baru(&pool).await.1;
    let b = setuju(&app, &token, "").await;
    assert_eq!(
        (b.status, &b.isi["error"]["details"]["field"]),
        (400, &json!("versi"))
    );
    let kunci = [("idempotency-key", "x")];
    let isi = Some(json!({ "versi": "v1.0" }));
    let b = minta(
        &app,
        Method::POST,
        "/v1/lapangan/kode-etik/setuju",
        Some(&token),
        &kunci,
        isi,
    )
    .await;
    assert_eq!((b.status, b.kode()), (400, "HEADER_WAJIB"));
}

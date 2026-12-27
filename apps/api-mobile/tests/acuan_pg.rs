#![allow(clippy::unwrap_used, deprecated)]
//! `GET /v1/lapangan/acuan`: acceptance criteria A1 to A4 and A6 of task 04. Needs `TEST_DATABASE_URL`; skipped
//! without it. A5 (Redis down) is in `use_cases.rs` of `http-wiring`.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use axum::http::Method;
use bantu::*;
use harga::domain::validasi::jarak_meter;
use postgres_primary::sesi_ops::Klien;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::sync::{Mutex, MutexGuard};
use uuid::Uuid;

const ACUAN: &str = "/v1/lapangan/acuan";

/// The answer covers the whole province, so tests that change it take turns.
async fn giliran() -> MutexGuard<'static, ()> {
    static KUNCI: Mutex<()> = Mutex::const_new(());
    KUNCI.lock().await
}

async fn catat(pool: &PgPool, petugas: Uuid, (pasar, komoditas): (&str, &str), harga: i32, status: &str) {
    sqlx::query(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, dicatat_pada, status, alasan_penolakan)
         VALUES ($1, $2, 'KONSUMEN', $3, 'kg', $4, NOW() - interval '1 day', $5::text::status_entri,
                 CASE WHEN $5 = 'DITOLAK' THEN 'uji' END)",
    )
    .bind(komoditas)
    .bind(pasar)
    .bind(harga)
    .bind(petugas)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

/// Median rows of one commodity as `(market, median, samples, scope)`.
fn median(b: &Balasan, komoditas: &str) -> Vec<(String, i64, i64, String)> {
    let teks = |v: &Value| v.as_str().unwrap().to_owned();
    let semua = b.isi["data"]["median_7_hari"].as_array().unwrap();
    let cocok = semua
        .iter()
        .filter(|m| m["komoditas_id"] == komoditas && m["pasar_id"].as_str().unwrap().starts_with("UJI-"));
    cocok
        .map(|m| {
            (
                teks(&m["pasar_id"]),
                m["median"].as_i64().unwrap(),
                m["sampel"].as_i64().unwrap(),
                teks(&m["cakupan"]),
            )
        })
        .collect()
}

#[tokio::test]
async fn a1_the_version_follows_the_content_only() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let awal = ambil(&app, &token, ACUAN).await;
    let versi = awal.isi["data"]["versi"].as_str().unwrap().to_owned();
    let etag = format!("\"{versi}\"");
    assert_eq!(
        (awal.status, awal.headers["etag"].to_str().unwrap()),
        (200, etag.as_str())
    );
    let p = awal.isi["data"]["pasar"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == t.0)
        .unwrap();
    assert_eq!(
        *p,
        json!({ "id": t.0, "nama": format!("Pasar {}", t.0), "kabupaten": "1171", "lat": LAT, "lng": LNG, "radius_m": 400 })
    );
    let k = awal.isi["data"]["komoditas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["id"] == t.1)
        .unwrap();
    assert_eq!(
        *k,
        json!({ "id": t.1, "nama": format!("Komoditas {}", t.1), "satuan": "kg" })
    );

    let lagi = ambil(&app, &token, ACUAN).await;
    assert_ne!(lagi.isi["data"]["dibuat_pada"], awal.isi["data"]["dibuat_pada"]);
    assert_eq!(lagi.isi["data"]["versi"], json!(versi));
    let sama = minta(
        &app,
        Method::GET,
        ACUAN,
        Some(&token),
        &[("if-none-match", &etag)],
        None,
    )
    .await;
    assert_eq!(
        (sama.status, &sama.isi, sama.headers["etag"].to_str().unwrap()),
        (304, &Value::Null, etag.as_str())
    );

    let mut versi = vec![versi];
    let ubah = async |sql: &str, kode: &str| {
        sqlx::query(sql).bind(kode).execute(&pool).await.unwrap();
    };
    ubah("UPDATE pasar SET radius_meter = 500 WHERE kode = $1", &t.0).await;
    versi.push(
        ambil(&app, &token, ACUAN).await.isi["data"]["versi"]
            .as_str()
            .unwrap()
            .into(),
    );
    ubah("UPDATE komoditas SET nama = 'Lain' WHERE kode = $1", &t.1).await;
    versi.push(
        ambil(&app, &token, ACUAN).await.isi["data"]["versi"]
            .as_str()
            .unwrap()
            .into(),
    );
    for harga in [1, 2, 3] {
        catat(&pool, id, (&t.0, &t.1), harga, "DIVALIDASI").await;
    }
    versi.push(
        ambil(&app, &token, ACUAN).await.isi["data"]["versi"]
            .as_str()
            .unwrap()
            .into(),
    );
    let sebelum = versi.len();
    versi.sort();
    versi.dedup();
    assert_eq!(versi.len(), sebelum, "each change gives a new version");

    ubah("UPDATE pasar SET aktif = FALSE WHERE kode = $1", &t.0).await;
    ubah(
        "UPDATE komoditas SET status = 'MENUNGGU_PERSETUJUAN' WHERE kode = $1",
        &t.1,
    )
    .await;
    let isi = ambil(&app, &token, ACUAN).await.isi.to_string();
    assert!(!isi.contains(&format!("\"{}\"", t.0)) && !isi.contains(&format!("\"{}\"", t.1)));
}

#[tokio::test]
async fn a2_a3_three_validated_prices_make_a_median() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let ((id, token), (a, k), (b, _)) = (petugas(&pool).await, tempat(&pool).await, tempat(&pool).await);
    for status in ["DRAF", "DIAJUKAN", "DITOLAK", "KONFLIK"] {
        for _ in 0..3 {
            catat(&pool, id, (&a, &k), 1, status).await;
        }
    }
    for harga in [100, 300] {
        catat(&pool, id, (&a, &k), harga, "DIVALIDASI").await;
    }
    assert_eq!(median(&ambil(&app, &token, ACUAN).await, &k), []);

    catat(&pool, id, (&b, &k), 900, "DIPUBLIKASI").await;
    let m = median(&ambil(&app, &token, ACUAN).await, &k);
    assert!(
        m.len() >= 2
            && m.iter()
                .all(|x| (x.1, x.2, x.3.as_str()) == (300, 3, "KABUPATEN")),
        "{m:?}"
    );

    catat(&pool, id, (&a, &k), 200, "DIVALIDASI").await;
    let m = median(&ambil(&app, &token, ACUAN).await, &k);
    assert!(m.contains(&(a.clone(), 200, 3, "PASAR".into())), "{m:?}");
    assert!(m.contains(&(b.clone(), 250, 4, "KABUPATEN".into())), "{m:?}");
}

#[tokio::test]
async fn a4_the_edge_of_a_market_is_the_same_for_the_phone_and_the_server() {
    let Some(pool) = pool().await else { return };
    let _giliran = giliran().await;
    let app = mobile(&pool);
    let ((_, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let b = ambil(&app, &token, ACUAN).await;
    let p = b.isi["data"]["pasar"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == t.0)
        .unwrap()
        .clone();
    let angka = |k: &str| p[k].as_f64().unwrap();
    for (lat, di_dalam) in [(5.553597, true), (5.553598, false)] {
        assert_eq!(
            jarak_meter(lat, LNG, angka("lat"), angka("lng")) <= angka("radius_m"),
            di_dalam
        );
        let mut isi = harga(&t, 60_000, 0);
        isi["lat"] = json!(lat);
        let b = kirim(&app, &token, &isi).await;
        assert_eq!(
            (b.status, &b.isi["data"]["dalam_geofence"]),
            (201, &json!(di_dalam)),
            "{b:?}"
        );
    }
}

#[tokio::test]
async fn a6_without_the_permission_it_is_refused() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let token = token(
        Klien::Mobile,
        Uuid::new_v4(),
        "OPS_KOORDINATOR",
        &["tugas.kelola"],
    );
    let b = ambil(&app, &token, ACUAN).await;
    assert_eq!((b.status, b.kode()), (403, "TIDAK_BERIZIN"));
}

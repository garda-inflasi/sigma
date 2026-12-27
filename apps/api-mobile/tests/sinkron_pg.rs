#![allow(clippy::unwrap_used, deprecated)]
//! `POST /v1/lapangan/sync/batch` and `/cek`: acceptance criteria S1 to S8 of task 09. Needs `TEST_DATABASE_URL`; skipped
//! without it.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::Method;
use bantu::*;
use http_api::G1LiveDeps;
use http_core::RedMetrics;
use http_mobile::versi::KebijakanVersi;
use http_wiring::{BatasLaju, Opsi};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

async fn batch(app: &Router, token: &str, items: &[Value]) -> Balasan {
    let isi = Some(json!({ "items": items }));
    minta(
        app,
        Method::POST,
        "/v1/lapangan/sync/batch",
        Some(token),
        &[],
        isi,
    )
    .await
}

async fn cek(app: &Router, token: &str, ids: &[Value]) -> Value {
    let isi = Some(json!({ "local_ids": ids }));
    let b = minta(app, Method::POST, "/v1/lapangan/sync/cek", Some(token), &[], isi).await;
    assert_eq!(b.status, 200, "{b:?}");
    b.isi["data"].clone()
}

fn hasil(b: &Balasan) -> Vec<Value> {
    assert_eq!(b.status, 207, "{b:?}");
    b.isi["data"]["hasil"].as_array().unwrap().clone()
}

fn status(b: &Balasan) -> Vec<u64> {
    hasil(b)
        .iter()
        .map(|h| h["status_http"].as_u64().unwrap())
        .collect()
}

fn local_id(items: &[Value]) -> Vec<Value> {
    items.iter().map(|i| i["local_id"].clone()).collect()
}

/// `n` prices of one place, all alike in price, the newest first.
async fn antrean(pool: &PgPool, n: i64) -> Vec<Value> {
    let t = tempat(pool).await;
    (0..n).map(|menit| harga(&t, 60_000, menit)).collect()
}

#[tokio::test]
async fn s1_s2_every_item_gets_its_own_answer_and_repeats_add_nothing() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((_, lain), (saya_id, saya)) = (petugas(&pool).await, petugas(&pool).await);
    let (a, b, c) = (tempat(&pool).await, tempat(&pool).await, tempat(&pool).await);
    kirim(&app, &lain, &harga(&b, 60_000, 10)).await;
    let ulangan = harga(&c, 50_000, 30);
    kirim(&app, &saya, &ulangan).await;
    let baru = harga(&a, 60_000, 5);
    let mut tanpa_harga = harga(&a, 1, 1);
    tanpa_harga.as_object_mut().unwrap().remove("harga");
    let mut kunci_rusak = harga(&a, 60_000, 1);
    kunci_rusak["local_id"] = json!("bukan-uuid");
    let items = [
        baru.clone(),
        json!("bukan objek"),
        harga(&b, 90_000, 0),
        ulangan,
        harga(&a, 0, 1),
        tanpa_harga,
        kunci_rusak,
        baru,
        harga(&("TIDAK-ADA".into(), a.1.clone()), 60_000, 1),
    ];
    let pertama = batch(&app, &saya, &items).await;
    let h = hasil(&pertama);
    assert_eq!(status(&pertama), [201, 400, 409, 200, 400, 400, 400, 200, 422]);
    let duplikat: Vec<_> = h.iter().map(|h| h["duplikat"].as_bool().unwrap()).collect();
    assert_eq!(
        duplikat,
        [false, false, false, true, false, false, false, true, false]
    );
    for (h, item) in h.iter().zip(&items) {
        assert_eq!(h["local_id"], item["local_id"]);
        assert_eq!(
            h["harga_id"].is_string(),
            [200, 201, 409].contains(&h["status_http"].as_u64().unwrap())
        );
        assert_eq!(h["error"].is_null(), h["status_http"].as_u64().unwrap() < 300);
    }
    assert_eq!(
        (&h[0]["status"], &h[0]["versi"], &h[0]["harga_id"]),
        (&json!("DIAJUKAN"), &json!(1), &h[7]["harga_id"])
    );
    assert_eq!(
        (&h[2]["status"], &h[2]["error"]["code"]),
        (&json!("KONFLIK"), &json!("HARGA_KONFLIK"))
    );
    assert_eq!(h[2]["error"]["details"]["harga_id"], h[2]["harga_id"]);
    assert_eq!(h[4]["error"]["details"]["field"], "harga");
    assert_eq!(h[8]["error"]["code"], "ACUAN_TIDAK_AKTIF");
    assert_eq!(jumlah_entri(&pool, saya_id).await, 3);

    for _ in 0..2 {
        let lagi = batch(&app, &saya, &items).await;
        assert_eq!(status(&lagi), [200, 400, 409, 200, 400, 400, 400, 200, 422]);
        assert_eq!(hasil(&lagi)[2]["duplikat"], true);
        assert_eq!(hasil(&lagi)[2]["harga_id"], h[2]["harga_id"]);
    }
    assert_eq!(jumlah_entri(&pool, saya_id).await, 3);
}

#[tokio::test]
async fn s3_a_broken_connection_loses_and_doubles_nothing() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (id, token) = petugas(&pool).await;
    let items = antrean(&pool, 50).await;
    // Somebody else holds the key of the 21st item to be stored, so the queue stops there.
    let mut penahan = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, idempotency_key, dicatat_pada)
         VALUES ($1, $2, 'KONSUMEN', 1, 'kg', $3, $4, NOW())",
    )
    .bind(items[29]["komoditas_id"].as_str())
    .bind(items[29]["pasar_id"].as_str())
    .bind(id)
    .bind(items[29]["local_id"].as_str())
    .execute(&mut *penahan)
    .await
    .unwrap();
    let sampai_20 = async {
        while jumlah_entri(&pool, id).await < 20 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    // Dropping the request is what the server does when the phone hangs up.
    tokio::select! {
        b = batch(&app, &token, &items) => panic!("{b:?}"),
        () = sampai_20 => {}
    }
    penahan.rollback().await.unwrap();
    let c = cek(&app, &token, &local_id(&items)).await;
    let (diterima, belum) = (c["diterima"].as_array().unwrap(), c["belum"].as_array().unwrap());
    assert_eq!((diterima.len(), belum.len()), (20, 30));
    let sisa: Vec<Value> = items
        .iter()
        .filter(|i| belum.contains(&i["local_id"]))
        .cloned()
        .collect();
    assert_eq!(status(&batch(&app, &token, &sisa).await), [201; 30]);
    let c = cek(&app, &token, &local_id(&items)).await;
    assert_eq!(
        (c["diterima"].as_array().unwrap().len(), &c["belum"]),
        (50, &json!([]))
    );
    assert_eq!(jumlah_entri(&pool, id).await, 50);
    let audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'HARGA_INPUT' AND entitas_id IN
            (SELECT id::text FROM entri_harga WHERE petugas_id = $1)",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit, 50);
}

#[tokio::test]
async fn s4_a_wrong_request_stores_nothing() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (id, token) = petugas(&pool).await;
    for items in [antrean(&pool, 51).await, Vec::new()] {
        let b = batch(&app, &token, &items).await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!("items"))
        );
    }
    let path = "/v1/lapangan/sync/batch";
    for isi in [
        None,
        Some(json!([])),
        Some(json!({ "items": "x" })),
        Some(json!({})),
    ] {
        assert_eq!(
            minta(&app, Method::POST, path, Some(&token), &[], isi)
                .await
                .status,
            400
        );
    }
    let besar = json!({ "items": [{ "local_id": "x".repeat(256 * 1024) }] });
    let b = minta(&app, Method::POST, path, Some(&token), &[], Some(besar)).await;
    assert_eq!((b.status, b.kode()), (413, "BODY_TERLALU_BESAR"));
    for n in [0, 201] {
        let isi = json!({ "local_ids": vec![Uuid::new_v4(); n] });
        let b = minta(
            &app,
            Method::POST,
            "/v1/lapangan/sync/cek",
            Some(&token),
            &[],
            Some(isi),
        )
        .await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!("local_ids"))
        );
    }
    assert_eq!(jumlah_entri(&pool, id).await, 0);
    let tanpa = bantu::token(
        postgres_primary::sesi_ops::Klien::Mobile,
        id,
        "OPS_MAHASISWA",
        &["harga.lihat"],
    );
    assert_eq!(batch(&app, &tanpa, &antrean(&pool, 1).await).await.status, 403);
}

#[tokio::test]
async fn s5_the_queue_waits_for_the_code_of_ethics() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (id, token) = petugas_baru(&pool).await;
    let items = antrean(&pool, 3).await;
    for h in hasil(&batch(&app, &token, &items).await) {
        assert_eq!(
            (&h["status_http"], &h["error"]["code"]),
            (&json!(422), &json!("KODE_ETIK_BELUM"))
        );
    }
    assert_eq!(jumlah_entri(&pool, id).await, 0);
    let versi: String = sqlx::query_scalar("SELECT versi FROM kode_etik WHERE aktif")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO persetujuan_kode_etik (user_id, versi) VALUES ($1, $2)")
        .bind(id)
        .bind(versi)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(status(&batch(&app, &token, &items).await), [201; 3]);
}

#[tokio::test]
async fn s6_an_item_is_answered_like_a_single_price() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (lain, saya) = (petugas(&pool).await.1, petugas(&pool).await.1);
    let (a, b) = (tempat(&pool).await, tempat(&pool).await);
    kirim(&app, &lain, &harga(&b, 60_000, 10)).await;
    let ubah = |mut v: Value, kunci: &str, nilai: Value| {
        v[kunci] = nilai;
        v
    };
    for isi in [
        harga(&a, 60_000, 1),
        harga(&b, 90_000, 0),
        harga(&a, -1, 1),
        harga(&a, 60_000, -60),
        ubah(harga(&a, 60_000, 1), "tipe", json!("GROSIR")),
        ubah(harga(&a, 60_000, 1), "lat", json!(1.0)),
        ubah(harga(&a, 60_000, 1), "sumber_lokasi", Value::Null),
        ubah(harga(&a, 60_000, 1), "harga", json!("mahal")),
        ubah(harga(&a, 60_000, 1), "tugas_id", json!("999999999")),
    ] {
        // First alone or first in a queue: twins with a key of their own.
        let kembar = ubah(isi.clone(), "local_id", json!(Uuid::new_v4()));
        let satu = kirim(&app, &saya, &isi).await;
        let h = hasil(&batch(&app, &saya, &[kembar]).await).remove(0);
        assert_eq!(h["status_http"], satu.status, "{isi} {h}");
        let (e, f) = (&h["error"], &satu.isi["error"]);
        assert_eq!(e["code"], f["code"], "{isi}");
        // Only the position in the body, "at line 1 column 95", says nothing here.
        let pesan = |v: &Value| v["message"].as_str().unwrap_or_default().to_owned();
        assert_eq!(
            pesan(f).split(" at line").next(),
            Some(pesan(e).as_str()),
            "{isi}"
        );
        if satu.status == 409 {
            for k in ["pembanding", "selisih_persen", "median_7_hari", "versi"] {
                assert_eq!(e["details"][k], f["details"][k], "{k}");
            }
        } else {
            assert_eq!(e["details"], f["details"]);
            assert_eq!(
                (&h["status"], &h["versi"]),
                (&satu.isi["data"]["status"], &satu.isi["data"]["versi"])
            );
        }
        // And the same key through the other door.
        let lagi = hasil(&batch(&app, &saya, std::slice::from_ref(&isi)).await).remove(0);
        let harap = if satu.status == 201 { 200 } else { satu.status };
        assert_eq!(
            (&lagi["status_http"], &lagi["duplikat"]),
            (&json!(harap), &json!([201, 409].contains(&satu.status)))
        );
    }
}

#[tokio::test]
async fn s7_asking_tells_nothing_about_others() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((_, lain), (_, saya)) = (petugas(&pool).await, petugas(&pool).await);
    let items = antrean(&pool, 3).await;
    batch(&app, &lain, &items[..1]).await;
    batch(&app, &saya, &items[1..]).await;
    let harga_id: i64 = sqlx::query_scalar("SELECT id FROM entri_harga WHERE idempotency_key = $1")
        .bind(items[2]["local_id"].as_str())
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO lampiran_entri (entri_id, lokasi_objek, mime, ukuran, checksum) VALUES ($1, 'x', 'image/jpeg', 1, 'x')",
    )
    .bind(harga_id)
    .execute(&pool)
    .await
    .unwrap();
    let besar = json!(items[2]["local_id"].as_str().unwrap().to_uppercase());
    let tak_dikenal = json!(Uuid::new_v4());
    let tanya = [
        items[0]["local_id"].clone(),
        items[1]["local_id"].clone(),
        besar.clone(),
        tak_dikenal.clone(),
        json!("rusak"),
        items[1]["local_id"].clone(),
    ];
    let c = cek(&app, &saya, &tanya).await;
    assert_eq!(c["belum"], json!([items[0]["local_id"], tak_dikenal, "rusak"]));
    let d = c["diterima"].as_array().unwrap();
    assert_eq!(d.len(), 2);
    assert_eq!(
        (&d[0]["local_id"], &d[0]["foto_ada"]),
        (&items[1]["local_id"], &json!(false))
    );
    let penuh = json!({ "local_id": besar, "harga_id": harga_id.to_string(), "status": "DIAJUKAN", "versi": 1, "foto_ada": true });
    assert_eq!(d[1], penuh);
}

#[tokio::test]
async fn s8_two_phones_of_one_account_do_not_collide() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (id, token) = petugas(&pool).await;
    // Several places, met in opposite order by the two phones.
    let mut items = antrean(&pool, 10).await;
    for menit in 0..20 {
        items.push(harga(&tempat(&pool).await, 60_000, menit));
    }
    let balik: Vec<Value> = items.iter().rev().cloned().collect();
    let (a, b, c) = tokio::join!(
        batch(&app, &token, &items),
        batch(&app, &token, &balik),
        batch(&app, &token, &items)
    );
    let mut baru = 0;
    for s in [a, b, c].iter().flat_map(status) {
        assert!(s == 200 || s == 201, "{s}");
        baru += u64::from(s == 201);
    }
    assert_eq!((baru, jumlah_entri(&pool, id).await), (30, 30));
}

#[tokio::test]
async fn a_queue_needs_one_connection_and_survives_the_loss_of_it() {
    let Some(pool) = pool().await else { return };
    let (id, token) = petugas(&pool).await;
    let items = antrean(&pool, 50).await;
    let satu = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(2))
        .connect(&std::env::var("TEST_DATABASE_URL").unwrap())
        .await
        .unwrap();
    let app = mobile(&satu);
    let mulai = std::time::Instant::now();
    assert_eq!(status(&batch(&app, &token, &items).await), [201; 50]);
    println!("50 item: {:?}", mulai.elapsed());
    satu.close().await;
    let b = batch(&app, &token, &items[..2]).await;
    assert_eq!(status(&b), [503, 503]);
    assert_eq!(hasil(&b)[0]["error"]["code"], "LAYANAN_TIDAK_TERSEDIA");
    assert_eq!(jumlah_entri(&pool, id).await, 50);
}

#[tokio::test]
async fn every_item_counts_for_the_rate_limit_and_the_metrics() {
    let Some(pool) = pool().await else { return };
    let url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into());
    let Ok(redis) = redis_adapter::RedisAdapter::connect(&url).await else {
        eprintln!("lewati: Redis tidak aktif");
        return;
    };
    let metrics = RedMetrics::new();
    let deps = G1LiveDeps {
        redis: Some(Arc::new(redis.clone())),
        ..deps(&pool, postgres_primary::sesi_ops::Klien::Mobile)
    };
    let opsi = Opsi {
        jwt: deps.jwt.clone(),
        auth_rate_limit_per_min: 1000,
        metrics: Some(metrics.clone()),
        batas: Some(BatasLaju {
            per_ip: 1_000_000,
            per_pengguna: 60,
            masuk_per_ip: 60,
        }),
        ..Opsi::default()
    };
    let app = api_mobile::susun(deps, opsi, KebijakanVersi::default()).unwrap();
    let (id, token) = petugas(&pool).await;
    let items = antrean(&pool, 50).await;
    // All phones of an operator share an address: there a whole queue is one request.
    let alamat = async || -> u64 {
        let hitungan = redis.get_string("mobile:rl:user:0.0.0.0").await;
        hitungan.map_or(0, |n| n.parse().unwrap())
    };
    let awal = alamat().await;
    let b = batch(&app, &token, &items).await;
    let akhir = alamat().await;
    assert!(akhir < awal || akhir - awal == 1, "{awal} {akhir}");
    assert_ne!(akhir, 0, "counted under another address");
    assert_eq!(
        (b.status, &b.headers["x-ratelimit-remaining"]),
        (207, &axum::http::HeaderValue::from_static("10"))
    );
    let b = batch(&app, &token, &items).await;
    assert_eq!((b.status, b.kode()), (429, "TERLALU_BANYAK_PERMINTAAN"));
    assert!(b.headers.contains_key("retry-after"));
    // Refusing a queue leaves room for something small.
    assert_eq!(ambil(&app, &token, "/v1/harga/saya").await.status, 200);
    assert_eq!(jumlah_entri(&pool, id).await, 50);
    let teks = metrics.render_prometheus();
    assert!(
        teks.contains("mobile_sync_items_total{hasil=\"baru\"} 50"),
        "{teks}"
    );
    assert!(teks.contains("mobile_sync_delay_seconds_count 50"));
    assert!(!teks.contains("mobile_sync_online"), "the phone did not say");
}

#[tokio::test]
async fn the_time_since_the_phone_came_online_is_measured_once_and_never_refused() {
    let Some(pool) = pool().await else { return };
    let metrics = RedMetrics::new();
    let deps = deps(&pool, postgres_primary::sesi_ops::Klien::Mobile);
    let opsi = Opsi {
        jwt: deps.jwt.clone(),
        auth_rate_limit_per_min: 1000,
        metrics: Some(metrics.clone()),
        ..Opsi::default()
    };
    let app = api_mobile::susun(deps, opsi, KebijakanVersi::default()).unwrap();
    let (_, token) = petugas(&pool).await;
    let items = antrean(&pool, 7).await;
    let kini = chrono::Utc::now();
    let lalu = |d: i64| json!(kini - chrono::Duration::seconds(d));
    let kirim = async |items: &[Value], online: Value| {
        let isi = json!({ "items": items, "online_at": online });
        let b = minta(
            &app,
            Method::POST,
            "/v1/lapangan/sync/batch",
            Some(&token),
            &[],
            Some(isi),
        )
        .await;
        assert_eq!(b.status, 207, "{b:?}");
        status(&b)
    };
    assert_eq!(kirim(&items[..2], lalu(60)).await, [201; 2]);
    assert_eq!(kirim(&items[..2], lalu(200)).await, [200; 2], "arrived before");
    assert_eq!(kirim(&items[2..3], lalu(400)).await, [201]);
    // A clock ahead of ours or from another year, or something else altogether.
    for (item, salah) in items[3..]
        .iter()
        .zip([lalu(-3600), lalu(30 * 86_400), json!("kemarin"), json!(17)])
    {
        assert_eq!(kirim(std::slice::from_ref(item), salah).await, [201]);
    }
    let teks = metrics.render_prometheus();
    for baris in [
        "mobile_sync_online_seconds_bucket{le=\"60\"} 0",
        "mobile_sync_online_seconds_bucket{le=\"300\"} 2",
        "mobile_sync_online_seconds_count 3",
        "mobile_sync_delay_seconds_count 7",
    ] {
        assert!(teks.lines().any(|l| l == baris), "{baris}\n{teks}");
    }
}

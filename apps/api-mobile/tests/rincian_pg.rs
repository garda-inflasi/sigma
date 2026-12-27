#![allow(clippy::unwrap_used, deprecated)]
//! `GET /v1/harga/{id}` with its history, versions and origin: acceptance criteria R1 to R6 of task 08. Needs
//! `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use axum::Router;
use axum::http::Method;
use bantu::*;
use postgres_primary::sesi_ops::Klien;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const BAGIAN: [&str; 4] = ["", "/riwayat", "/versi", "/lineage"];

async fn semua(app: &Router, token: &str, id: &str) -> [(u16, Value); 4] {
    let mut hasil = [const { (0, Value::Null) }; 4];
    for (h, bagian) in hasil.iter_mut().zip(BAGIAN) {
        let b = ambil(app, token, &format!("/v1/harga/{id}{bagian}")).await;
        *h = (b.status, b.isi["data"].clone());
    }
    hasil
}

async fn status(app: &Router, token: &str, id: &str) -> [u16; 4] {
    semua(app, token, id).await.map(|h| h.0)
}

async fn pejabat(pool: &PgPool, klien: Klien, peran: &str, kabupaten: Option<&str>, izin: &[&str]) -> String {
    let id = petugas_baru(pool).await.0;
    sqlx::query("UPDATE pengguna SET peran = $2::text::peran, kabupaten_kode = $3, nama = 'Pejabat Rahasia' WHERE id = $1")
        .bind(id)
        .bind(peran)
        .bind(kabupaten)
        .execute(pool)
        .await
        .unwrap();
    token(klien, id, peran, izin)
}

async fn bulk(web: &Router, token: &str, isi: Value) {
    let b = minta(web, Method::POST, "/v1/harga/bulk", Some(token), &[], Some(isi)).await;
    assert_eq!(b.status, 200, "{b:?}");
    assert_eq!(
        b.isi["data"]["dilewati"].as_array().map_or(0, Vec::len),
        0,
        "{b:?}"
    );
}

fn id(b: &Balasan) -> String {
    let id = b.isi["data"]["id"].as_str();
    id.or_else(|| b.isi["error"]["details"]["harga_id"].as_str())
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn r1_r3_r4_the_owner_follows_an_entry_from_conflict_to_publication() {
    let Some(pool) = pool().await else { return };
    let (app, web) = (mobile(&pool), web(&pool));
    let ((_, lain), (saya_id, saya), t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    let tugas = tugas_baru(&pool, saya_id, &t.0, &[&t.1], "1 day").await;
    let punya_lain = id(&kirim(&app, &lain, &harga(&t, 60_000, 10)).await);
    let kiriman = harga(&t, 70_000, 0);
    let saya_entri = id(&kirim(&app, &saya, &kiriman).await);

    let [detail, _, _, asal] = semua(&app, &saya, &saya_entri).await;
    let d = &detail.1;
    assert_eq!(
        (detail.0, &d["status"], &d["pembanding"]["harga"]),
        (200, &json!("KONFLIK"), &json!(60_000))
    );
    assert_eq!(d["pembanding"].as_object().unwrap().len(), 2, "no name, no id");
    assert_eq!(
        (
            &d["satuan"],
            &d["akurasi_m"],
            &d["sumber_lokasi"],
            &d["jarak_m"],
            &d["foto_url"],
            &d["catatan"]
        ),
        (
            &json!("kg"),
            &json!(12.5),
            &json!("gps"),
            &json!(0),
            &Value::Null,
            &Value::Null
        )
    );
    let baris = ambil(&app, &saya, "/v1/harga/saya").await.isi["data"][0].clone();
    for (kunci, nilai) in baris.as_object().unwrap() {
        assert_eq!(&d[kunci], nilai, "{kunci}");
    }
    let a = &asal.1;
    let local = &kiriman["local_id"];
    assert_eq!(
        (&a["local_id"], &a["idempotency_key"], &a["versi_app"]),
        (local, local, &json!("1.4.0"))
    );
    assert_eq!(a["perangkat"], "0190a5b2-7c1e-7000-8000-00000000000a");
    assert_eq!(
        (&a["tugas_id"], a.as_object().unwrap().len()),
        (&json!(tugas.to_string()), 7)
    );

    // The other price is gone: nothing to compare with any more.
    let tarik = "UPDATE entri_harga SET status = $2::text::status_entri WHERE id = $1";
    for (status, ada) in [("DRAF", false), ("DIAJUKAN", true)] {
        let nomor: i64 = punya_lain.parse().unwrap();
        sqlx::query(tarik)
            .bind(nomor)
            .bind(status)
            .execute(&pool)
            .await
            .unwrap();
        let d = ambil(&app, &saya, &format!("/v1/harga/{saya_entri}")).await;
        assert_eq!(d.isi["data"]["pembanding"].is_object(), ada);
    }

    let isi = Some(json!({ "harga": 65_000, "alasan": "salah baca" }));
    let path = format!("/v1/lapangan/harga/{saya_entri}");
    let b = minta(
        &app,
        Method::PATCH,
        &path,
        Some(&saya),
        &[("if-match", "\"1\"")],
        isi,
    )
    .await;
    assert_eq!(b.status, 200);
    let izin = &["harga.lihat", "harga.validasi", "harga.publikasi"];
    let validator = pejabat(&pool, Klien::Web, "MANAJER_DATA", None, izin).await;
    let penerbit = pejabat(&pool, Klien::Web, "MANAJER_DATA", None, izin).await;
    bulk(
        &web,
        &validator,
        json!({ "action": "validasi", "ids": [saya_entri] }),
    )
    .await;
    bulk(
        &web,
        &penerbit,
        json!({ "action": "publikasi", "ids": [saya_entri] }),
    )
    .await;

    let hasil = semua(&app, &saya, &saya_entri).await;
    assert_eq!(hasil.each_ref().map(|h| h.0), [200; 4]);
    let langkah = |l: &Value| -> Vec<(String, String, Value)> {
        let teks = |v: &Value| v.as_str().unwrap().to_owned();
        l.as_array()
            .unwrap()
            .iter()
            .map(|l| (teks(&l["status"]), teks(&l["oleh"]), l["alasan"].clone()))
            .collect()
    };
    let l = |s: &str, o: &str, a: Value| (s.to_owned(), o.to_owned(), a);
    assert_eq!(
        langkah(&hasil[1].1),
        [
            l("KONFLIK", "Petugas", json!("input harga lapangan")),
            l("DIAJUKAN", "Petugas", json!("salah baca")),
            l("DIVALIDASI", "Validator", Value::Null),
            l("DIPUBLIKASI", "Penerbit", Value::Null),
        ]
    );
    let versi: Vec<_> = hasil[2]
        .1
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (v["versi"].clone(), v["harga"].clone(), v["aksi"].clone()))
        .collect();
    let v = |n: i32, h: i32, a: &str| (json!(n), json!(h), json!(a));
    assert_eq!(
        versi,
        [
            v(1, 70_000, "INPUT"),
            v(2, 65_000, "AJUKAN"),
            v(3, 65_000, "VALIDASI"),
            v(4, 65_000, "PUBLIKASI")
        ]
    );
    assert_eq!(hasil[2].1[0].as_object().unwrap().len(), 5);
    assert!(!format!("{hasil:?}").contains("Rahasia"), "{hasil:?}");

    // A reader with `harga.lihat` does learn who it was.
    let pembaca = pejabat(&pool, Klien::Mobile, "STRATEGIS_BPS", None, &["harga.lihat"]).await;
    let [_, riwayat, ..] = semua(&app, &pembaca, &saya_entri).await;
    assert_eq!(langkah(&riwayat.1)[2].1, "Pejabat Rahasia");

    // Entries of others, ids that do not exist and ids that are none.
    for (token, id) in [
        (&saya, punya_lain.as_str()),
        (&lain, &saya_entri),
        (&saya, "999999999"),
        (&saya, "abc"),
    ] {
        assert_eq!(status(&app, token, id).await, [404; 4], "{id}");
    }
    let tanpa = token(Klien::Mobile, saya_id, "OPS_MAHASISWA", &["tugas.lihat_sendiri"]);
    assert_eq!(status(&app, &tanpa, &saya_entri).await, [403; 4]);
}

#[tokio::test]
async fn r2_a_rejected_entry_tells_why_without_telling_who() {
    let Some(pool) = pool().await else { return };
    let (app, web) = (mobile(&pool), web(&pool));
    let ((_, saya), t) = (petugas(&pool).await, tempat(&pool).await);
    let entri = id(&kirim(&app, &saya, &harga(&t, 60_000, 0)).await);
    let validator = pejabat(
        &pool,
        Klien::Web,
        "MANAJER_DATA",
        None,
        &["harga.lihat", "harga.validasi"],
    )
    .await;
    bulk(
        &web,
        &validator,
        json!({ "action": "tolak", "ids": [entri], "alasan": "satuan keliru" }),
    )
    .await;
    let [detail, riwayat, ..] = semua(&app, &saya, &entri).await;
    assert_eq!(
        (&detail.1["status"], &detail.1["alasan_penolakan"]),
        (&json!("DITOLAK"), &json!("satuan keliru"))
    );
    let akhir = &riwayat.1[1];
    assert_eq!(
        (&akhir["oleh"], &akhir["alasan"]),
        (&json!("Validator"), &json!("satuan keliru"))
    );
}

#[tokio::test]
async fn r5_a_coordinator_sees_one_regency() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((_, saya), t) = (petugas(&pool).await, tempat(&pool).await);
    let entri = id(&kirim(&app, &saya, &harga(&t, 60_000, 0)).await);
    let izin = &["harga.lihat", "harga.input"];
    for (peran, kabupaten, harap) in [
        ("OPS_KOORDINATOR", Some("1171"), 200),
        ("OPS_KOORDINATOR", Some("1101"), 404),
        ("OPS_KOORDINATOR", None, 404),
        ("OPS_MAHASISWA", Some("1171"), 404),
        ("MANAJER_DATA", None, 200),
    ] {
        let token = pejabat(&pool, Klien::Mobile, peran, kabupaten, izin).await;
        assert_eq!(
            status(&app, &token, &entri).await,
            [harap; 4],
            "{peran} {kabupaten:?}"
        );
    }
    // The permission decides, not the role.
    let token = pejabat(
        &pool,
        Klien::Mobile,
        "OPS_KOORDINATOR",
        Some("1171"),
        &["harga.input"],
    )
    .await;
    assert_eq!(status(&app, &token, &entri).await, [404; 4]);
}

#[tokio::test]
async fn an_entry_from_before_the_app_answers_null() {
    let Some(pool) = pool().await else { return };
    let (app, (saya_id, saya), t) = (mobile(&pool), petugas(&pool).await, tempat(&pool).await);
    let entri: i64 = sqlx::query_scalar(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, dicatat_pada)
         VALUES ($1, $2, 'KONSUMEN', 50000, 'kg', $3, NOW()) RETURNING id",
    )
    .bind(&t.1)
    .bind(&t.0)
    .bind(saya_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let hasil = semua(&app, &saya, &entri.to_string()).await;
    assert_eq!(hasil.each_ref().map(|h| h.0), [200; 4]);
    for kunci in [
        "local_id",
        "idempotency_key",
        "perangkat",
        "versi_app",
        "tugas_id",
    ] {
        assert_eq!(hasil[3].1.get(kunci), Some(&Value::Null), "{kunci}");
    }
    assert_eq!(
        (&hasil[0].1["sumber_lokasi"], &hasil[0].1["jarak_m"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(hasil[1].1, json!([]));
}

/// They fit `/v1/harga/{id}` as well.
#[tokio::test]
async fn fixed_paths_next_to_an_id_keep_their_own_handler_and_permission() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let izin_input = petugas(&pool).await.1;
    let izin_lihat = pejabat(&pool, Klien::Mobile, "MANAJER_DATA", None, &["harga.lihat"]).await;
    for path in [
        "/v1/harga/ringkasan",
        "/v1/harga/hnt",
        "/v1/harga/tren?komoditas=X&wilayah=1171",
    ] {
        assert_eq!(ambil(&app, &izin_input, path).await.status, 403, "{path}");
        assert_eq!(ambil(&app, &izin_lihat, path).await.status, 200, "{path}");
    }
}

#[tokio::test]
async fn r6_the_web_still_wants_the_permission_to_see_prices() {
    let Some(pool) = pool().await else { return };
    let (app, web, (saya_id, saya), t) = (
        mobile(&pool),
        web(&pool),
        petugas(&pool).await,
        tempat(&pool).await,
    );
    let entri = id(&kirim(&app, &saya, &harga(&t, 60_000, 0)).await);
    let di_web = |id: Uuid, izin: &[&str]| token(Klien::Web, id, "OPS_MAHASISWA", izin);
    let path = format!("/v1/harga/{entri}");
    assert_eq!(
        ambil(&web, &di_web(saya_id, IZIN_PETUGAS), &path).await.status,
        403
    );
    let b = ambil(&web, &di_web(saya_id, &["harga.lihat"]), &path).await;
    assert_eq!(
        (b.status, &b.isi["data"]["petugas_nama"]),
        (200, &json!("Petugas Rahasia"))
    );
}

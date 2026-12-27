#![allow(clippy::unwrap_used, deprecated)]
//! `PATCH /v1/lapangan/harga/{id}` and its note: acceptance criteria C1 to C8 of task 07. Needs `TEST_DATABASE_URL`;
//! skipped without it.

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

async fn ubah(app: &Router, token: &str, id: &str, versi: i64, harga: i64, alasan: &str) -> Balasan {
    let (path, versi) = (format!("/v1/lapangan/harga/{id}"), format!("\"{versi}\""));
    let isi = json!({ "harga": harga, "alasan": alasan });
    minta(
        app,
        Method::PATCH,
        &path,
        Some(token),
        &[("if-match", &versi)],
        Some(isi),
    )
    .await
}

async fn catatan(app: &Router, token: &str, id: &str, catatan: &str) -> Balasan {
    let (path, kunci) = (
        format!("/v1/lapangan/harga/{id}/catatan"),
        Uuid::new_v4().to_string(),
    );
    let kunci = [("idempotency-key", kunci.as_str())];
    let isi = json!({ "catatan": catatan });
    minta(app, Method::POST, &path, Some(token), &kunci, Some(isi)).await
}

/// Status, price and versions as `(versi, aksi, harga, oleh pemilik)`.
async fn keadaan(pool: &PgPool, id: &str) -> (String, i32, Vec<(i32, String, i32, bool)>) {
    let id: i64 = id.parse().unwrap();
    let (status, harga) = sqlx::query_as("SELECT status::text, harga FROM entri_harga WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    let versi = sqlx::query_as(
        "SELECT v.versi, v.aksi::text, v.harga, v.oleh IS NOT DISTINCT FROM e.petugas_id
           FROM entri_harga_versi v JOIN entri_harga e ON e.id = v.entri_id WHERE e.id = $1 ORDER BY v.versi",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap();
    (status, harga, versi)
}

async fn audit(pool: &PgPool, id: &str) -> Vec<(String, Value, Value)> {
    sqlx::query_as(
        "SELECT aksi, sebelum, sesudah FROM audit_log
          WHERE entitas = 'entri_harga' AND entitas_id = $1 AND aksi <> 'HARGA_INPUT' ORDER BY id",
    )
    .bind(id)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn jadikan(pool: &PgPool, id: &str, status: &str, validator: Uuid) {
    sqlx::query(
        "UPDATE entri_harga SET status = $2::status_entri, alasan_penolakan = 'uji', divalidasi_oleh = $3,
                divalidasi_pada = NOW() WHERE id = $1",
    )
    .bind(id.parse::<i64>().unwrap())
    .bind(status)
    .bind(validator)
    .execute(pool)
    .await
    .unwrap();
}

struct Uji {
    pool: PgPool,
    app: Router,
    token: String,
    /// In conflict: 70.000 against 60.000 of another officer.
    id: String,
    kiriman: Value,
}

async fn konflik() -> Option<Uji> {
    let pool = pool().await?;
    let app = mobile(&pool);
    let ((_, lain), (_, token), t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    assert_eq!(kirim(&app, &lain, &harga(&t, 60_000, 10)).await.status, 201);
    let kiriman = harga(&t, 70_000, 0);
    let b = kirim(&app, &token, &kiriman).await;
    assert_eq!((b.status, b.kode()), (409, "HARGA_KONFLIK"));
    let id = b.isi["error"]["details"]["harga_id"].as_str().unwrap().to_owned();
    Some(Uji {
        pool,
        app,
        token,
        id,
        kiriman,
    })
}

/// A validator of the web, for the whole province.
async fn validator(pool: &PgPool) -> (Uuid, String) {
    let id = petugas_baru(pool).await.0;
    sqlx::query("UPDATE pengguna SET peran = 'MANAJER_DATA' WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    (
        id,
        token(Klien::Web, id, "MANAJER_DATA", &["harga.lihat", "harga.validasi"]),
    )
}

#[tokio::test]
async fn c1_a_note_submits_the_conflict_and_reaches_the_validator() {
    let Some(u) = konflik().await else { return };
    let b = catatan(&u.app, &u.token, &u.id, " Penjual grosir,\nharga per karung ").await;
    let d = &b.isi["data"];
    assert_eq!(b.status, 200, "{b:?}");
    let teks = json!("Penjual grosir,\nharga per karung");
    assert_eq!(
        (
            &d["status"],
            &d["versi"],
            &d["harga"],
            &d["catatan"],
            &d["local_id"]
        ),
        (
            &json!("DIAJUKAN"),
            &json!(2),
            &json!(70_000),
            &teks,
            &u.kiriman["local_id"]
        )
    );
    let (web, (_, token)) = (web(&u.pool), validator(&u.pool).await);
    let e = ambil(&web, &token, &format!("/v1/harga/{}", u.id)).await.isi["data"].clone();
    assert_eq!(
        (&e["catatan"], &e["flag_validasi"]["bentrok"]),
        (&teks, &json!(true))
    );

    // Sent again by the queue, and a different one after it was settled.
    let lagi = catatan(&u.app, &u.token, &u.id, "Penjual grosir,\nharga per karung").await;
    assert_eq!((lagi.status, &lagi.isi["data"]), (200, d));
    let lain = catatan(&u.app, &u.token, &u.id, "lain").await;
    assert_eq!((lain.status, lain.kode()), (409, "BUKAN_KONFLIK"));
    let (status, _, versi) = keadaan(&u.pool, &u.id).await;
    assert_eq!((status.as_str(), versi.len(), versi[1].3), ("DIAJUKAN", 2, true));
    let jejak = audit(&u.pool, &u.id).await;
    let sebelum = json!({ "catatan": null, "status": "KONFLIK" });
    let sesudah = json!({ "catatan": teks, "status": "DIAJUKAN" });
    assert_eq!(jejak, [("HARGA_CATATAN".into(), sebelum, sesudah)]);
}

#[tokio::test]
async fn c2_c3_c8_a_change_adds_exactly_one_version() {
    let Some(u) = konflik().await else { return };
    let b = ubah(&u.app, &u.token, &u.id, 1, 65_000, "salah baca").await;
    let d = &b.isi["data"];
    assert_eq!(b.status, 200, "{b:?}");
    assert_eq!(
        (&d["status"], &d["versi"], &d["harga"]),
        (&json!("DIAJUKAN"), &json!(2), &json!(65_000))
    );
    let dua = vec![
        (1, "INPUT".to_owned(), 70_000, true),
        (2, "AJUKAN".to_owned(), 65_000, true),
    ];
    let harap = ("DIAJUKAN".to_owned(), 65_000, dua);
    assert_eq!(keadaan(&u.pool, &u.id).await, harap);

    // Still different from the other officer: marked, with the checks of the new price.
    let (flag, deviasi): (Value, f64) =
        sqlx::query_as("SELECT flag_validasi, deviasi_pct FROM entri_harga WHERE id = $1")
            .bind(u.id.parse::<i64>().unwrap())
            .fetch_one(&u.pool)
            .await
            .unwrap();
    assert_eq!(
        (&flag["bentrok"], &flag["konflik"]["selisih_persen"], deviasi),
        (&json!(true), &json!(8.3), 8.3)
    );
    assert_eq!(flag["duplikat"], true, "the other officer, not the entry itself");

    let lagi = ubah(&u.app, &u.token, &u.id, 1, 65_000, "salah baca").await;
    assert_eq!((lagi.status, &lagi.isi["data"]), (200, d), "sent twice");
    for (harga, alasan) in [(64_000, "salah baca"), (65_000, "alasan lain")] {
        let b = ubah(&u.app, &u.token, &u.id, 1, harga, alasan).await;
        assert_eq!((b.status, b.kode()), (409, "VERSI_BERUBAH"));
        assert_eq!(
            b.isi["error"]["details"],
            json!({ "versi": 2, "status": "DIAJUKAN" })
        );
    }
    assert_eq!(keadaan(&u.pool, &u.id).await, harap);
    let jejak = audit(&u.pool, &u.id).await;
    let sebelum = json!({ "harga": 70_000, "status": "KONFLIK" });
    let sesudah = json!({ "harga": 65_000, "status": "DIAJUKAN", "alasan": "salah baca" });
    assert_eq!(jejak, [("HARGA_UBAH".into(), sebelum, sesudah)]);

    // The first send, delivered again, still means this entry as it is now.
    let b = kirim(&u.app, &u.token, &u.kiriman).await;
    assert_eq!((b.status, &b.isi["data"]["versi"]), (200, &json!(2)));
    assert_eq!(b.isi["data"].get("harga"), None);

    let sama = ubah(&u.app, &u.token, &u.id, 2, 60_000, "ikut nota").await;
    assert_eq!((sama.status, &sama.isi["data"]["versi"]), (200, &json!(3)));
    let flag: Value = sqlx::query_scalar("SELECT flag_validasi FROM entri_harga WHERE id = $1")
        .bind(u.id.parse::<i64>().unwrap())
        .fetch_one(&u.pool)
        .await
        .unwrap();
    assert_eq!((&flag["bentrok"], flag.get("konflik")), (&json!(false), None));
}

#[tokio::test]
async fn c8_the_same_change_twice_at_the_same_time_is_one_change() {
    let Some(u) = konflik().await else { return };
    let kirim = || ubah(&u.app, &u.token, &u.id, 1, 65_000, "salah baca");
    let (a, b, c) = tokio::join!(kirim(), kirim(), kirim());
    assert_eq!([a.status, b.status, c.status], [200; 3]);
    let beda = |harga| ubah(&u.app, &u.token, &u.id, 2, harga, "salah baca");
    let (a, b) = tokio::join!(beda(61_000), beda(62_000));
    let mut status = [a.status, b.status];
    status.sort_unstable();
    assert_eq!(status, [200, 409]);
    assert_eq!(keadaan(&u.pool, &u.id).await.2.len(), 3);
    assert_eq!(audit(&u.pool, &u.id).await.len(), 2);
}

#[tokio::test]
async fn c4_an_officer_and_a_validator_never_both_win() {
    let Some(pool) = pool().await else { return };
    let (app, web, (_, v)) = (mobile(&pool), web(&pool), validator(&pool).await);
    let mut menang = [0, 0];
    for n in 0..8 {
        let ((_, token), t) = (petugas(&pool).await, tempat(&pool).await);
        let id = kirim(&app, &token, &harga(&t, 60_000, 0)).await.isi["data"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let isi = json!({ "action": "validasi", "ids": [id] });
        let validasi = async {
            tokio::time::sleep(std::time::Duration::from_millis(n)).await;
            minta(&web, Method::POST, "/v1/harga/bulk", Some(&v), &[], Some(isi)).await
        };
        let (u, w) = tokio::join!(ubah(&app, &token, &id, 1, 61_000, "salah baca"), validasi);
        assert_eq!(w.status, 200, "{w:?}");
        let (status, harga, versi) = keadaan(&pool, &id).await;
        match u.status {
            // The validator came second and validated the price that was there by then.
            200 => assert_eq!((status.as_str(), harga, versi.len()), ("DIVALIDASI", 61_000, 3)),
            409 => {
                assert_eq!(
                    (u.kode(), status.as_str(), harga),
                    ("ENTRI_TERKUNCI", "DIVALIDASI", 60_000)
                );
                assert_eq!(versi.len(), 2);
            }
            s => panic!("{s} {u:?}"),
        }
        menang[usize::from(u.status == 409)] += 1;
    }
    println!("petugas {}, validator {}", menang[0], menang[1]);

    // The validator holds the row: the officer waits, and then sees the decision and its version.
    let ((_, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let id = kirim(&app, &token, &harga(&t, 60_000, 0)).await.isi["data"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for (status, kode, versi) in [
        ("DRAF", "VERSI_BERUBAH", json!(2)),
        ("DIVALIDASI", "ENTRI_TERKUNCI", Value::Null),
    ] {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("UPDATE entri_harga SET status = $2::status_entri WHERE id = $1")
            .bind(id.parse::<i64>().unwrap())
            .bind(status)
            .execute(&mut *tx)
            .await
            .unwrap();
        let selesai = async {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            tx.commit().await.unwrap();
        };
        let (b, ()) = tokio::join!(ubah(&app, &token, &id, 1, 61_000, "salah baca"), selesai);
        assert_eq!(
            (b.status, b.kode(), &b.isi["error"]["details"]["versi"]),
            (409, kode, &versi)
        );
    }
}

#[tokio::test]
async fn c5_entries_of_others_do_not_exist() {
    let Some(u) = konflik().await else { return };
    let id = petugas(&u.pool).await.0;
    sqlx::query("UPDATE pengguna SET peran = 'OPS_KOORDINATOR', kabupaten_kode = '1171' WHERE id = $1")
        .bind(id)
        .execute(&u.pool)
        .await
        .unwrap();
    let izin = &["harga.input", "harga.validasi", "tugas.kelola"];
    let koordinator = token(Klien::Mobile, id, "OPS_KOORDINATOR", izin);
    let lain = petugas(&u.pool).await.1;
    for (token, entri) in [
        (&koordinator, u.id.as_str()),
        (&lain, &u.id),
        (&u.token, "0"),
        (&u.token, "abc"),
    ] {
        assert_eq!(
            ubah(&u.app, token, entri, 1, 65_000, "salah baca").await.status,
            404
        );
        assert_eq!(catatan(&u.app, token, entri, "x").await.status, 404);
    }
    let tanpa = bantu::token(Klien::Mobile, id, "OPS_KOORDINATOR", &["harga.lihat"]);
    assert_eq!(
        ubah(&u.app, &tanpa, &u.id, 1, 65_000, "salah baca").await.status,
        403
    );
    assert_eq!(catatan(&u.app, &tanpa, &u.id, "x").await.status, 403);
    assert_eq!(keadaan(&u.pool, &u.id).await.2.len(), 1);
}

#[tokio::test]
async fn c6_a_decision_of_the_validator_stands_and_a_returned_entry_can_be_fixed() {
    let Some(u) = konflik().await else { return };
    let v = validator(&u.pool).await.0;
    for (n, status) in ["DIVALIDASI", "DIPUBLIKASI", "DITOLAK"].into_iter().enumerate() {
        jadikan(&u.pool, &u.id, status, v).await;
        let versi = i64::try_from(n).unwrap() + 2;
        for versi in [1, versi] {
            let b = ubah(&u.app, &u.token, &u.id, versi, 65_000, "salah baca").await;
            assert_eq!((b.status, b.kode()), (409, "ENTRI_TERKUNCI"), "{status}");
        }
        let b = catatan(&u.app, &u.token, &u.id, "x").await;
        assert_eq!((b.status, b.kode()), (409, "BUKAN_KONFLIK"), "{status}");
    }
    jadikan(&u.pool, &u.id, "DRAF", v).await;
    let b = ubah(&u.app, &u.token, &u.id, 5, 65_000, "sudah dicek ulang").await;
    assert_eq!((b.status, &b.isi["data"]["versi"]), (200, &json!(6)), "{b:?}");
    let bersih: (bool, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT e.divalidasi_oleh IS NULL AND e.divalidasi_pada IS NULL AND e.ditolak_oleh IS NULL,
                e.alasan_penolakan,
                (SELECT r.dari::text || '>' || r.ke::text || ': ' || r.alasan FROM riwayat_status_entri r
                  WHERE r.entri_id = e.id ORDER BY r.id DESC LIMIT 1)
           FROM entri_harga e WHERE e.id = $1",
    )
    .bind(u.id.parse::<i64>().unwrap())
    .fetch_one(&u.pool)
    .await
    .unwrap();
    assert_eq!(
        bersih,
        (true, None, Some("DRAF>DIAJUKAN: sudah dicek ulang".into()))
    );
}

#[tokio::test]
async fn c7_wrong_input_names_the_field() {
    let Some(u) = konflik().await else { return };
    for (harga, alasan, field) in [
        (0, "salah baca", "harga"),
        (100_000_001, "salah baca", "harga"),
        (65_000, "ya", "alasan"),
        (65_000, "<b>tebal</b>", "alasan"),
        (65_000, "a\u{202e}bcd", "alasan"),
    ] {
        let b = ubah(&u.app, &u.token, &u.id, 1, harga, alasan).await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!(field)),
            "{b:?}"
        );
    }
    for teks in ["", "  ", "<script>", &"a".repeat(501)] {
        let b = catatan(&u.app, &u.token, &u.id, teks).await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!("catatan"))
        );
    }
    let path = format!("/v1/lapangan/harga/{}", u.id);
    let isi = json!({ "harga": 65_000, "alasan": "salah baca" });
    for header in [
        &[][..],
        &[("if-match", "*")],
        &[("if-match", "\"0\"")],
        &[("if-match", "x")],
    ] {
        let b = minta(
            &u.app,
            Method::PATCH,
            &path,
            Some(&u.token),
            header,
            Some(isi.clone()),
        )
        .await;
        assert_eq!((b.status, b.kode()), (400, "HEADER_WAJIB"), "{header:?}");
        assert_eq!(b.isi["error"]["details"]["header"], "If-Match");
    }
    let isi = Some(json!({ "catatan": "x" }));
    let b = minta(
        &u.app,
        Method::POST,
        &format!("{path}/catatan"),
        Some(&u.token),
        &[],
        isi,
    )
    .await;
    assert_eq!((b.status, b.kode()), (400, "HEADER_WAJIB"));
    assert_eq!(keadaan(&u.pool, &u.id).await.2.len(), 1);
}

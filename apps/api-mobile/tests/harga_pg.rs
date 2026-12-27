#![allow(clippy::unwrap_used, deprecated)]
//! `POST /v1/lapangan/harga` and `GET /v1/harga/saya`: acceptance criteria H1 to H14 of task 02.
//! Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use std::time::Duration;

use axum::http::Method;
use bantu::*;
use postgres_primary::sesi_ops::Klien;
use postgres_primary::{CakupanPeran, PgOps0510};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

async fn satu<T>(pool: &PgPool, sql: &str, id: &Value) -> T
where
    T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    let id: i64 = id.as_str().unwrap().parse().unwrap();
    sqlx::query_scalar(sql).bind(id).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn h1_a_valid_price_is_stored_with_history_task_and_audit() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let tugas = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await;
    let mut isi = harga(&t, 62_500, 10);
    isi["tugas_id"] = json!(tugas.to_string());
    let b = kirim(&app, &token, &isi).await;
    assert_eq!(b.status, 201, "{b:?}");
    let d = &b.isi["data"];
    assert_eq!(
        (&d["local_id"], &d["status"], &d["versi"]),
        (&isi["local_id"], &json!("DIAJUKAN"), &json!(1))
    );
    assert_eq!((&d["dalam_geofence"], &d["jarak_m"]), (&json!(true), &json!(0)));
    assert!(d["diterima_pada"].is_string() && b.isi["meta"]["request_id"].is_string());

    let e = &d["id"];
    assert_eq!(
        satu::<i64>(
            &pool,
            "SELECT COUNT(*) FROM riwayat_status_entri WHERE entri_id = $1",
            e
        )
        .await,
        1
    );
    assert_eq!(
        satu::<i64>(&pool, "SELECT tugas_id FROM tugas_entri WHERE entri_id = $1", e).await,
        tugas
    );
    let audit = "SELECT COUNT(*) FROM audit_log WHERE aksi = 'HARGA_INPUT' AND entitas_id = $1::bigint::text";
    assert_eq!(satu::<i64>(&pool, audit, e).await, 1);
    let kolom = "SELECT concat_ws('|', akurasi_m, sumber_lokasi, perangkat_id, versi_app) FROM entri_harga WHERE id = $1";
    assert_eq!(
        satu::<String>(&pool, kolom, e).await,
        "12.5|GPS|0190a5b2-7c1e-7000-8000-00000000000a|1.4.0"
    );
    let selesai: i32 = sqlx::query_scalar("SELECT jumlah_selesai FROM tugas_lapangan WHERE id = $1")
        .bind(tugas)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(selesai, 1);
}

#[tokio::test]
async fn h1_a_failure_halfway_leaves_nothing() {
    let Some(pool) = pool().await else { return };
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    // The audit row is written last; refuse it for this commodity only.
    sqlx::raw_sql(&format!(
        "CREATE FUNCTION uji_tolak_audit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
             IF NEW.sesudah->>'komoditas_kode' = '{}' THEN RAISE EXCEPTION 'uji'; END IF; RETURN NEW; END $$;
         CREATE TRIGGER a_uji_tolak BEFORE INSERT ON audit_log FOR EACH ROW EXECUTE FUNCTION uji_tolak_audit();",
        t.1
    ))
    .execute(&pool)
    .await
    .unwrap();
    let b = kirim(&mobile(&pool), &token, &harga(&t, 62_500, 10)).await;
    assert_eq!((b.status, b.kode()), (500, "KESALAHAN_SERVER"), "{b:?}");
    assert_eq!(jumlah_entri(&pool, id).await, 0);
}

#[tokio::test]
async fn h2_one_key_sent_three_times_at_once_is_one_entry() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let isi = harga(&t, 62_500, 10);
    let (a, b, c) = tokio::join!(
        kirim(&app, &token, &isi),
        kirim(&app, &token, &isi),
        kirim(&app, &token, &isi)
    );
    let mut status = [a.status, b.status, c.status];
    status.sort_unstable();
    assert_eq!(status, [200, 200, 201]);
    for r in [&a, &b, &c] {
        assert_eq!(r.isi["data"], a.isi["data"]);
        assert_eq!(r.headers.get("idempotent-replayed").is_some(), r.status == 200);
    }
    assert_eq!(jumlah_entri(&pool, id).await, 1);
}

#[tokio::test]
async fn h3_a_used_key_with_other_content_is_refused() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let isi = harga(&t, 62_500, 10);
    let pertama = kirim(&app, &token, &isi).await;
    let entri: i64 = pertama.isi["data"]["id"].as_str().unwrap().parse().unwrap();
    for (field, nilai) in [
        ("harga", json!(70_000)),
        ("tipe", json!("PRODUSEN")),
        ("akurasi_m", json!(99)),
    ] {
        let mut lain = isi.clone();
        lain[field] = nilai;
        let b = kirim(&app, &token, &lain).await;
        assert_eq!((b.status, b.kode()), (422, "KUNCI_DIPAKAI_ULANG"), "{field}");
    }
    // The price may change later; the first content still belongs to the key.
    sqlx::query("UPDATE entri_harga SET harga = 64000 WHERE id = $1")
        .bind(entri)
        .execute(&pool)
        .await
        .unwrap();
    let b = kirim(&app, &token, &isi).await;
    assert_eq!((b.status, &b.isi["data"]["versi"]), (200, &json!(2)));
    assert_eq!(jumlah_entri(&pool, id).await, 1);
}

#[tokio::test]
async fn h4_the_key_is_required_and_equals_the_local_id() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let isi = harga(&t, 62_500, 10);
    let lain = Uuid::new_v4().to_string();
    for (header, kode) in [
        (vec![], "HEADER_WAJIB"),
        (vec![("idempotency-key", "bukan-uuid")], "HEADER_WAJIB"),
        (vec![("idempotency-key", lain.as_str())], "VALIDASI_GAGAL"),
    ] {
        let b = minta(
            &app,
            Method::POST,
            "/v1/lapangan/harga",
            Some(&token),
            &header,
            Some(isi.clone()),
        )
        .await;
        assert_eq!((b.status, b.kode()), (400, kode), "{b:?}");
    }
    assert_eq!(jumlah_entri(&pool, id).await, 0);
}

#[tokio::test]
async fn h5_a_conflict_is_stored_and_answered_the_same_again() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (a, (id, token), t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    let tugas = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await;
    // Three validated prices of last week give a median.
    for (harga, status) in [
        (60_000, "DIVALIDASI"),
        (61_000, "DIPUBLIKASI"),
        (63_000, "DIVALIDASI"),
        (1, "DIAJUKAN"),
    ] {
        sqlx::query(
            "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, dicatat_pada, status)
             VALUES ($1, $2, 'KONSUMEN', $3, 'kg', $4, NOW() - interval '2 days', $5::text::status_entri)",
        )
        .bind(&t.1)
        .bind(&t.0)
        .bind(harga)
        .bind(a.0)
        .bind(status)
        .execute(&pool)
        .await
        .unwrap();
    }
    assert_eq!(kirim(&app, &a.1, &harga(&t, 62_000, 30)).await.status, 201);
    let isi = harga(&t, 68_500, 10);
    let b = kirim(&app, &token, &isi).await;
    assert_eq!((b.status, b.kode()), (409, "HARGA_KONFLIK"), "{b:?}");
    let d = &b.isi["error"]["details"];
    assert_eq!(
        (&d["pembanding"]["harga"], &d["median_7_hari"]),
        (&json!(62_000), &json!(61_000))
    );
    assert_eq!((&d["selisih_persen"], &d["versi"]), (&json!(10.5), &json!(1)));
    assert!(!b.isi.to_string().contains("Petugas Rahasia"), "{b:?}");

    let ulang = kirim(&app, &token, &isi).await;
    assert_eq!((ulang.status, &ulang.isi["error"]["details"]), (409, d));
    assert_eq!(jumlah_entri(&pool, id).await, 1);

    let peristiwa: Vec<serde_json::Value> = sqlx::query_scalar(
        "SELECT payload FROM outbox WHERE event_type = 'HARGA_KONFLIK' AND payload->>'pengguna_id' = $1",
    )
    .bind(id.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        peristiwa,
        [json!({ "pengguna_id": id, "rujukan": [d["harga_id"]] })]
    );

    let saya = ambil(&app, &token, "/v1/harga/saya?status=KONFLIK").await;
    assert_eq!(saya.isi["data"].as_array().unwrap().len(), 1);
    assert_eq!(
        (&saya.isi["data"][0]["id"], &saya.isi["data"][0]["status"]),
        (&d["harga_id"], &json!("KONFLIK"))
    );
    assert_eq!(
        satu::<i64>(
            &pool,
            "SELECT tugas_id FROM tugas_entri WHERE entri_id = $1",
            &d["harga_id"]
        )
        .await,
        tugas
    );

    // A conflict is nobody's reference: the first officer still sees no other price.
    assert_eq!(kirim(&app, &a.1, &harga(&t, 62_100, 5)).await.status, 201);
}

#[tokio::test]
async fn h6_two_officers_at_the_same_moment_do_not_both_pass() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    for _ in 0..5 {
        let (a, b, t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
        let (isi_a, isi_b) = (harga(&t, 60_000, 5), harga(&t, 65_000, 5));
        let (x, y) = tokio::join!(kirim(&app, &a.1, &isi_a), kirim(&app, &b.1, &isi_b));
        let mut status = [x.status, y.status];
        status.sort_unstable();
        assert_eq!(status, [201, 409], "{x:?} {y:?}");
    }
}

#[tokio::test]
async fn h7_the_window_is_three_hours_and_equal_prices_agree() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (a, b) = (petugas(&pool).await, petugas(&pool).await);
    let pada = chrono::Utc::now() - chrono::Duration::hours(10);
    for (detik, nilai, status) in [(10_800, 65_000, 409), (10_801, 65_000, 201), (60, 60_000, 201)] {
        let t = tempat(&pool).await;
        let (mut satu, mut dua) = (harga(&t, 60_000, 0), harga(&t, nilai, 0));
        satu["dicatat_pada"] = json!(pada);
        dua["dicatat_pada"] = json!(pada + chrono::Duration::seconds(detik));
        assert_eq!(kirim(&app, &a.1, &satu).await.status, 201);
        assert_eq!(kirim(&app, &b.1, &dua).await.status, status, "{detik} {nilai}");
    }
}

#[tokio::test]
async fn h8_without_the_code_of_ethics_nothing_is_stored() {
    let Some(pool) = pool().await else { return };
    let ((id, token), t) = (petugas_baru(&pool).await, tempat(&pool).await);
    let b = kirim(&mobile(&pool), &token, &harga(&t, 62_500, 10)).await;
    assert_eq!((b.status, b.kode()), (422, "KODE_ETIK_BELUM"));
    assert_eq!(jumlah_entri(&pool, id).await, 0);
}

#[tokio::test]
async fn h9_outside_the_market_is_accepted_and_marked() {
    let Some(pool) = pool().await else { return };
    let ((_, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let mut isi = harga(&t, 62_500, 10);
    isi["lat"] = json!(LAT + 0.01);
    isi["sumber_lokasi"] = json!("simulasi");
    let b = kirim(&mobile(&pool), &token, &isi).await;
    assert_eq!(
        (
            b.status,
            &b.isi["data"]["dalam_geofence"],
            &b.isi["data"]["jarak_m"]
        ),
        (201, &json!(false), &json!(1112))
    );
    let flag: Value = satu(
        &pool,
        "SELECT flag_validasi FROM entri_harga WHERE id = $1",
        &b.isi["data"]["id"],
    )
    .await;
    assert_eq!(
        (&flag["lokasi_simulasi"], &flag["luar_geofence"]),
        (&json!(true), &json!(true))
    );
}

#[tokio::test]
async fn h10_a_task_must_be_the_officers_own_open_and_matching() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), (lain, _), t, u) = (
        petugas(&pool).await,
        petugas(&pool).await,
        tempat(&pool).await,
        tempat(&pool).await,
    );
    let orang_lain = tugas_baru(&pool, lain, &t.0, &[&t.1], "1 day").await;
    let pasar_lain = tugas_baru(&pool, id, &u.0, &[&t.1], "1 day").await;
    let komoditas_lain = tugas_baru(&pool, id, &t.0, &[&u.1], "1 day").await;
    let selesai = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await;
    sqlx::query("UPDATE tugas_lapangan SET status = 'SELESAI' WHERE id = $1")
        .bind(selesai)
        .execute(&pool)
        .await
        .unwrap();
    let mut pesan = Vec::new();
    let semua = [orang_lain, pasar_lain, komoditas_lain, selesai, i64::MAX].map(|n| n.to_string());
    for tugas in semua.iter().map(String::as_str).chain(["bukan-id"]) {
        let mut isi = harga(&t, 62_500, 10);
        isi["tugas_id"] = json!(tugas);
        let b = kirim(&app, &token, &isi).await;
        assert_eq!((b.status, b.kode()), (422, "TUGAS_TIDAK_COCOK"), "{tugas}");
        pesan.push(b.isi["error"]["message"].clone());
    }
    pesan.dedup();
    assert_eq!(
        pesan.len(),
        1,
        "a task of somebody else looks like one that does not exist"
    );
    assert_eq!(jumlah_entri(&pool, id).await, 0);
}

#[tokio::test]
async fn h11_history_is_the_callers_own_and_pages_stay_stable() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), (_, lain), t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    assert_eq!(kirim(&app, &lain, &harga(&t, 60_000, 1)).await.status, 201);
    let pada = chrono::Utc::now() - chrono::Duration::hours(2);
    let mut dikirim = Vec::new();
    for _ in 0..5 {
        // Same moment: only the id orders them.
        let mut isi = harga(&t, 60_000, 0);
        isi["dicatat_pada"] = json!(pada);
        dikirim.push(kirim(&app, &token, &isi).await.isi["data"]["id"].clone());
    }
    dikirim.reverse();
    let mut terbaca = Vec::new();
    let mut cursor = String::new();
    loop {
        let b = ambil(&app, &token, &format!("/v1/harga/saya?limit=2&cursor={cursor}")).await;
        assert_eq!(b.status, 200, "{b:?}");
        terbaca.extend(b.isi["data"].as_array().unwrap().iter().map(|e| e["id"].clone()));
        assert_eq!(kirim(&app, &token, &harga(&t, 60_000, 0)).await.status, 201);
        match b.isi["next_cursor"].as_str() {
            Some(c) => cursor = c.to_owned(),
            None => break,
        }
    }
    assert_eq!(terbaca, dikirim);

    // Also for a role that may see the whole province elsewhere.
    let luas = token_provinsi(id);
    let b = ambil(&app, &luas, "/v1/harga/saya?limit=100").await;
    assert_eq!(
        b.isi["data"].as_array().unwrap().len() as i64,
        jumlah_entri(&pool, id).await
    );
    let e = &b.isi["data"][0];
    assert_eq!(
        (&e["komoditas"]["id"], &e["pasar"]["id"], &e["tipe"]),
        (&json!(t.1), &json!(t.0), &json!("ECERAN"))
    );
    assert_eq!(
        (&e["foto_thumb_url"], &e["ada_foto"], &e["versi"]),
        (&Value::Null, &json!(false), &json!(1))
    );

    let kemarin = ambil(&app, &token, "/v1/harga/saya?tanggal=2020-01-01").await;
    assert_eq!(
        (kemarin.status, &kemarin.isi["data"], &kemarin.isi["next_cursor"]),
        (200, &json!([]), &Value::Null)
    );
    for (kueri, field) in [
        ("limit=0", "limit"),
        ("status=X", "status"),
        ("cursor=x", "cursor"),
        ("tanggal=x", "tanggal"),
    ] {
        let b = ambil(&app, &token, &format!("/v1/harga/saya?{kueri}")).await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!(field))
        );
    }
}

fn token_provinsi(id: Uuid) -> String {
    token(
        Klien::Mobile,
        id,
        "ADMIN_SISTEM",
        &["harga.input", "harga.lihat", "harga.validasi"],
    )
}

#[tokio::test]
async fn h12_a_validator_cannot_process_a_conflict() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (a, b, (validator, _), t) = (
        petugas(&pool).await,
        petugas(&pool).await,
        petugas(&pool).await,
        tempat(&pool).await,
    );
    assert_eq!(kirim(&app, &a.1, &harga(&t, 60_000, 5)).await.status, 201);
    let konflik = kirim(&app, &b.1, &harga(&t, 70_000, 5)).await;
    let id: i64 = konflik.isi["error"]["details"]["harga_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let ops = PgOps0510::new(pool.clone());
    let semua = CakupanPeran {
        semua: true,
        kabupaten_kode: None,
        pemilik_id: None,
    };
    for aksi in ["validasi", "publikasi", "tolak", "kembalikan"] {
        let aksi = ::harga::transisi::AksiHarga::parse(aksi).unwrap();
        let hasil = ops
            .bulk_harga_tx(&[id], aksi, validator, &semua, Some("alasan uji"), None)
            .await
            .unwrap();
        assert_eq!(hasil.dilewati, [(id, "status_tidak_sesuai")], "{aksi:?}");
    }
    let ajukan = ::harga::transisi::AksiHarga::Ajukan;
    assert_eq!(
        ops.bulk_harga_tx(&[id], ajukan, a.0, &semua, None, None)
            .await
            .unwrap()
            .dilewati,
        [(id, "bukan_pemilik")]
    );
    assert_eq!(
        ops.bulk_harga_tx(&[id], ajukan, b.0, &semua, None, None)
            .await
            .unwrap()
            .berhasil,
        [id]
    );
}

#[tokio::test]
async fn h13_the_web_still_asks_before_storing_a_conflict() {
    let Some(pool) = pool().await else { return };
    let (web, app) = (web(&pool), mobile(&pool));
    let (a, (id, _), t) = (
        petugas(&pool).await,
        petugas_baru(&pool).await,
        tempat(&pool).await,
    );
    assert_eq!(kirim(&app, &a.1, &harga(&t, 60_000, 5)).await.status, 201);
    let token = token(Klien::Web, id, "OPS_MAHASISWA", IZIN_PETUGAS);
    for path in ["/v1/harga", "/v1/lapangan/harga"] {
        let mut isi = json!({ "komoditas_kode": t.1, "pasar_id": t.0, "harga": 70_000, "tipe": "KONSUMEN" });
        let b = minta(&web, Method::POST, path, Some(&token), &[], Some(isi.clone())).await;
        assert_eq!(b.status, 409, "{b:?}");
        assert_eq!(b.isi["data"]["versi_server"]["harga"], 60_000);
        assert_eq!(b.isi["data"]["versi_server"]["petugas"], "Petugas Rahasia");
        isi["pertahankan"] = json!(true);
        let b = minta(&web, Method::POST, path, Some(&token), &[], Some(isi)).await;
        assert_eq!(
            (b.status, &b.isi["data"]["status"]),
            (201, &json!("DIAJUKAN")),
            "{b:?}"
        );
    }
    assert_eq!(jumlah_entri(&pool, id).await, 2);
}

#[tokio::test]
async fn h14_without_a_database_the_answer_is_503() {
    let mati = PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(300))
        .connect_lazy("postgres://x:x@127.0.0.1:1/x")
        .unwrap();
    let app = mobile(&mati);
    let token = token(Klien::Mobile, Uuid::new_v4(), "OPS_MAHASISWA", IZIN_PETUGAS);
    let t = ("PSR".to_owned(), "KOM".to_owned());
    for b in [
        kirim(&app, &token, &harga(&t, 62_500, 10)).await,
        ambil(&app, &token, "/v1/harga/saya").await,
    ] {
        assert_eq!((b.status, b.kode()), (503, "LAYANAN_TIDAK_TERSEDIA"), "{b:?}");
    }
}

#[tokio::test]
async fn business_rules_and_wrong_fields_have_their_own_codes() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let depan = chrono::Utc::now() + chrono::Duration::minutes(6);
    for (field, nilai, status, kode) in [
        ("tipe", json!("GROSIR"), 422, "TIPE_BELUM_DIDUKUNG"),
        ("dicatat_pada", json!(depan), 422, "WAKTU_MASA_DEPAN"),
        ("lat", json!(-6.2), 422, "KOORDINAT_DI_LUAR_ACEH"),
        ("pasar_id", json!("TIDAK-ADA"), 422, "ACUAN_TIDAK_AKTIF"),
        ("tipe", json!("KONSUMEN"), 400, "VALIDASI_GAGAL"),
        ("harga", json!(0), 400, "VALIDASI_GAGAL"),
        ("harga", json!(100_000_001), 400, "VALIDASI_GAGAL"),
        ("lat", Value::Null, 400, "VALIDASI_GAGAL"),
        ("akurasi_m", Value::Null, 400, "VALIDASI_GAGAL"),
        ("sumber_lokasi", json!("wifi"), 400, "VALIDASI_GAGAL"),
        ("sumber_lokasi", Value::Null, 400, "VALIDASI_GAGAL"),
        ("local_id", json!("bukan-uuid"), 400, "HEADER_WAJIB"),
    ] {
        let mut isi = harga(&t, 62_500, 10);
        isi[field] = nilai;
        let b = kirim(&app, &token, &isi).await;
        assert_eq!((b.status, b.kode()), (status, kode), "{field} {b:?}");
        if kode == "VALIDASI_GAGAL" {
            assert_eq!(b.isi["error"]["details"]["field"], field);
        }
    }
    assert_eq!(jumlah_entri(&pool, id).await, 0);
}

#[tokio::test]
async fn only_a_mobile_token_with_the_right_permission_gets_in() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let id = Uuid::new_v4();
    let isi = harga(&("P".into(), "K".into()), 1, 0);
    for (metode, path) in [
        (Method::POST, "/v1/lapangan/harga"),
        (Method::GET, "/v1/harga/saya"),
    ] {
        for (token, status) in [
            (None, 401),
            (Some(token(Klien::Web, id, "OPS_MAHASISWA", IZIN_PETUGAS)), 401),
            (
                Some(token(
                    Klien::Mobile,
                    id,
                    "OPS_MAHASISWA",
                    &["tugas.lihat_sendiri"],
                )),
                403,
            ),
        ] {
            let b = minta(
                &app,
                metode.clone(),
                path,
                token.as_deref(),
                &[],
                Some(isi.clone()),
            )
            .await;
            assert_eq!(b.status, status, "{metode} {path}");
        }
    }
}

#[tokio::test]
async fn a_conflict_counts_in_no_report() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (a, b, t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    let laporan = async || -> (Option<f64>, i32) {
        sqlx::query("REFRESH MATERIALIZED VIEW mv_kpi_operasional")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query_as(
            "SELECT (SELECT SUM(penyebut) FROM mv_kpi_operasional WHERE komoditas_kode = $1),
                    (SELECT total_entri FROM kinerja_petugas WHERE petugas_id = $2)",
        )
        .bind(&t.1)
        .bind(b.0)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    assert_eq!(kirim(&app, &a.1, &harga(&t, 60_000, 0)).await.status, 201);
    let sebelum = laporan().await;
    assert!(sebelum.0.is_some_and(|n| n > 0.0), "{sebelum:?}");
    assert_eq!(kirim(&app, &b.1, &harga(&t, 70_000, 0)).await.status, 409);
    assert_eq!(laporan().await, sebelum);
    assert_eq!(kirim(&app, &b.1, &harga(&t, 60_000, 0)).await.status, 201);
    assert_ne!(laporan().await, sebelum);
}

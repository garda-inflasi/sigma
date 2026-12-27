#![allow(clippy::unwrap_used, deprecated)]
//! `/v1/lapangan/tugas/*`: acceptance criteria T1 to T7 of task 03. Needs `TEST_DATABASE_URL`; skipped without it.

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

const SAYA: &str = "/v1/lapangan/tugas/saya";

async fn selesaikan(app: &Router, token: &str, isi: Value) -> Balasan {
    minta(
        app,
        Method::POST,
        "/v1/lapangan/tugas/bulk",
        Some(token),
        &[],
        Some(isi),
    )
    .await
}

async fn dengan_etag(app: &Router, token: &str, etag: &str) -> Balasan {
    minta(
        app,
        Method::GET,
        SAYA,
        Some(token),
        &[("if-none-match", etag)],
        None,
    )
    .await
}

fn id_semua(b: &Balasan) -> Vec<String> {
    let id = |t: &Value| t["id"].as_str().unwrap().to_owned();
    b.isi["data"].as_array().unwrap().iter().map(id).collect()
}

#[tokio::test]
async fn t1_only_the_callers_own_tasks_are_shown() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), (lain, _), t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    let milik = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await;
    let asing = tugas_baru(&pool, lain, &t.0, &[&t.1], "1 day").await;
    // Also for a role that manages the tasks of a whole province on the web.
    let kelola = bantu::token(Klien::Mobile, id, "ADMIN_SISTEM", &["tugas.kelola"]);
    for token in [&token, &kelola] {
        let b = ambil(&app, token, SAYA).await;
        assert_eq!((b.status, id_semua(&b)), (200, vec![milik.to_string()]), "{b:?}");
        assert_eq!(
            ambil(&app, token, &format!("/v1/lapangan/tugas/{milik}"))
                .await
                .status,
            200
        );
        for path in [
            asing.to_string(),
            i64::MAX.to_string(),
            "x".into(),
            format!("0{milik}"),
        ] {
            let b = ambil(&app, token, &format!("/v1/lapangan/tugas/{path}")).await;
            assert_eq!((b.status, b.kode()), (404, "TIDAK_DITEMUKAN"), "{path}");
        }
    }
    let b = ambil(&app, &token, SAYA).await;
    let d = &b.isi["data"][0];
    assert_eq!(
        (&d["pasar"]["id"], &d["tipe_pencatatan"], &d["status"]),
        (&json!(t.0), &json!("ECERAN"), &json!("BELUM"))
    );
    assert_eq!((&d["jumlah_selesai"], &d["target"]), (&json!(0), &json!(1)));
}

#[tokio::test]
async fn t2_the_etag_follows_the_clock_and_new_prices() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t, u) = (petugas(&pool).await, tempat(&pool).await, tempat(&pool).await);
    let tugas = tugas_baru(&pool, id, &t.0, &[&t.1, &u.1], "2 seconds").await;
    let etag = |b: &Balasan| b.headers["etag"].to_str().unwrap().to_owned();
    let awal = etag(&ambil(&app, &token, SAYA).await);
    for sama in [awal.clone(), format!("W/{awal}"), format!("\"x\", {awal}")] {
        let b = dengan_etag(&app, &token, &sama).await;
        assert_eq!(
            (b.status, &b.isi, etag(&b)),
            (304, &Value::Null, awal.clone()),
            "{sama}"
        );
    }
    assert_eq!(kirim(&app, &token, &harga(&t, 60_000, 0)).await.status, 201);
    let b = dengan_etag(&app, &token, &awal).await;
    assert_eq!((b.status, &b.isi["data"][0]["status"]), (200, &json!("BERJALAN")));
    let berjalan = etag(&b);
    assert_ne!(berjalan, awal);

    // Nothing is written: only the deadline passes.
    tokio::time::sleep(std::time::Duration::from_millis(2100)).await;
    let b = dengan_etag(&app, &token, &berjalan).await;
    assert_eq!(
        (b.status, &b.isi["data"][0]["status"]),
        (200, &json!("TERLAMBAT"))
    );
    assert_eq!(id_semua(&b), [tugas.to_string()]);
}

#[tokio::test]
async fn t3_the_filter_takes_several_statuses() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), t) = (petugas(&pool).await, tempat(&pool).await);
    let belum = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await.to_string();
    let terlambat = tugas_baru(&pool, id, &t.0, &[&t.1], "-1 day").await.to_string();
    let selesai = tugas_baru(&pool, id, &t.0, &[&t.1], "-2 days").await;
    sqlx::query("UPDATE tugas_lapangan SET status = 'SELESAI' WHERE id = $1")
        .bind(selesai)
        .execute(&pool)
        .await
        .unwrap();
    let selesai = selesai.to_string();
    for (kueri, id) in [
        ("", vec![&terlambat, &belum, &selesai]),
        ("?status=", vec![&terlambat, &belum, &selesai]),
        ("?status=BELUM,TERLAMBAT", vec![&terlambat, &belum]),
        ("?status=SELESAI", vec![&selesai]),
        ("?status=BERJALAN", vec![]),
    ] {
        let b = ambil(&app, &token, &format!("{SAYA}{kueri}")).await;
        assert_eq!(id_semua(&b).iter().collect::<Vec<_>>(), id, "{kueri}");
    }
    let b = ambil(&app, &token, &format!("{SAYA}?status=BELUM,BATAL")).await;
    assert_eq!(
        (b.status, &b.isi["error"]["details"]["field"]),
        (400, &json!("status"))
    );
}

#[tokio::test]
async fn t4_the_checklist_shows_the_newest_price_whatever_its_status() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((_, lain), (id, token), t, u) = (
        petugas(&pool).await,
        petugas(&pool).await,
        tempat(&pool).await,
        tempat(&pool).await,
    );
    let tugas = tugas_baru(&pool, id, &t.0, &[&u.1, &t.1], "1 day").await;
    assert_eq!(kirim(&app, &lain, &harga(&t, 60_000, 5)).await.status, 201);
    let konflik = kirim(&app, &token, &harga(&t, 70_000, 5)).await;
    let harga_id = konflik.isi["error"]["details"]["harga_id"].clone();
    let rincian = async || {
        let b = ambil(&app, &token, &format!("/v1/lapangan/tugas/{tugas}")).await;
        assert_eq!(b.isi["data"]["jumlah_selesai"], 1);
        b.isi["data"]["rincian_komoditas"].clone()
    };
    let r = rincian().await;
    let kosong = json!({ "komoditas_id": u.1, "nama": format!("Komoditas {}", u.1), "satuan": "kg", "terisi": false,
                         "harga_id": null, "status_harga": null });
    assert_eq!(r[0], kosong, "in the order of the task");
    assert_eq!(
        (&r[1]["terisi"], &r[1]["harga_id"], &r[1]["status_harga"]),
        (&json!(true), &harga_id, &json!("KONFLIK"))
    );

    let baru = kirim(&app, &token, &harga(&t, 60_000, 1)).await.isi["data"]["id"].clone();
    assert_eq!(rincian().await[1]["harga_id"], baru);
    sqlx::query(
        "UPDATE entri_harga SET status = 'DITOLAK', alasan_penolakan = 'uji' WHERE id = $1::text::bigint",
    )
    .bind(baru.as_str().unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let r = rincian().await;
    assert_eq!(
        (&r[1]["terisi"], &r[1]["status_harga"]),
        (&json!(true), &json!("DITOLAK"))
    );
}

#[tokio::test]
async fn t5_t6_filled_tasks_close_once_and_the_others_tell_why() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let ((id, token), (lain, _), t) = (petugas(&pool).await, petugas(&pool).await, tempat(&pool).await);
    let penuh = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await;
    assert_eq!(kirim(&app, &token, &harga(&t, 60_000, 0)).await.status, 201);
    let kurang = tugas_baru(&pool, id, &t.0, &[&t.1], "1 day").await.to_string();
    let asing = tugas_baru(&pool, lain, &t.0, &[&t.1], "1 day").await.to_string();
    let penuh = penuh.to_string();
    let isi = json!({ "tugas_ids": [penuh, kurang, asing, "x", penuh], "status": "SELESAI" });
    let b = selesaikan(&app, &token, isi.clone()).await;
    assert_eq!(
        (b.status, &b.isi["data"]["diperbarui"]),
        (200, &json!([penuh])),
        "{b:?}"
    );
    let lewat = |id: &str, code: &str| json!({ "id": id, "code": code });
    let sisa = [
        lewat(&kurang, "BELUM_LENGKAP"),
        lewat(&asing, "TIDAK_DITEMUKAN"),
        lewat("x", "TIDAK_DITEMUKAN"),
    ];
    assert_eq!(b.isi["data"]["dilewati"], json!(sisa));

    let b = selesaikan(&app, &token, isi).await;
    assert_eq!(
        (&b.isi["data"]["diperbarui"], &b.isi["data"]["dilewati"][0]),
        (&json!([]), &lewat(&penuh, "SUDAH_SELESAI"))
    );
    let audit: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_log WHERE aksi = 'TUGAS_TANDAI_SELESAI' AND aktor_id = $1",
    )
    .bind(id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit, 1);

    for (isi, field) in [
        (json!({ "tugas_ids": [], "status": "SELESAI" }), "tugas_ids"),
        (
            json!({ "tugas_ids": vec!["1"; 501], "status": "SELESAI" }),
            "tugas_ids",
        ),
        (json!({ "tugas_ids": ["1"], "status": "BELUM" }), "status"),
    ] {
        let b = selesaikan(&app, &token, isi).await;
        assert_eq!(
            (b.status, &b.isi["error"]["details"]["field"]),
            (400, &json!(field))
        );
    }
    // The offline download of the web is not part of the mobile contract.
    let b = selesaikan(
        &app,
        &token,
        json!({ "ids": ["1"], "action": "unduh_data_acuan" }),
    )
    .await;
    assert_eq!(b.status, 400);
}

#[tokio::test]
async fn permissions_and_audience_are_checked() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let id = Uuid::new_v4();
    for (token, status) in [
        (token(Klien::Mobile, id, "OPS_MAHASISWA", &["harga.input"]), 403),
        (token(Klien::Web, id, "OPS_MAHASISWA", IZIN_PETUGAS), 401),
    ] {
        assert_eq!(ambil(&app, &token, SAYA).await.status, status);
        assert_eq!(ambil(&app, &token, "/v1/lapangan/tugas/1").await.status, status);
        assert_eq!(
            selesaikan(&app, &token, json!({ "tugas_ids": ["1"], "status": "SELESAI" }))
                .await
                .status,
            status
        );
    }
}

const TUGAS: &str = "/v1/lapangan/tugas";

/// A coordinator of one regency, signed in on the web.
async fn koordinator(pool: &PgPool, kabupaten: &str) -> (Uuid, String) {
    let (id, _) = petugas_baru(pool).await;
    sqlx::query("UPDATE pengguna SET peran = 'OPS_KOORDINATOR', kabupaten_kode = $2 WHERE id = $1")
        .bind(id)
        .bind(kabupaten)
        .execute(pool)
        .await
        .unwrap();
    (
        id,
        bantu::token(Klien::Web, id, "OPS_KOORDINATOR", &["tugas.kelola"]),
    )
}

async fn petugas_di(pool: &PgPool, kabupaten: &str) -> (Uuid, String) {
    let (id, token) = petugas(pool).await;
    sqlx::query("UPDATE pengguna SET kabupaten_kode = $2 WHERE id = $1")
        .bind(id)
        .bind(kabupaten)
        .execute(pool)
        .await
        .unwrap();
    (id, token)
}

async fn tulis(app: &Router, metode: Method, path: &str, token: &str, isi: Value) -> Balasan {
    minta(app, metode, path, Some(token), &[], Some(isi)).await
}

fn isi_tugas(t: &(String, String), petugas: &[Uuid]) -> Value {
    json!({
        "judul": "Survei pagi", "pasar_id": t.0, "petugas_ids": petugas, "komoditas": [t.1], "tipe": "KONSUMEN",
        "tenggat": chrono::Utc::now() + chrono::Duration::days(1)
    })
}

/// Payloads of `TUGAS_BARU` about one task.
async fn peristiwa(pool: &PgPool, tugas: &str) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT payload FROM outbox WHERE event_type = 'TUGAS_BARU' AND aggregate_id = $1 ORDER BY created_at",
    )
    .bind(tugas)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn jejak(pool: &PgPool, aktor: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT aksi FROM audit_log WHERE aktor_id = $1 ORDER BY id")
        .bind(aktor)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn t7_a_coordinator_gives_tasks_in_their_own_regency_only() {
    let Some(pool) = pool().await else { return };
    let (web, hp) = (web(&pool), mobile(&pool));
    let (koor, k) = koordinator(&pool, "1171").await;
    let (_, k_lain) = koordinator(&pool, "1172").await;
    let ((a, token_a), (b, _), (jauh, _)) = (
        petugas_di(&pool, "1171").await,
        petugas_di(&pool, "1171").await,
        petugas_di(&pool, "1172").await,
    );
    let t = tempat(&pool).await;

    let isi = isi_tugas(&t, &[a, b]);
    let r = tulis(&web, Method::POST, TUGAS, &k, isi.clone()).await;
    assert_eq!(r.status, 201, "{r:?}");
    let dibuat = r.isi["data"]["dibuat"].as_array().unwrap().clone();
    assert_eq!(dibuat.len(), 2);
    for d in &dibuat {
        let id = d["id"]
            .as_str()
            .map_or_else(|| d["id"].to_string(), str::to_owned);
        let harap = json!({ "pengguna_id": d["petugas_id"], "rujukan": [id] });
        assert_eq!(peristiwa(&pool, &id).await, [harap]);
    }
    // The same request again gives nobody a second task or notification.
    let r = tulis(&web, Method::POST, TUGAS, &k, isi).await;
    assert_eq!((r.status, &r.isi["data"]["dibuat"]), (200, &json!([])), "{r:?}");
    assert_eq!(r.isi["data"]["sudah_ada"].as_array().unwrap().len(), 2);
    assert_eq!(jejak(&pool, koor).await, ["TUGAS_BUAT"]);

    // The officer finds it on the phone.
    let saya = ambil(&hp, &token_a, SAYA).await;
    assert_eq!(id_semua(&saya).len(), 1);
    let id = id_semua(&saya)[0].clone();
    assert_eq!(saya.isi["data"][0]["pasar"]["id"], json!(t.0));

    // Not in another regency, not for its officers, and not without the permission.
    let r = tulis(&web, Method::POST, TUGAS, &k_lain, isi_tugas(&t, &[jauh])).await;
    assert_eq!(r.status, 403, "{r:?}");
    let r = tulis(&web, Method::POST, TUGAS, &k, isi_tugas(&t, &[a, jauh])).await;
    assert_eq!(r.status, 400, "{r:?}");
    assert_eq!(
        id_semua(&ambil(&hp, &token_a, SAYA).await).len(),
        1,
        "all or nothing"
    );
    let satu = format!("{TUGAS}/{id}");
    let r = tulis(&web, Method::PATCH, &satu, &k_lain, json!({ "judul": "x y z" })).await;
    assert_eq!(r.status, 404, "{r:?}");
    let tanpa = bantu::token(Klien::Web, koor, "OPS_KOORDINATOR", &["tugas.lihat_sendiri"]);
    for (metode, path, isi) in [
        (Method::POST, TUGAS, isi_tugas(&t, &[a])),
        (Method::PATCH, satu.as_str(), json!({ "judul": "x y z" })),
        (Method::GET, "/v1/lapangan/tugas/penerima", Value::Null),
    ] {
        assert_eq!(tulis(&web, metode, path, &tanpa, isi).await.status, 403, "{path}");
    }
    let r = ambil(&web, &k, "/v1/lapangan/tugas/penerima").await;
    let ids: Vec<&Value> = r.isi["data"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["id"])
        .collect();
    assert!(ids.contains(&&json!(a)) && ids.contains(&&json!(b)) && !ids.contains(&&json!(jauh)));

    // The phone has no way to make tasks.
    let k_hp = bantu::token(Klien::Mobile, koor, "OPS_KOORDINATOR", &["tugas.kelola"]);
    let r = tulis(&hp, Method::POST, TUGAS, &k_hp, isi_tugas(&t, &[a])).await;
    assert!(matches!(r.status, 404 | 405), "{r:?}");
}

#[tokio::test]
async fn t7_a_changed_task_is_announced_only_to_a_new_officer() {
    let Some(pool) = pool().await else { return };
    let (web, hp) = (web(&pool), mobile(&pool));
    let (koor, k) = koordinator(&pool, "1171").await;
    let ((a, token_a), (b, token_b), t) = (
        petugas_di(&pool, "1171").await,
        petugas_di(&pool, "1171").await,
        tempat(&pool).await,
    );
    assert_eq!(
        tulis(&web, Method::POST, TUGAS, &k, isi_tugas(&t, &[a]))
            .await
            .status,
        201
    );
    let id = id_semua(&ambil(&hp, &token_a, SAYA).await)[0].clone();
    let satu = format!("{TUGAS}/{id}");
    let ubah = async |isi: Value| tulis(&web, Method::PATCH, &satu, &k, isi).await;

    let r = ubah(json!({ "judul": "Survei siang" })).await;
    assert_eq!(
        (r.status, &r.isi["data"]["judul"]),
        (200, &json!("Survei siang")),
        "{r:?}"
    );
    assert_eq!(peristiwa(&pool, &id).await.len(), 1);
    assert_eq!(
        ubah(json!({ "judul": "Survei siang" })).await.status,
        200,
        "nothing to do"
    );
    assert_eq!(ubah(json!({ "petugas_id": b })).await.status, 200);
    let semua = peristiwa(&pool, &id).await;
    assert_eq!((semua.len(), &semua[1]["pengguna_id"]), (2, &json!(b)));
    assert_eq!(
        jejak(&pool, koor).await,
        ["TUGAS_BUAT", "TUGAS_UBAH", "TUGAS_UBAH"]
    );
    assert!(id_semua(&ambil(&hp, &token_a, SAYA).await).is_empty());
    assert_eq!(
        id_semua(&ambil(&hp, &token_b, SAYA).await),
        std::slice::from_ref(&id)
    );

    // Wrong or misspelled values change nothing.
    for isi in [
        json!({ "judul": " " }),
        json!({ "tenggat": "2020-01-01T00:00:00Z" }),
        json!({ "judull": "x" }),
    ] {
        assert_eq!(ubah(isi.clone()).await.status, 400, "{isi}");
    }
    // With a price the officer and the market stay, the deadline may still move.
    let mut isi = harga(&t, 60_000, 0);
    isi["tugas_id"] = json!(id);
    assert_eq!(kirim(&hp, &token_b, &isi).await.status, 201);
    assert_eq!(ubah(json!({ "petugas_id": a })).await.status, 409);
    let r = ubah(json!({ "tenggat": chrono::Utc::now() + chrono::Duration::days(2) })).await;
    assert_eq!(r.status, 200, "{r:?}");
}

/// From the coordinator's click to the notification waiting for the phone of the officer.
#[tokio::test]
async fn t7_a_new_task_queues_a_notification_for_the_phone_of_its_officer() {
    let Some(pool) = pool().await else { return };
    let (_, k) = koordinator(&pool, "1171").await;
    let ((a, _), (b, _), t) = (
        petugas_di(&pool, "1171").await,
        petugas_di(&pool, "1171").await,
        tempat(&pool).await,
    );
    for id in [a, b] {
        let sesi = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO refresh_tokens (user_id, token_hash, family_id, expires_at, klien)
             VALUES ($1, $2::text, $2, NOW() + interval '30 days', 'MOBILE')",
        )
        .bind(id)
        .bind(sesi)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO perangkat_push (pengguna_id, sesi_id, perangkat_id, platform, token)
             VALUES ($1, $2, gen_random_uuid(), 'android', 'uji:' || $1::text)",
        )
        .bind(id)
        .bind(sesi)
        .execute(&pool)
        .await
        .unwrap();
    }
    let r = tulis(&web(&pool), Method::POST, TUGAS, &k, isi_tugas(&t, &[a])).await;
    assert_eq!(r.status, 201, "{r:?}");
    let id: i64 = sqlx::query_scalar("SELECT id FROM tugas_lapangan WHERE petugas_id = $1")
        .bind(a)
        .fetch_one(&pool)
        .await
        .unwrap();
    let ops = postgres_primary::PgWorkerOps::new(pool.clone());
    while ops
        .run_outbox_relay_once(7_401, 200)
        .await
        .unwrap()
        .is_some_and(|r| r.picked > 0)
    {}
    let antre: Vec<(String, String, Vec<String>, String)> = sqlx::query_as(
        "SELECT p.token, n.jenis, n.rujukan, n.status FROM notifikasi_perangkat n
           JOIN perangkat_push p ON p.id = n.perangkat_push_id WHERE p.pengguna_id = ANY($1)",
    )
    .bind([a, b].as_slice())
    .fetch_all(&pool)
    .await
    .unwrap();
    let harap = (
        format!("uji:{a}"),
        "TUGAS_BARU".into(),
        vec![id.to_string()],
        "MENUNGGU".into(),
    );
    assert_eq!(antre, [harap]);
}

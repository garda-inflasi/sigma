#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! Signed-in devices, sign-in history and activity. Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/akun.rs"]
mod bantu;

use axum::Router;
use axum::http::{Method, StatusCode};
use postgres_primary::PgAuthOps;
use postgres_primary::sesi_ops::Asal;
use serde_json::{Value, json};
use uuid::Uuid;

use bantu::{SANDI, akun, kirim, kode, masuk, mobile, pool, post, refresh, ubah, web};

const SESI: &str = "/v1/auth/sessions";
const RIWAYAT: &str = "/v1/auth/me/riwayat-sesi";
const AKTIVITAS: &str = "/v1/auth/me/aktivitas";

async fn ambil(app: &Router, path: &str, token: &str) -> Value {
    let (status, isi) = kirim(app, Method::GET, path, Some(token), Vec::new()).await;
    assert_eq!(status, StatusCode::OK, "{path}: {isi}");
    isi
}

async fn cabut(app: &Router, id: &Value, token: &str) -> (StatusCode, String) {
    let path = format!("{SESI}/{}", id.as_str().unwrap());
    let (status, isi) = kirim(app, Method::DELETE, &path, Some(token), Vec::new()).await;
    (status, kode(&isi).to_owned())
}

/// All pages of a history, `n` rows at a time.
async fn semua(app: &Router, path: &str, token: &str, n: usize) -> Vec<Value> {
    let (mut hasil, mut cursor) = (Vec::new(), String::new());
    loop {
        let isi = ambil(app, &format!("{path}?limit={n}{cursor}"), token).await;
        let baris = isi["data"].as_array().unwrap();
        assert!(baris.len() <= n);
        hasil.extend(baris.iter().cloned());
        let Some(c) = isi["next_cursor"].as_str() else {
            return hasil;
        };
        cursor = format!("&cursor={c}");
    }
}

fn jenis(baris: &[Value]) -> Vec<&str> {
    baris.iter().filter_map(|b| b["jenis"].as_str()).collect()
}

#[tokio::test]
async fn phones_and_browsers_are_in_one_list_and_can_be_signed_out_pg() {
    let Some(pool) = pool().await else { return };
    let (app, web) = (mobile(&pool, None), web(&pool));
    let (uid, email) = akun(&pool).await;
    let (akses_web, segar_web) = masuk(&web, &email).await;
    let isi = json!({ "email": email, "password": SANDI, "device": "Galaxy A54" });
    let (_, isi) = post(&app, "/v1/auth/login", isi).await;
    let (akses_lain, segar_lain) = (
        isi["data"]["access_token"].as_str().unwrap().to_owned(),
        isi["data"]["refresh_token"].as_str().unwrap().to_owned(),
    );
    let (akses, segar) = masuk(&app, &email).await;
    ubah(
        &pool,
        "UPDATE refresh_tokens SET ip = '36.80.12.34' WHERE user_id = $1",
        uid,
    )
    .await;

    let isi = ambil(&app, SESI, &akses).await;
    assert!(!isi.to_string().contains("36.80.12.34"), "{isi}");
    let daftar = isi["data"].as_array().unwrap();
    assert_eq!(daftar.len(), 3);
    let cari = |f: &dyn Fn(&Value) -> bool| daftar.iter().find(|s| f(s)).unwrap().clone();
    let ini = cari(&|s| s["saat_ini"] == true);
    let lain = cari(&|s| s["perangkat"] == "Galaxy A54");
    let peramban = cari(&|s| s["klien"] == "WEB");
    assert_eq!(daftar.iter().filter(|s| s["saat_ini"] == true).count(), 1);
    for s in [&ini, &lain] {
        assert_eq!(
            (&s["os"], &s["browser_app"]),
            (&json!("Android"), &json!("Garda Lapangan"))
        );
        assert_eq!(
            (&s["versi_app"], &s["ip_mask"]),
            (&json!("1.0.0"), &json!("36.80.x.x"))
        );
        // No GeoIP file here.
        assert_eq!((&s["kota"], &s["lokasi_baru"]), (&Value::Null, &json!(false)));
    }

    // The session of somebody else does not exist, and one's own is left through `logout`.
    let (_, email_asing) = akun(&pool).await;
    let (akses_asing, _) = masuk(&app, &email_asing).await;
    assert_eq!(
        cabut(&app, &lain["id"], &akses_asing).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, k) = cabut(&app, &ini["id"], &akses).await;
    assert_eq!(
        (status, k.as_str()),
        (StatusCode::CONFLICT, "SESI_SEDANG_DIPAKAI")
    );
    assert_eq!(
        cabut(&app, &json!("bukan-uuid"), &akses).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        kirim(&app, Method::GET, SESI, Some(&akses_lain), Vec::new())
            .await
            .0,
        StatusCode::OK
    );

    assert_eq!(cabut(&app, &lain["id"], &akses).await.0, StatusCode::NO_CONTENT);
    assert_eq!(cabut(&app, &lain["id"], &akses).await.0, StatusCode::NOT_FOUND);
    let (status, _) = kirim(&app, Method::GET, SESI, Some(&akses_lain), Vec::new()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(refresh(&app, &segar_lain).await.0, StatusCode::UNAUTHORIZED);

    let badan = Vec::new();
    let (status, isi) = kirim(
        &app,
        Method::POST,
        "/v1/auth/sessions/revoke-others",
        Some(&akses),
        badan,
    )
    .await;
    assert_eq!((status, &isi["data"]["dicabut"]), (StatusCode::OK, &json!(1)));
    assert_eq!(
        kirim(&web, Method::GET, SESI, Some(&akses_web), Vec::new())
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let badan = json!({ "refresh_token": segar_web });
    assert_eq!(
        post(&web, "/v1/auth/refresh", badan).await.0,
        StatusCode::UNAUTHORIZED
    );
    let sisa = ambil(&app, SESI, &akses).await;
    assert_eq!(sisa["data"].as_array().unwrap().len(), 1);
    assert_eq!(sisa["data"][0]["id"], ini["id"]);
    assert_eq!(refresh(&app, &segar).await.0, StatusCode::OK);
    assert_ne!(peramban["id"], ini["id"]);
}

#[tokio::test]
async fn a_city_is_new_until_it_was_signed_in_from_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let (akses, _) = masuk(&app, &email).await;
    let baru = async || ambil(&app, SESI, &akses).await["data"][0]["lokasi_baru"].clone();
    assert_eq!(baru().await, false, "no city");
    ubah(
        &pool,
        "UPDATE refresh_tokens SET kota = 'Langsa' WHERE user_id = $1",
        uid,
    )
    .await;
    assert_eq!(baru().await, true);
    for (kota, harapan) in [("Sabang", true), ("Langsa", false)] {
        sqlx::query(
            "INSERT INTO audit_log (waktu, aktor_id, aksi, entitas, entitas_id, hasil, metadata)
             VALUES (NOW() - INTERVAL '1 hour', $1, 'LOGIN', 'pengguna', $1::text, 'BERHASIL',
                     jsonb_build_object('sesi', jsonb_build_object('kota', $2::text)))",
        )
        .bind(uid)
        .bind(kota)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(baru().await, harapan, "{kota}");
    }
}

#[tokio::test]
async fn the_sign_in_history_misses_and_repeats_nothing_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let (uid, email) = akun(&pool).await;
    let gagal = async |email: &str| {
        let isi = json!({ "email": email, "password": "Salah#2026xx" });
        assert_eq!(
            post(&app, "/v1/auth/login", isi).await.0,
            StatusCode::UNAUTHORIZED
        );
    };
    gagal(&email).await;
    gagal(&format!("tak-ada-{uid}@gardainflasi.local")).await;
    gagal(&email).await;
    let isi = json!({ "email": email, "password": SANDI, "device": "Galaxy A54" });
    let (_, isi) = post(&app, "/v1/auth/login", isi).await;
    let lama = isi["data"]["refresh_token"].as_str().unwrap().to_owned();
    let (akses, segar) = masuk(&app, &email).await;
    let (_, isi) = refresh(&app, &segar).await;
    refresh(&app, isi["data"]["refresh_token"].as_str().unwrap()).await;
    let badan = json!({ "refresh_token": lama }).to_string().into_bytes();
    kirim(&app, Method::POST, "/v1/auth/logout", None, badan).await;

    let penuh = semua(&app, RIWAYAT, &akses, 100).await;
    let mut urut = jenis(&penuh);
    urut.sort_unstable();
    assert_eq!(
        urut,
        ["GAGAL", "GAGAL", "KELUAR", "MASUK", "MASUK", "REFRESH"],
        "{penuh:?}"
    );
    let waktu: Vec<_> = penuh.iter().map(|b| b["waktu"].as_str().unwrap()).collect();
    assert!(waktu.is_sorted_by(|a, b| a >= b), "{waktu:?}");
    let keluar = penuh.iter().find(|b| b["jenis"] == "KELUAR").unwrap();
    assert_eq!(
        keluar["perangkat"], "Galaxy A54",
        "of the session, not of the request"
    );
    let masuk = penuh.iter().find(|b| b["jenis"] == "MASUK").unwrap();
    assert_eq!(
        (&masuk["metode"], &masuk["perangkat"]),
        (&json!("SANDI"), &json!("Perangkat Android"))
    );
    assert!(penuh.iter().all(|b| b["kota"].is_null() && b.get("ip").is_none()));

    // Events of the same moment, over every page size.
    ubah(&pool, "INSERT INTO login_attempts (user_id, success, attempted_at) SELECT $1, FALSE, t FROM (SELECT date_trunc('second', NOW()) - INTERVAL '1 minute' AS t) s, generate_series(1, 12)", uid).await;
    let penuh = semua(&app, RIWAYAT, &akses, 100).await;
    assert_eq!(penuh.len(), 18);
    for n in [1, 5, 7] {
        assert_eq!(semua(&app, RIWAYAT, &akses, n).await, penuh, "{n}");
    }
    for salah in ["limit=0", "limit=101", "cursor=entah"] {
        let path = format!("{RIWAYAT}?{salah}");
        let (status, isi) = kirim(&app, Method::GET, &path, Some(&akses), Vec::new()).await;
        assert_eq!(
            (status, kode(&isi)),
            (StatusCode::BAD_REQUEST, "VALIDASI_GAGAL"),
            "{salah}"
        );
    }
}

#[tokio::test]
async fn activity_is_told_in_sentences_and_only_of_this_account_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool, None);
    let ((uid, email), (asing, _)) = (akun(&pool).await, akun(&pool).await);
    let (akses, _) = masuk(&app, &email).await;
    let badan = json!({ "nama": "Nama Lain" }).to_string().into_bytes();
    kirim(&app, Method::PATCH, "/v1/auth/me", Some(&akses), badan).await;
    let ops = PgAuthOps::new(pool.clone());
    let asal = Asal::new(Some("36.80.12.34"), None);
    for (sasaran, aksi) in [
        (uid, "UNLOCK_USER"),
        (uid, "AKSI_TAK_DIKENAL"),
        (asing, "UNLOCK_USER"),
    ] {
        let kecuali: Option<Uuid> = Some(Uuid::nil());
        // Only the audit row matters: the caller keeps their session.
        let sesi: Uuid = sqlx::query_scalar("SELECT family_id FROM refresh_tokens WHERE user_id = $1")
            .bind(uid)
            .fetch_one(&pool)
            .await
            .unwrap();
        let kecuali = if sasaran == uid { Some(sesi) } else { kecuali };
        ops.revoke_sessions_audited(sasaran, kecuali, (asing, aksi), &asal)
            .await
            .unwrap();
    }
    let isi = semua(&app, AKTIVITAS, &akses, 2).await;
    let ringkas: Vec<_> = isi.iter().map(|b| b["ringkasan"].as_str().unwrap()).collect();
    assert_eq!(
        ringkas,
        [
            "Perubahan lain pada akun Anda oleh admin",
            "Kunci akun Anda dibuka oleh admin",
            "Memperbarui profil",
            "Masuk ke akun"
        ]
    );
    assert!(!format!("{isi:?}").contains("36.80"));
}

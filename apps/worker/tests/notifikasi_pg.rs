//! Delivery of queued notifications against PostgreSQL and a push service on this machine.

use axum::Router;
use axum::extract::Path;
use axum::http::StatusCode;
use axum::routing::post;
use email_adapter::{EmailAdapter, EmailConfig};
use kernel::SecretString;
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::json;
use uuid::Uuid;
use webpush::{VapidConfig, WebPushAdapter, generate_vapid_keypair};
use worker::notifikasi::kirim_dengan;

#[tokio::test]
async fn push_is_sent_once_and_dead_subscriptions_are_removed() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let ops = PgOps0510::new(pool.clone());

    // The path of the endpoint is the status the push service answers with.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let alamat = listener.local_addr().unwrap();
    let jawab = |Path((status, _)): Path<(u16, String)>| async move { StatusCode::from_u16(status).unwrap() };
    tokio::spawn(async move { axum::serve(listener, Router::new().route("/{status}/{id}", post(jawab))).await.unwrap() });

    let (public_key, private_key) = generate_vapid_keypair().unwrap();
    let vapid = VapidConfig { public_key, private_key: SecretString::new(private_key), subject: "mailto:uji@example.id".into() };
    let push = WebPushAdapter::new(Some(vapid)).with_insecure_loopback_for_tests();
    let email = EmailAdapter::new(EmailConfig { smtp_host: None, ..EmailConfig::from_env() });

    let alert: i64 = sqlx::query_scalar(
        "INSERT INTO ews_alert (severity, jenis, judul, pesan, nilai, satuan_nilai, skor_dampak, sumber, status, penutupan)
         VALUES ('SIAGA', 'ANOMALI_DATA', 'Uji kirim', 'uji', 1, '%', 60, 'Uji', 'SELESAI', 'SELESAI') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let pengguna: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM pengguna ORDER BY dibuat_pada LIMIT 3").fetch_all(&pool).await.unwrap();
    let kunci = generate_vapid_keypair().unwrap().0;
    let auth = "AAAAAAAAAAAAAAAAAAAAAA";
    let unik = Uuid::new_v4();
    let ep = |status: u16, n: u8| format!("http://{alamat}/{status}/{unik}-{n}");
    // User 0 has a working and an expired device, user 1 only one the service refuses for now, user 2 none.
    for (u, endpoint) in [(pengguna[0], ep(201, 0)), (pengguna[0], ep(410, 1)), (pengguna[1], ep(503, 2))] {
        ops.upsert_push_subscription(u, &endpoint, &kunci, auth).await.unwrap();
    }
    for (u, kanal) in [(0, "PUSH"), (1, "PUSH"), (2, "PUSH"), (0, "EMAIL")] {
        sqlx::query(
            "INSERT INTO ews_notifikasi (alert_id, pengguna_id, kanal, tujuan, jadwal_berikut)
             VALUES ($1, $2, $3, 'uji@example.id', '2000-01-01')",
        )
        .bind(alert)
        .bind(pengguna[u])
        .bind(kanal)
        .execute(&pool)
        .await
        .unwrap();
    }

    kirim_dengan(&ops, &push, &email).await.unwrap();
    let kedua = kirim_dengan(&ops, &push, &email).await.unwrap();
    assert_eq!(kedua, json!({ "terkirim": 0, "dicatat": 0, "diulang": 0, "gagal": 0 }), "nothing is due twice");

    let hasil: Vec<(Uuid, String, String, i32, Option<String>)> = sqlx::query_as(
        "SELECT pengguna_id, kanal, status, percobaan, galat FROM ews_notifikasi WHERE alert_id = $1",
    )
    .bind(alert)
    .fetch_all(&pool)
    .await
    .unwrap();
    let status = |u: usize, kanal: &str| {
        let (_, _, s, n, _) = hasil.iter().find(|r| r.0 == pengguna[u] && r.1 == kanal).unwrap();
        (s.clone(), *n)
    };
    assert_eq!(status(0, "PUSH"), ("TERKIRIM".into(), 1));
    assert_eq!(status(1, "PUSH"), ("MENUNGGU".into(), 1), "retried later");
    assert_eq!(status(2, "PUSH"), ("DICATAT".into(), 1), "no device");
    assert_eq!(status(0, "EMAIL"), ("DICATAT".into(), 1), "SMTP is not configured");

    let sisa: Vec<String> = sqlx::query_scalar("SELECT endpoint FROM langganan_push WHERE endpoint LIKE '%' || $1 || '%' ORDER BY 1")
        .bind(unik.to_string())
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(sisa, [ep(201, 0), ep(503, 2)], "410 removes the subscription, 503 keeps it");

    sqlx::query("DELETE FROM ews_alert WHERE id = $1").bind(alert).execute(&pool).await.unwrap();
    sqlx::query("DELETE FROM langganan_push WHERE endpoint LIKE '%' || $1 || '%'").bind(unik.to_string()).execute(&pool).await.unwrap();
}

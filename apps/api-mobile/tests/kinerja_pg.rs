#![allow(clippy::expect_used, clippy::unwrap_used, deprecated)]
//! `/v1/lapangan/kinerja`: acceptance criteria N1 to N4 of task 13. Needs `TEST_DATABASE_URL`; skipped without it.

#[path = "bantu/lapangan.rs"]
#[allow(dead_code)]
mod bantu;

use bantu::*;
use postgres_primary::sesi_ops::Klien;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PATH: &str = "/v1/lapangan/kinerja";

async fn entri(
    pool: &PgPool,
    petugas: Uuid,
    (pasar, komoditas): &(String, String),
    status: &str,
    waktu: &str,
) {
    sqlx::query(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, status, petugas_id, dicatat_pada, alasan_penolakan)
         VALUES ($1, $2, 'KONSUMEN', 1000, 'kg', $3::status_entri, $4, $5::timestamptz, 'uji')",
    )
    .bind(komoditas)
    .bind(pasar)
    .bind(status)
    .bind(petugas)
    .bind(waktu)
    .execute(pool)
    .await
    .unwrap();
}

async fn tugas(
    pool: &PgPool,
    petugas: Uuid,
    pasar: &str,
    tenggat: &str,
    selesai: Option<&str>,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO tugas_lapangan (judul, pasar_id, petugas_id, komoditas, tipe, tenggat, target, status, selesai_pada)
         VALUES ('Uji', $1, $2, '{}', 'KONSUMEN', $3::timestamptz, 1, $5::status_tugas, $4::timestamptz)",
    )
    .bind(pasar)
    .bind(petugas)
    .bind(tenggat)
    .bind(selesai)
    .bind(status)
    .execute(pool)
    .await
    .unwrap();
}

fn angka(isi: &Value) -> [&Value; 4] {
    [
        "entri_terkirim",
        "persen_tugas_selesai",
        "persen_tepat_waktu",
        "persen_lolos_validasi",
    ]
    .map(|k| &isi["data"][k])
}

#[tokio::test]
async fn a_month_counts_in_wib_and_only_what_was_decided_pg() {
    let Some(pool) = pool().await else { return };
    let app = mobile(&pool);
    let (petugas, token) = petugas(&pool).await;
    let tempat = tempat(&pool).await;
    // 00.30 WIB on 1 November, and the last minute of the month.
    for (status, waktu) in [
        ("DIVALIDASI", "2026-10-31T17:30:00Z"),
        ("DIPUBLIKASI", "2026-11-30T16:59:00Z"),
        ("DITOLAK", "2026-11-10T03:00:00Z"),
        ("KONFLIK", "2026-11-11T03:00:00Z"),
        ("DIAJUKAN", "2026-11-12T03:00:00Z"),
        ("DITOLAK", "2026-10-31T16:59:00Z"),
        ("DITOLAK", "2026-11-30T17:00:00Z"),
    ] {
        entri(&pool, petugas, &tempat, status, waktu).await;
    }
    for (tenggat, selesai, status) in [
        ("2026-11-05T10:00:00Z", Some("2026-11-05T10:00:00Z"), "SELESAI"),
        ("2026-11-06T10:00:00Z", Some("2026-11-06T10:00:01Z"), "SELESAI"),
        ("2026-11-07T10:00:00Z", None, "SELESAI"),
        ("2026-11-08T10:00:00Z", None, "BELUM"),
        ("2026-12-01T10:00:00Z", None, "BELUM"),
    ] {
        tugas(&pool, petugas, &tempat.0, tenggat, selesai, status).await;
    }
    let isi = ambil(&app, &token, &format!("{PATH}?periode=2026-11")).await;
    assert_eq!(isi.status, 200, "{}", isi.isi);
    assert_eq!(isi.isi["data"]["periode"], "2026-11");
    assert_eq!(
        angka(&isi.isi),
        [&json!(5), &json!(75.0), &json!(66.7), &json!(66.7)]
    );
    let oktober = ambil(&app, &token, &format!("{PATH}?periode=2026-10")).await;
    assert_eq!(
        angka(&oktober.isi),
        [&json!(1), &Value::Null, &Value::Null, &json!(0.0)]
    );

    // The formulas shared with the team list of the web give the same numbers over the same rows.
    let (tepat, tolak): (f64, f64) = sqlx::query_as(
        "SELECT ketepatan_tenggat_pct, rasio_penolakan_pct FROM kinerja_petugas WHERE petugas_id = $1",
    )
    .bind(petugas)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!((tepat - 66.7).abs() < 0.05, "{tepat}");
    assert!(
        (tolak - 60.0).abs() < 0.05,
        "3 of 5 decided over all time: {tolak}"
    );
}

#[tokio::test]
async fn everybody_sees_their_own_numbers_and_the_web_keeps_its_list_pg() {
    let Some(pool) = pool().await else { return };
    let (app, web) = (mobile(&pool), web(&pool));
    let (petugas, _) = petugas(&pool).await;
    let tempat = tempat(&pool).await;
    let kini = chrono::Utc::now().to_rfc3339();
    entri(&pool, petugas, &tempat, "DIAJUKAN", &kini).await;
    let koordinator = petugas_baru(&pool).await.0;
    sqlx::query("UPDATE pengguna SET peran = 'OPS_KOORDINATOR', kabupaten_kode = '1171' WHERE id = $1")
        .bind(koordinator)
        .execute(&pool)
        .await
        .unwrap();
    let izin: &[&str] = &["tugas.kelola", "dashboard.operasional"];
    let sebagai = |klien| token(klien, koordinator, "OPS_KOORDINATOR", izin);
    let sendiri = ambil(&app, &sebagai(Klien::Mobile), PATH).await;
    assert_eq!(
        angka(&sendiri.isi),
        [&json!(0), &Value::Null, &Value::Null, &Value::Null]
    );
    let bulan = (chrono::Utc::now() + chrono::Duration::hours(7))
        .format("%Y-%m")
        .to_string();
    assert_eq!(sendiri.isi["data"]["periode"], bulan);
    let tim = ambil(&web, &sebagai(Klien::Web), PATH).await;
    assert_eq!(tim.status, 200, "{}", tim.isi);
    let baris = tim.isi["data"].as_array().unwrap();
    assert!(
        baris
            .iter()
            .any(|b| b["petugas_id"] == json!(koordinator) && b["total_entri"] == 0)
    );

    for salah in ["2999-01", "2026-13", "Desember", "2026-1"] {
        let isi = ambil(&app, &sebagai(Klien::Mobile), &format!("{PATH}?periode={salah}")).await;
        assert_eq!((isi.status, isi.kode()), (400, "VALIDASI_GAGAL"), "{salah}");
    }
    let tanpa = token(Klien::Mobile, koordinator, "OPS_KOORDINATOR", &["harga.input"]);
    assert_eq!(ambil(&app, &tanpa, PATH).await.status, 403);
    assert_eq!(
        minta(&app, axum::http::Method::GET, PATH, None, &[], None)
            .await
            .status,
        401
    );
}

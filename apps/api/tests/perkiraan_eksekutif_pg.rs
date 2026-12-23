//! Published figures of the executive balance tab against PostgreSQL. Needs `TEST_DATABASE_URL` with the migrations and
//! reference seeds. Uses a region code of its own and removes its rows.

use postgres_primary::{PgConfig, connect_pool, perkiraan_ops};

const PROV: &str = "97";
const KONSUMSI: &str = "konsumsi_pengeluaran_komoditi_aceh_2018_2025:beras_beras_lokal_kualitas_unggul_impor_konsumsi_perkotaan_perdesaan";

async fn bersihkan(pool: &sqlx::PgPool) {
    for sql in [
        "DELETE FROM indikator_makro WHERE wilayah_kode = $1",
        "DELETE FROM penduduk_wilayah WHERE wilayah_kode = $1",
        "DELETE FROM dim_wilayah WHERE kode_bps = $1",
    ] {
        sqlx::query(sql).bind(PROV).execute(pool).await.expect("bersihkan");
    }
}

#[tokio::test]
async fn beras_dan_apbd_dari_angka_terbit() {
    let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(&url)).await.expect("koneksi");
    bersihkan(&pool).await;
    sqlx::query("INSERT INTO dim_wilayah (kode_bps, nama_resmi, tingkat) SELECT $1, 'Provinsi Uji', tingkat FROM dim_wilayah WHERE kode_bps = '11'")
        .bind(PROV)
        .execute(&pool)
        .await
        .expect("wilayah");
    sqlx::query("INSERT INTO penduduk_wilayah (wilayah_kode, tahun, jumlah, sumber) VALUES ($1, 2020, 1000000, 'UJI')")
        .bind(PROV)
        .execute(&pool)
        .await
        .expect("penduduk");
    for (kunci, periode, nilai) in [
        ("produksi_padi", "2025-01-01", 100_000.0),
        ("produksi_padi", "2026-01-01", 200_000.0),
        // Consumption stops at 2025, so 2025 is the latest comparable year.
        (KONSUMSI, "2025-01-01", 1.5),
        ("apbd_ruang_fiskal", "2026-07-01", 60.0),
        ("apbd_serapan_belanja", "2026-05-01", 20.0),
        ("apbd_serapan_belanja", "2026-06-01", 37.0),
        ("apbd_serapan_belanja", "2026-07-01", 37.0),
    ] {
        sqlx::query(
            "INSERT INTO indikator_makro (sumber, dataset, kunci, indikator, wilayah_kode, periode, frekuensi, nilai, satuan, run_id)
             VALUES ('BPS', 'uji_perkiraan', $1, $1, $2, $3::date, 'TAHUNAN', $4, 'uji', 'uji')",
        )
        .bind(kunci)
        .bind(PROV)
        .bind(periode)
        .bind(nilai)
        .execute(&pool)
        .await
        .expect("indikator");
    }

    let beras = perkiraan_ops::beras(&pool, PROV).await.expect("kueri beras").expect("ada beras");
    let apbd = perkiraan_ops::apbd(&pool, PROV).await.expect("kueri apbd").expect("ada apbd");
    let kosong = perkiraan_ops::beras(&pool, "96").await.expect("kueri kosong");
    bersihkan(&pool).await;

    assert_eq!((beras.tahun, beras.penduduk), (2025, 1_000_000));
    assert_eq!((apbd.tahun, apbd.ruang_fiskal_pct, apbd.serapan_belanja_pct), (2026, Some(60.0), Some(37.0)));
    assert_eq!(apbd.serapan_sejak.as_deref(), Some("2026-06-01"));
    assert!(kosong.is_none());
}

//! The exogenous context loader against the real schema. Skipped unless `TEST_DATABASE_URL` is set.

use ml_data::region_context::load_region_context;
use sqlx::PgPool;

#[tokio::test]
async fn region_context_reads_every_source_without_warnings_pg() {
    let Ok(dsn) = std::env::var("TEST_DATABASE_URL") else {
        eprintln!("lewati: TEST_DATABASE_URL belum diset");
        return;
    };
    let pool = PgPool::connect(&dsn).await.unwrap();
    let clear = async || {
        sqlx::query("DELETE FROM gangguan_jalan WHERE kode LIKE 'UJI-B-%'")
            .execute(&pool)
            .await
            .unwrap();
    };
    clear().await;
    sqlx::query(
        "INSERT INTO gangguan_jalan (kode, judul, jenis, tingkat, kabupaten_kode, lat, lng, aktif) VALUES \
         ('UJI-B-1', 'Longsor uji', 'LONGSOR', 'TUTUP_TOTAL', '1106', 4.6, 96.8, true), \
         ('UJI-B-2', 'Banjir uji', 'BANJIR', 'TERHAMBAT', '1171', 5.5, 95.3, false)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let today = (chrono::Utc::now() + chrono::TimeDelta::hours(7)).date_naive();
    // One official and one seed balance of the same series: only the official one may reach a cycle.
    let kom: String = sqlx::query_scalar("SELECT kode FROM komoditas ORDER BY kode LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (resmi, demo) = (
        chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        chrono::NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(),
    );
    for (periode, sumber) in [(resmi, "BAPANAS"), (demo, "DEMO")] {
        sqlx::query(
            "INSERT INTO neraca_wilayah (komoditas_kode, kabupaten_kode, periode, surplus_defisit_ton, delta_harga_pct, sumber)
             VALUES ($1, '1106', $2, -42, 3, $3)
             ON CONFLICT (komoditas_kode, kabupaten_kode, periode) DO UPDATE SET sumber = EXCLUDED.sumber",
        )
        .bind(&kom)
        .bind(periode)
        .bind(sumber)
        .execute(&pool)
        .await
        .unwrap();
    }
    let ctx = load_region_context(&pool, today, 400).await;
    assert!(
        ctx.balances.iter().all(|b| b.sumber != "DEMO"),
        "neraca DEMO terbaca siklus ML"
    );
    let seri: Vec<_> = ctx
        .balances
        .iter()
        .filter(|b| b.komoditas_kode == kom && b.kabupaten_kode == "1106")
        .map(|b| b.periode)
        .collect();
    assert!(seri.contains(&resmi) && !seri.contains(&demo), "{seri:?}");
    assert!(ctx.warnings.is_empty(), "{:?}", ctx.warnings);
    eprintln!(
        "tepi={} gangguan={} neraca={} cold_storage={}",
        ctx.edges.len(),
        ctx.disruptions.len(),
        ctx.balances.len(),
        ctx.cold_stock.len()
    );
    assert!(ctx.edges.iter().all(|e| e.jam_tempuh > 0.0 && e.asal != e.tujuan));
    let open = ctx.disruptions.iter().find(|d| d.kode == "UJI-B-1").unwrap();
    assert!(open.aktif && open.selesai.is_none() && open.active_on(today));
    let closed = ctx.disruptions.iter().find(|d| d.kode == "UJI-B-2").unwrap();
    assert_eq!(closed.tingkat.as_str(), "TERHAMBAT");
    assert!(closed.selesai.is_some() && !closed.active_on(today + chrono::TimeDelta::days(1)));
    clear().await;
    assert!(
        ctx.balances
            .iter()
            .all(|b| b.periode <= today && b.surplus_defisit_ton.is_finite())
    );
}

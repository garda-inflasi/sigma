//! KPI calculation against PostgreSQL. A binary of its own: other tests change the data the indicators count.

use postgres_primary::{PgConfig, PgG1Repo, PgWorkerOps, connect_pool};
use serde_json::{Value, json};
use testkit::InfraConfig;

#[tokio::test]
async fn every_indicator_with_a_query_is_computed_and_only_changes_are_stored() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let worker = PgWorkerOps::new(pool.clone());
    // Values of official data start with their history; an official indicator still without any value looks for it again.
    worker.run_kpi_hitung(98_765_001, 3).await.unwrap().expect("lock is free");
    let hitung = async || worker.run_kpi_hitung(98_765_001, 3).await.unwrap().expect("lock is free");
    let pertama = hitung().await;
    let punya_kueri: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM kpi_definisi WHERE sumber_query IS NOT NULL").fetch_one(&pool).await.unwrap();
    let jumlah = |h: &Value| ["baru", "direvisi", "tetap", "tanpa_dasar"].iter().map(|k| h[k].as_i64().unwrap()).sum::<i64>();
    let tanpa_riwayat: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM kpi_definisi d WHERE sumber_query LIKE 'resmi\\_%'
            AND NOT EXISTS (SELECT 1 FROM kpi_nilai n WHERE n.kpi_kode = d.kode)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(jumlah(&pertama), punya_kueri * 3 + tanpa_riwayat * (36 - 3), "{pertama}");
    let kedua = hitung().await;
    assert_eq!((&kedua["baru"], &kedua["direvisi"]), (&json!(0), &json!(0)), "{kedua}");

    // A stored value whose data is gone is withdrawn: after the runs above, an indicator without values has no data.
    let dititipi = sqlx::query(
        "INSERT INTO kpi_nilai (kpi_kode, periode, versi, nilai)
         SELECT kode, date_trunc('month', now() AT TIME ZONE 'Asia/Jakarta')::date, 1, 0 FROM kpi_definisi d
          WHERE sumber_query IS NOT NULL AND NOT EXISTS (SELECT 1 FROM kpi_nilai n WHERE n.kpi_kode = d.kode) LIMIT 1",
    )
    .execute(&pool)
    .await
    .unwrap()
    .rows_affected();
    let ketiga = hitung().await;
    assert_eq!(ketiga["dicabut"], json!(dititipi), "{ketiga}");
    assert_eq!(hitung().await["dicabut"], json!(0));

    let resmi: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM kpi_definisi WHERE sumber_query LIKE 'resmi\\_%'")
        .fetch_one(&pool).await.unwrap();
    assert_eq!(resmi, 4);

    let repo = PgG1Repo::new(pool.clone());
    for k in repo.list_kpi(None).await.unwrap() {
        let harap = match (&k.nilai, &k.target) {
            (None, _) => &["MENUNGGU_DATA"][..],
            (_, None) => &["TANPA_TARGET"],
            _ => &["TERCAPAI", "WASPADA", "TIDAK_TERCAPAI"],
        };
        assert!(harap.contains(&k.status.as_str()), "{}: {}", k.kode, k.status);
    }
    let (kpi, riwayat) = repo.kpi_riwayat("DATA-KELENGKAPAN-HARIAN", None, 36).await.unwrap().expect("known indicator");
    assert_eq!(kpi.kode, "DATA-KELENGKAPAN-HARIAN");
    assert!(riwayat.windows(2).all(|w| w[0].periode < w[1].periode), "oldest first: {riwayat:?}");
    assert!(repo.kpi_riwayat("TIDAK-ADA", None, 36).await.unwrap().is_none());
}

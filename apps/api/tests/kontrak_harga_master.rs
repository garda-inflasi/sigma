//! Contract of `/v1/harga*` and `/v1/master/*` against the web types: the summary and the table count the same
//! rows, filters reach SQL, and every field the web reads is present.

use postgres_primary::{
    CakupanPeran, HargaFilter, PedagangFilter, PgConfig, PgOps0510, PgSecondaryOps, connect_pool,
};
use master::langsung::EntitasLangsung;
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use uuid::Uuid;

const SEMUA: CakupanPeran = CakupanPeran { semua: true, kabupaten_kode: None, pemilik_id: None };

/// Fields of `EntriHargaResponse` (`apps/web/src/lib/api/harga.ts`).
const FIELD_ENTRI: &[&str] = &[
    "id", "kode", "komoditas_kode", "komoditas_nama", "pasar_id", "pasar_nama", "kabupaten_kode", "wilayah", "tipe",
    "harga", "satuan", "kualitas", "petugas_id", "petugas_nama", "dicatat_pada", "status", "deviasi_pct",
    "skor_anomali", "ada_foto", "dalam_geofence", "alasan_penolakan",
];

async fn pool() -> Option<PgPool> {
    let pool = match InfraConfig::from_env().postgres_url {
        Some(url) => connect_pool(&PgConfig::new(url)).await.ok(),
        None => None,
    };
    if pool.is_none() {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
    }
    pool
}

#[track_caller]
fn punya(baris: &Value, field: &[&str]) {
    for f in field {
        assert!(baris.get(f).is_some(), "field {f} is missing in {baris}");
    }
}

#[tokio::test]
async fn summary_and_table_count_the_same_rows() {
    let Some(pool) = pool().await else { return };
    let ops = PgOps0510::new(pool.clone());
    let kabupaten: Option<String> = sqlx::query_scalar(
        "SELECT p.kabupaten_kode FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id GROUP BY 1 ORDER BY COUNT(*) DESC LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    let Some(kabupaten) = kabupaten else {
        eprintln!("SKIP: no price entries in this database");
        return;
    };
    let koordinator = CakupanPeran { semua: false, kabupaten_kode: Some(kabupaten.clone()), pemilik_id: None };
    for cakupan in [SEMUA, koordinator, CakupanPeran::closed()] {
        let ringkasan = ops.harga_ringkasan(&cakupan, None).await.unwrap();
        let (_, total) = ops.list_harga_scoped(&cakupan, &HargaFilter::default(), 1, 0).await.unwrap();
        assert_eq!(ringkasan["total"], json!(total), "{cakupan:?}");
        for status in ["DRAF", "DIAJUKAN", "DIVALIDASI", "DIPUBLIKASI", "DITOLAK"] {
            let filter = HargaFilter { status: Some(status.into()), ..HargaFilter::default() };
            let (_, n) = ops.list_harga_scoped(&cakupan, &filter, 1, 0).await.unwrap();
            assert_eq!(ringkasan[status.to_lowercase()], json!(n), "{status} for {cakupan:?}");
        }
    }

    let filter = HargaFilter { kabupaten_kode: Some(kabupaten.clone()), urut_skor: true, ..HargaFilter::default() };
    let (rows, total) = ops.list_harga_scoped(&SEMUA, &filter, 500, 0).await.unwrap();
    assert_eq!(rows.len() as i64, total.min(500), "a page of 500 is not cut to 200");
    for r in &rows {
        punya(r, FIELD_ENTRI);
        assert_eq!(r["kabupaten_kode"], json!(kabupaten));
    }
    let skor: Vec<f64> = rows.iter().filter_map(|r| r["skor_anomali"].as_f64()).collect();
    assert!(skor.is_sorted_by(|a, b| a >= b), "urut=skor puts the highest score first");
}

#[tokio::test]
async fn trend_is_chronological_and_falls_back_to_official_prices() {
    let Some(pool) = pool().await else { return };
    let ops = PgOps0510::new(pool.clone());
    let mut tx = pool.begin().await.unwrap();
    // A pair without field entries: the official price must fill the chart.
    let pasangan: Option<(String, String)> = sqlx::query_as(
        "SELECT k.kode, kb.kode FROM komoditas k CROSS JOIN kabupaten kb
          WHERE NOT EXISTS (SELECT 1 FROM entri_harga e JOIN pasar p ON p.kode = e.pasar_id
                             WHERE e.komoditas_kode = k.kode AND p.kabupaten_kode = kb.kode)
            AND NOT EXISTS (SELECT 1 FROM harga_eksternal x WHERE x.komoditas_kode = k.kode AND x.kabupaten_kode = kb.kode)
          LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let Some((komoditas, kabupaten)) = pasangan else { return };
    assert!(ops.harga_tren(&komoditas, &kabupaten, 45, false).await.unwrap().is_empty());

    let hari = chrono::Utc::now().date_naive();
    let rows: Vec<_> = (1..=5)
        .map(|n| pg_shared::HargaEksternalRow {
            komoditas_kode: komoditas.clone(),
            kabupaten_kode: kabupaten.clone(),
            tanggal: hari - chrono::Duration::days(n),
            harga: 10_000.0 + n as f64,
        })
        .collect();
    assert_eq!(pg_shared::upsert_harga_eksternal(&pool, "SRC-BI", &rows).await.unwrap(), 5);
    let tren = ops.harga_tren(&komoditas, &kabupaten, 45, false).await.unwrap();
    sqlx::query("DELETE FROM harga_eksternal WHERE komoditas_kode = $1 AND kabupaten_kode = $2")
        .bind(&komoditas)
        .bind(&kabupaten)
        .execute(&pool)
        .await
        .unwrap();
    let harga: Vec<_> = tren.iter().map(|t| t["konsumen"].as_f64().unwrap()).collect();
    assert_eq!(harga, [10_005.0, 10_004.0, 10_003.0, 10_002.0, 10_001.0], "oldest first");
    assert!(tren.iter().all(|t| t["sumber"] == "EKSTERNAL" && t["produsen"].is_null()));
}

#[tokio::test]
async fn units_and_traders_carry_their_counts() {
    let Some(pool) = pool().await else { return };
    let sec = PgSecondaryOps::new(pool.clone());
    let satuan = sec.list_satuan(None).await.unwrap();
    let dipakai: i64 = satuan.iter().map(|s| s["jumlah_komoditas"].as_i64().expect("count")).sum();
    let komoditas: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM komoditas k JOIN satuan s ON s.kode = k.satuan").fetch_one(&pool).await.unwrap();
    assert_eq!(dipakai, komoditas);

    // A trader created from the dialog of /master/pedagang shows up with its market and no entries yet.
    let pasar: (String, String) =
        sqlx::query_as("SELECT kode, nama FROM pasar ORDER BY kode LIMIT 1").fetch_one(&pool).await.unwrap();
    let kode = format!("UJI-{}", &Uuid::new_v4().to_string()[..8]);
    let e = EntitasLangsung::cari("pedagang").unwrap();
    let isi = json!({ "kode": kode, "nama": "Pedagang Uji 50%", "pasar_id": pasar.0, "aktif": true });
    sec.direct_master_create_tx(e, &isi, None).await.unwrap();
    assert!(sec.direct_master_create_tx(e, &isi, None).await.is_err(), "same code in the same market");

    let filter = PedagangFilter { pasar_id: Some(pasar.0.clone()), aktif: Some(true), q: Some("uji 50%".into()) };
    let (rows, total) = sec.list_pedagang(&filter, 25, 0).await.unwrap();
    assert_eq!(total, 1);
    punya(&rows[0], &["id", "pasar_id", "pasar_nama", "kode", "nama", "aktif", "jumlah_entri"]);
    assert_eq!((&rows[0]["pasar_nama"], &rows[0]["jumlah_entri"]), (&json!(pasar.1), &json!(0)));

    sec.direct_master_update_tx(e, &kode, &json!({ "aktif": false }), None, None).await.unwrap();
    assert_eq!(sec.list_pedagang(&filter, 25, 0).await.unwrap().1, 0, "aktif filter");
    sec.direct_master_delete_tx(e, &kode, None).await.unwrap();
    assert!(sec.direct_master_delete_tx(e, &kode, None).await.is_err());
}

#[tokio::test]
async fn reference_details_have_the_fields_of_the_web() {
    let Some(pool) = pool().await else { return };
    let sec = PgSecondaryOps::new(pool.clone());
    let (kecamatan, total) = sec.list_kecamatan(Some("1171"), Some("BAITUR"), 25, 0).await.unwrap();
    assert!((1..9).contains(&total), "search narrows the regency's districts, got {total}");
    punya(&kecamatan[0], &["kode", "nama", "kabupaten_kode", "kabupaten_nama", "kode_dagri"]);

    let wilayah = sec.get_wilayah_detail("1171").await.unwrap().expect("Banda Aceh");
    assert!(wilayah["jumlah_kecamatan"].as_i64() > Some(0) && wilayah["jumlah_pasar"].is_i64());
    let kode: String = sqlx::query_scalar("SELECT kode FROM pasar ORDER BY kode LIMIT 1").fetch_one(&pool).await.unwrap();
    punya(&sec.get_pasar_detail(&kode).await.unwrap().unwrap(), &["kabupaten_nama", "jumlah_pedagang", "versi"]);
    assert!(sec.get_pasar_detail("TIDAK-ADA").await.unwrap().is_none());

    // An edit with a stale version must not overwrite the newer one, and one without location is refused.
    let e = EntitasLangsung::cari("pasar").unwrap();
    assert!(sec.direct_master_update_tx(e, &kode, &json!({ "aktif": true }), Some(-1), None).await.is_err());
    assert!(sec.direct_master_create_tx(e, &json!({ "kode": "UJI-X", "nama": "X", "kabupaten_kode": "1171" }), None).await.is_err());
}

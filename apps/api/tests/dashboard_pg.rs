//! Operational dashboard against PostgreSQL: refreshed views, scope of the caller, and the shapes the web reads.
//! Data is placed in 2032 and read for that day, so existing rows do not take part.

use chrono::{Duration, NaiveDate, Utc};
use dashboard::saringan::Saringan;
use postgres_primary::{CakupanPeran, PgConfig, PgOps0510, PgWorkerOps, Wilayah, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;

const KAB: &str = "1171";
const KODE: &str = "UJI-DSB";

async fn bersihkan(pool: &PgPool) {
    for sql in [
        "DELETE FROM entri_harga WHERE komoditas_kode = 'UJI-DSB'",
        "DELETE FROM harga_eksternal WHERE komoditas_kode = 'UJI-DSB'",
        "DELETE FROM cuaca_harian WHERE tanggal >= '2032-01-01'",
        "DELETE FROM neraca_pangan WHERE komoditas_kode = 'UJI-DSB'",
        "DELETE FROM komoditas WHERE kode = 'UJI-DSB'",
    ] {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
}

async fn entri(pool: &PgPool, tipe: &str, tanggal: NaiveDate, harga: i32) {
    sqlx::query(
        "INSERT INTO entri_harga (komoditas_kode, pasar_id, tipe, harga, satuan, petugas_id, dicatat_pada, status, idempotency_key)
         SELECT $1, (SELECT kode FROM pasar WHERE kabupaten_kode = $2 ORDER BY kode LIMIT 1), $3::tipe_harga, $4, 'kg',
                (SELECT id FROM pengguna WHERE peran = 'OPS_MAHASISWA' ORDER BY id LIMIT 1), $5::date + time '05:00', 'DIPUBLIKASI',
                gen_random_uuid()::text",
    )
    .bind(KODE)
    .bind(KAB)
    .bind(tipe)
    .bind(harga)
    .bind(tanggal)
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn refreshed_views_feed_the_dashboard_within_the_scope_of_the_caller() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    let ops = PgOps0510::new(pool.clone());
    let worker = PgWorkerOps::new(pool.clone());
    let hari = NaiveDate::from_ymd_opt(2032, 3, 10).unwrap();
    bersihkan(&pool).await;
    assert!(!ops.dashboard_dasar(hari - Duration::days(19), hari).await.unwrap().lapangan);

    sqlx::query("INSERT INTO komoditas (kode, nama, kategori, satuan, harga_acuan, shelf_life_hari) VALUES ($1, 'Uji Dasbor', 'Uji', 'kg', 10000, 7)")
        .bind(KODE)
        .execute(&pool)
        .await
        .unwrap();
    // Field price in Banda Aceh: 10,000 for two days, then 12,000. Official prices there and in Sabang.
    for (n, harga) in [(2, 10_000), (1, 10_000), (0, 12_000)] {
        entri(&pool, "KONSUMEN", hari - Duration::days(n), harga).await;
    }
    entri(&pool, "PRODUSEN", hari, 8_000).await;
    let resmi: Vec<_> = [(KAB, 1, 11_000.0), (KAB, 0, 15_000.0), ("1172", 3, 20_000.0), ("1172", 1, 21_000.0)]
        .into_iter()
        .map(|(kab, n, harga)| pg_shared::HargaEksternalRow {
            komoditas_kode: KODE.into(),
            kabupaten_kode: kab.into(),
            tanggal: hari - Duration::days(n),
            harga,
        })
        .collect();
    assert_eq!(pg_shared::upsert_harga_eksternal(&pool, "SRC-BI", &resmi).await.unwrap(), 4);
    let cuaca = |mm| pg_shared::CuacaHarianRow {
        kabupaten_kode: KAB.into(),
        tanggal: hari,
        curah_hujan_mm: mm,
        suhu_c: 27.0,
        kelembapan: 90,
    };
    pg_shared::upsert_cuaca_harian(&pool, "BMKG", &[cuaca(0.0)]).await.unwrap();
    pg_shared::upsert_cuaca_harian(&pool, "OPEN_METEO", &[cuaca(42.0)]).await.unwrap();

    let hasil = worker.run_dashboard_refresh(postgres_primary::derive_lock_key("uji_dashboard_refresh")).await.unwrap().unwrap();
    assert_eq!(hasil["refreshed"].as_array().unwrap().len(), 4);

    let semua = Wilayah::irisi(&CakupanPeran { semua: true, kabupaten_kode: None, pemilik_id: None }, None).unwrap();
    let koordinator = CakupanPeran { semua: false, kabupaten_kode: Some(KAB.into()), pemilik_id: None };
    let banda_aceh = Wilayah::irisi(&koordinator, None).unwrap();

    // Published prices: Sabang went from 20,000 to 21,000 (no alarm), Banda Aceh from 11,000 to 15,000 (alarm).
    assert!(ops.dashboard_dasar(hari - Duration::days(19), hari).await.unwrap().lapangan);
    let resmi = ops.dashboard_fakta_resmi(&semua, Some(KODE), hari - Duration::days(19), hari).await.unwrap();
    let mut resmi: Vec<_> = resmi.iter().map(|f| (f.indikator.as_str(), (hari - f.tanggal).num_days(), f.pembilang)).collect();
    resmi.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(
        resmi,
        [("entri", 0, 1.0), ("entri", 1, 2.0), ("entri", 3, 1.0), ("waspada", 0, 1.0), ("waspada", 1, 0.0), ("waspada", 3, 0.0)]
    );

    // Heatmap: field data wins in Banda Aceh, official data fills Sabang.
    let s = Saringan { kabupaten_kode: None, komoditas_kode: Some(KODE.into()), dari: hari - Duration::days(13), sampai: hari, periode: false };
    let h = ops.dashboard_heatmap(&semua, &s).await.unwrap();
    assert_eq!(
        h["sel"],
        json!([
            { "kabupaten_kode": KAB, "komoditas_kode": KODE, "delta": 20, "harga": 12000, "sumber": "LAPANGAN",
              "tanggal": "2032-03-10", "sumber_resmi": null, "perubahan_30_hari": null },
            { "kabupaten_kode": "1172", "komoditas_kode": KODE, "delta": 5, "harga": 21000, "sumber": "EKSTERNAL",
              "tanggal": "2032-03-09", "sumber_resmi": "PIHPS", "perubahan_30_hari": null },
        ])
    );
    assert_eq!(h["komoditas"], json!([{ "kode": KODE, "nama": "Uji Dasbor", "pilot": false }]));
    assert_eq!(h["kabupaten"].as_array().unwrap().len(), 2);
    let h = ops.dashboard_heatmap(&banda_aceh, &s).await.unwrap();
    assert_eq!((h["sel"].as_array().unwrap().len(), &h["kabupaten"][0]["kode"]), (1, &json!(KAB)));

    // Comparison: 12,000 in the field against 15,000 is no agreement.
    let p = ops.dashboard_pembanding_harga(Some(&banda_aceh), hari).await.unwrap();
    let baris = p["items"].as_array().unwrap().iter().find(|i| i["komoditas_kode"] == KODE).unwrap();
    assert_eq!((&baris["sepakat"], &baris["demo"], &baris["tanggal"]), (&json!(false), &json!(false), &json!("2032-03-10")));
    assert_eq!((&p["batas_pct"], &p["pasangan"], &p["sepakat"]), (&json!(10.0), &json!(1), &json!(0)));
    assert_eq!(ops.dashboard_pembanding_harga(None, hari).await.unwrap()["items"], json!([]));

    // Sabang has no field price: SP2KP is compared with PIHPS there.
    let sp2kp = [pg_shared::HargaEksternalRow {
        komoditas_kode: KODE.into(),
        kabupaten_kode: "1172".into(),
        tanggal: hari - Duration::days(1),
        harga: 23_100.0,
    }];
    assert_eq!(pg_shared::upsert_harga_eksternal(&pool, "SRC-SP2KP", &sp2kp).await.unwrap(), 1);
    let sabang = CakupanPeran { semua: false, kabupaten_kode: Some("1172".into()), pemilik_id: None };
    let p = ops.dashboard_pembanding_harga(Wilayah::irisi(&sabang, None).as_ref(), hari).await.unwrap();
    assert_eq!((&p["jenis"], &p["pasangan"], &p["sepakat"]), (&json!("ANTAR_SUMBER"), &json!(1), &json!(1)));
    assert_eq!((&p["items"][0]["harga_lapangan"], &p["items"][0]["selisih_pct"]), (&json!(23_100), &json!(10)));

    // Margin of the producer price against the average consumer price of the same regency.
    let p = ops.dashboard_produsen(Some(&semua), Some(KODE), hari).await.unwrap();
    let k = &p["komoditas"][0];
    assert_eq!((&p["dari"], &k["produsen"]["harga"], &k["konsumen"]["harga"]), (&json!("2032-03-04"), &json!(8000), &json!(10667)));
    assert_eq!(k["margin"], json!({ "selisih": 2667, "persen_produsen": 33.3, "persen_konsumen": 25.0 }));
    assert_eq!((&k["konsumen"]["jumlah_entri"], &k["produksi"]), (&json!(3), &Value::Null));

    // Open-Meteo has the rainfall that BMKG lacks.
    let c = ops.dashboard_cuaca(&banda_aceh, hari).await.unwrap();
    assert_eq!((c.len(), &c[0]["curah_hujan_mm"], &c[0]["sumber"], &c[0]["demo"]), (1, &json!(42), &json!("OPEN_METEO"), &json!(false)));

    // Stock and movements: nothing outside the scope, and a complete answer for a caller without any.
    for (w, komoditas) in [(None, None), (Some(&semua), Some(KODE))] {
        let stok = ops.dashboard_stok(w, komoditas, hari).await.unwrap();
        assert_eq!((&stok["ringkasan"]["total_ton"], &stok["komoditas"], &stok["ambang_risiko"]), (&json!(0.0), &json!([]), &json!(0.6)));
        let gerak = ops.dashboard_logistik(w, komoditas, hari, true).await.unwrap();
        assert_eq!(gerak["ringkasan"]["masuk"], json!({ "jumlah": 0, "volume_ton": 0.0 }));
        assert_eq!((&gerak["terbaru"], &gerak["rute"]["items"], &gerak["dari"]), (&json!([]), &json!([]), &json!("2032-03-04")));
    }
    assert_eq!(ops.dashboard_stok(None, None, hari).await.unwrap()["ringkasan"]["kapasitas_ton"], json!(0));

    let a = ops.dashboard_aktivitas_petugas(Some(&banda_aceh), hari, Utc::now()).await.unwrap();
    assert!(a["petugas"].as_array().unwrap().iter().all(|p| p["kabupaten_kode"] == KAB && p["tugas_aktif"].is_i64()));
    assert_eq!((&a["tanggal"], &a["jendela_hari"]), (&json!("2032-03-10"), &json!(7)));

    // Real price change for the maps: within one source only. PIHPS has no price a week earlier in Banda Aceh, so
    // SP2KP is used there; in Sabang PIHPS has the pair and wins over SP2KP.
    let sp2kp: Vec<_> = [(KAB, 0, 11_000.0), (KAB, 7, 10_000.0), (KAB, 31, 8_000.0), ("1172", 9, 10_000.0)]
        .into_iter()
        .map(|(kab, n, harga)| pg_shared::HargaEksternalRow {
            komoditas_kode: KODE.into(),
            kabupaten_kode: kab.into(),
            tanggal: hari - Duration::days(n),
            harga,
        })
        .collect();
    pg_shared::upsert_harga_eksternal(&pool, "SRC-SP2KP", &sp2kp).await.unwrap();
    let lama = [pg_shared::HargaEksternalRow {
        komoditas_kode: KODE.into(),
        kabupaten_kode: "1172".into(),
        tanggal: hari - Duration::days(10),
        harga: 28_000.0,
    }];
    pg_shared::upsert_harga_eksternal(&pool, "SRC-BI", &lama).await.unwrap();
    let ubah = postgres_primary::PgMlTerbitOps::new(pool.clone()).perubahan_harga(hari).await.unwrap();
    let ubah: Vec<_> = ubah
        .iter()
        .filter(|p| p.komoditas_kode == KODE)
        .map(|p| (p.kabupaten_kode.as_str(), p.jendela_hari, (hari - p.sejak).num_days(), p.perubahan_pct))
        .collect();
    assert_eq!(ubah, [(KAB, 7, 7, 10.0), (KAB, 30, 31, 37.5), ("1172", 7, 10, -25.0)]);

    // A second source at another level must not look like a price change. PIHPS stands still at 20,000 and SP2KP at
    // 10,000; on the last day only SP2KP publishes.
    let harga = |kab: &str, hari_lalu: std::ops::RangeInclusive<i64>, harga: f64| -> Vec<_> {
        hari_lalu
            .map(|n| pg_shared::HargaEksternalRow {
                komoditas_kode: KODE.into(),
                kabupaten_kode: kab.into(),
                tanggal: hari - Duration::days(n),
                harga,
            })
            .collect()
    };
    pg_shared::upsert_harga_eksternal(&pool, "SRC-BI", &harga("1173", 1..=40, 20_000.0)).await.unwrap();
    pg_shared::upsert_harga_eksternal(&pool, "SRC-SP2KP", &harga("1173", 0..=40, 10_000.0)).await.unwrap();
    // Once PIHPS is more than three days old, every reader moves to SP2KP together.
    pg_shared::upsert_harga_eksternal(&pool, "SRC-BI", &harga("1174", 4..=40, 20_000.0)).await.unwrap();
    pg_shared::upsert_harga_eksternal(&pool, "SRC-SP2KP", &harga("1174", 1..=40, 10_000.0)).await.unwrap();
    pg_shared::upsert_harga_eksternal(&pool, "SRC-SP2KP", &harga("1174", 0..=0, 11_000.0)).await.unwrap();
    let h = ops.dashboard_heatmap(&semua, &s).await.unwrap();
    let sel = |kab: &str| h["sel"].as_array().unwrap().iter().find(|x| x["kabupaten_kode"] == kab).unwrap().clone();
    let (dua, libur) = (sel("1173"), sel("1174"));
    assert_eq!((&dua["delta"], &dua["harga"], &dua["sumber_resmi"]), (&json!(0), &json!(20_000), &json!("PIHPS")));
    assert_eq!((&libur["delta"], &libur["sumber_resmi"]), (&json!(10), &json!("SP2KP")));
    let ubah = postgres_primary::PgMlTerbitOps::new(pool.clone()).perubahan_harga(hari).await.unwrap();
    for (kab, x) in [("1173", &dua), ("1174", &libur)] {
        let p = ubah.iter().find(|p| p.komoditas_kode == KODE && p.kabupaten_kode == kab && p.jendela_hari == 30).unwrap();
        assert_eq!(x["perubahan_30_hari"].as_f64(), Some(p.perubahan_pct), "{kab}");
    }
    let resmi = ops.dashboard_fakta_resmi(&semua, Some(KODE), hari - Duration::days(1), hari).await.unwrap();
    let waspada: Vec<f64> = resmi.iter().filter(|f| f.indikator == "waspada").map(|f| f.pembilang).collect();
    assert_eq!(waspada.iter().copied().fold(0.0, f64::max), 1.0, "only the real rises count, per commodity");

    bersihkan(&pool).await;
    worker.run_dashboard_refresh(postgres_primary::derive_lock_key("uji_dashboard_refresh")).await.unwrap();
}

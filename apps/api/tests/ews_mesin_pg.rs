//! Rule engine against PostgreSQL: measurements, one open alert per condition, raising, damping, follow-up, and the
//! outbox and stream events. Data is placed in 2031 and evaluated at that time, so existing rows do not take part.

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use ews::mesin::{AksiAlert, Ambang};
use kernel::waktu::tanggal_id;
use postgres_primary::{AturanUpdate, CakupanPeran, EwsFilter, HasilAturan, PgConfig, PgOps0510, Rujukan, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use uuid::Uuid;

const KAB: &str = "1172";
const SEMUA: CakupanPeran = CakupanPeran { semua: true, kabupaten_kode: None, pemilik_id: None };

/// Fields of `EwsAlertResponse` (`apps/web/src/lib/api/ews.ts`).
const FIELD_ALERT: &[&str] = &[
    "id", "kode", "severity", "jenis", "judul", "pesan", "komoditas_kode", "komoditas_nama", "kabupaten_kode", "wilayah",
    "nilai", "satuan_nilai", "skor_dampak", "status", "sumber", "dibuat_pada", "diakui_oleh_id", "diakui_pada",
    "aturan_id", "aturan_kode", "dieskalasi_pada", "selesai_pada",
];

struct Uji {
    pool: PgPool,
    ops: PgOps0510,
    kini: DateTime<Utc>,
    komoditas: String,
}

impl Uji {
    fn hari(&self) -> NaiveDate {
        self.kini.date_naive()
    }

    async fn harga(&self, tanggal: NaiveDate, harga: f64) {
        let baris = pg_shared::HargaEksternalRow {
            komoditas_kode: self.komoditas.clone(),
            kabupaten_kode: KAB.into(),
            tanggal,
            harga,
        };
        assert_eq!(pg_shared::upsert_harga_eksternal(&self.pool, "SRC-BI", &[baris]).await.unwrap(), 1);
    }

    /// Changes to the alerts of this test only.
    async fn evaluasi(&self) -> Vec<Value> {
        let hasil = self.ops.evaluasi_ews(self.kini).await.unwrap();
        assert_eq!(hasil.galat, 0, "every rule can be measured and stored");
        hasil
            .peristiwa
            .into_iter()
            .map(|p| {
                assert!(p["event_id"].is_i64());
                p["alert"].clone()
            })
            .filter(|a| a["komoditas_kode"] == json!(self.komoditas))
            .collect()
    }

    async fn sql<T>(&self, sql: &str, id: i64) -> T
    where
        T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        sqlx::query_scalar(sql).bind(id).fetch_one(&self.pool).await.unwrap()
    }

    async fn bersihkan(&self) {
        for sql in [
            "DELETE FROM outbox WHERE aggregate_type = 'ews_alert' AND aggregate_id IN
                (SELECT id::text FROM ews_alert WHERE dibuat_pada >= '2031-01-01')",
            // The outbox relay of another test may have made cards from these alerts.
            "DELETE FROM intervensi WHERE ews_alert_id IN (SELECT id FROM ews_alert WHERE dibuat_pada >= '2031-01-01')",
            "DELETE FROM ews_alert WHERE dibuat_pada >= '2031-01-01'",
            "DELETE FROM harga_eksternal WHERE tanggal >= '2031-01-01'",
            "DELETE FROM cuaca_harian WHERE tanggal >= '2031-01-01'",
            "DELETE FROM gangguan_jalan WHERE kode LIKE 'UJI-EWS-%'",
            "DELETE FROM prediksi_harga WHERE tanggal_target >= '2031-01-01'",
            "DELETE FROM model_registry WHERE versi LIKE 'uji-ews-%'",
            "DELETE FROM aturan_ews WHERE komoditas_kode LIKE 'UJI-EWS-%'",
            "DELETE FROM komoditas WHERE kode LIKE 'UJI-EWS-%'",
        ] {
            sqlx::query(sql).execute(&self.pool).await.unwrap();
        }
    }
}

async fn siapkan() -> Option<Uji> {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return None;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.ok()?;
    let u = Uji {
        ops: PgOps0510::new(pool.clone()),
        pool,
        kini: Utc.with_ymd_and_hms(2031, 3, 10, 5, 0, 0).unwrap(),
        komoditas: format!("UJI-EWS-{}", Uuid::new_v4().to_string()[..6].to_uppercase()),
    };
    u.bersihkan().await;
    sqlx::query("INSERT INTO komoditas (kode, nama, kategori, satuan, harga_acuan, shelf_life_hari) VALUES ($1, 'Cabai Uji', 'Uji', 'kg', 10000, 7)")
        .bind(&u.komoditas)
        .execute(&u.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO aturan_ews (kode, komoditas_kode, jenis, ambang_waspada, ambang_siaga, ambang_kritis, jendela_hari,
                                 cooldown_jam, kanal)
         VALUES ($1 || '-LH', $1, 'LONJAKAN_HARGA', 8, 12, 18, 7, 24, '{DASHBOARD,PUSH}'),
                ($1 || '-CU', $1, 'ANOMALI_CUACA', 100, 140, 200, 3, 24, '{DASHBOARD}')",
    )
    .bind(&u.komoditas)
    .execute(&u.pool)
    .await
    .unwrap();
    Some(u)
}

#[tokio::test]
async fn alerts_are_created_raised_damped_and_followed_up() {
    let Some(u) = siapkan().await else { return };
    let aktor: Uuid = sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' AND status = 'AKTIF' LIMIT 1")
        .fetch_one(&u.pool)
        .await
        .unwrap();
    for n in 1..=7 {
        u.harga(u.hari() - Duration::days(n), 10_000.0).await;
    }
    u.harga(u.hari(), 11_300.0).await;

    // A copy of an approved meugang, moved to five days after the evaluation.
    let meugang = format!("UJI-EWS-{}", u.komoditas);
    sqlx::query(
        "INSERT INTO kalender_peristiwa
         SELECT (jsonb_populate_record(p, jsonb_build_object('id', gen_random_uuid(),
                 'kode', $1::text, 'tanggal_mulai', $2::date + 5, 'tanggal_selesai', $2::date + 6))).*
           FROM kalender_peristiwa p WHERE p.seri_kode = 'MEUGANG_RAMADAN' AND p.status = 'DISETUJUI'
          ORDER BY p.tanggal_mulai LIMIT 1",
    )
    .bind(&meugang)
    .bind(u.hari())
    .execute(&u.pool)
    .await
    .unwrap();

    // A 13% jump over the official price of the last week.
    let baru = u.evaluasi().await;
    assert_eq!(baru.len(), 1, "{baru:?}");
    let a = &baru[0];
    for f in FIELD_ALERT {
        assert!(a.get(f).is_some(), "field {f} is missing in {a}");
    }
    assert_eq!((&a["severity"], &a["status"], &a["jenis"]), (&json!("SIAGA"), &json!("BARU"), &json!("LONJAKAN_HARGA")));
    assert_eq!((&a["nilai_ambang"], &a["sumber_data"], &a["meta"]["asal"]), (&json!(12), &json!("HARGA"), &json!("RESMI")));
    assert!((a["nilai"].as_f64().unwrap() - 13.0).abs() < 1e-9);
    let konteks = a["meta"]["kalender"].as_str().unwrap();
    assert!(konteks.starts_with("menjelang Meugang") && konteks.ends_with(&format!("({})", tanggal_id(u.hari() + Duration::days(5)))), "{konteks}");
    sqlx::query("DELETE FROM kalender_peristiwa WHERE kode = $1").bind(&meugang).execute(&u.pool).await.unwrap();
    let id: i64 = a["id"].as_str().unwrap().parse().unwrap();

    // The same condition does not make a second alert.
    assert!(u.evaluasi().await.is_empty());
    let outbox = "SELECT COUNT(*) FROM outbox WHERE aggregate_type = 'ews_alert' AND aggregate_id = $1::bigint::text";
    assert_eq!(u.sql::<i64>(outbox, id).await, 1, "one follow-up event for intervensi and siklus");

    // Follow-up respects the regency and the current status.
    let lain = CakupanPeran { semua: false, kabupaten_kode: Some("1171".into()), pemilik_id: None };
    let h = u.ops.aksi_ews_tx(&[id], AksiAlert::Akui, None, &lain, aktor, None).await.unwrap();
    assert_eq!((h.berhasil, h.gagal), (0, 1), "alert of another regency");
    let kab = CakupanPeran { semua: false, kabupaten_kode: Some(KAB.into()), pemilik_id: None };
    let h = u.ops.aksi_ews_tx(&[id], AksiAlert::Akui, None, &kab, aktor, None).await.unwrap();
    assert_eq!((h.berhasil, &h.peristiwa[0]["alert"]["status"]), (1, &json!("DIAKUI")));
    let h = u.ops.aksi_ews_tx(&[id], AksiAlert::Akui, None, &SEMUA, aktor, None).await.unwrap();
    assert_eq!((h.berhasil, h.gagal), (0, 1), "already acknowledged");

    // Getting critical reopens it, notifies again, and is a new event for the outbox.
    u.harga(u.hari(), 12_500.0).await;
    let naik = u.evaluasi().await;
    assert_eq!(naik.len(), 1);
    assert_eq!((&naik[0]["id"], &naik[0]["severity"], &naik[0]["status"]), (&a["id"], &json!("KRITIS"), &json!("BARU")));
    assert!(naik[0]["diakui_pada"].is_null());
    assert_eq!(u.sql::<i64>(outbox, id).await, 2);

    // Ignoring needs a reason, which stays in the history; the condition is then damped below critical.
    let h = u.ops.aksi_ews_tx(&[id], AksiAlert::Abaikan, Some("salah catat"), &SEMUA, aktor, None).await.unwrap();
    let tutup = &h.peristiwa[0]["alert"];
    assert_eq!((&tutup["status"], &tutup["penutupan"]), (&json!("SELESAI"), &json!("DIABAIKAN")));
    let mut riwayat = u.ops.get_ews_riwayat(&Rujukan::from(id)).await.unwrap().unwrap();
    // The engine writes at `kini` (2031) and users write now, so only the id gives the real order here.
    riwayat.sort_by_key(|r| r["id"].as_str().unwrap().parse::<i64>().unwrap());
    let ke: Vec<_> = riwayat.iter().map(|r| r["ke"].as_str().unwrap()).collect();
    assert_eq!(ke, ["BARU", "DIAKUI", "BARU", "SELESAI"]);
    assert_eq!(riwayat[3]["catatan"], "Diabaikan: salah catat");
    assert!(riwayat[1]["oleh_nama"].is_string() && riwayat[0]["oleh_nama"].is_null());

    sqlx::query("UPDATE ews_alert SET selesai_pada = $2 WHERE id = $1").bind(id).bind(u.kini).execute(&u.pool).await.unwrap();
    u.harga(u.hari(), 11_300.0).await;
    assert!(u.evaluasi().await.is_empty(), "damped during the cooldown");
    u.harga(u.hari(), 12_500.0).await;
    assert_eq!(u.evaluasi().await.len(), 1, "a critical condition is never damped");

    // The history cannot be rewritten.
    assert!(sqlx::query("UPDATE ews_riwayat SET catatan = 'x' WHERE alert_id = $1").bind(id).execute(&u.pool).await.is_err());
    assert!(sqlx::query("DELETE FROM ews_riwayat WHERE alert_id = $1").bind(id).execute(&u.pool).await.is_err());

    // A client that reconnects gets the changes after the last event it saw.
    let semua = u.ops.event_ews_sejak(0, 1000).await.unwrap();
    let terakhir = semua.last().unwrap()["event_id"].as_i64().unwrap();
    assert!(u.ops.event_ews_sejak(terakhir, 100).await.unwrap().is_empty());

    weather_roads_and_forecasts(&u).await;
    u.bersihkan().await;
}

/// Part of the test above: two evaluations at the same time would see each other's data.
async fn weather_roads_and_forecasts(u: &Uji) {
    // Two sources for the same days: rain must not be counted twice (3 x 50 mm, not 3 x 85).
    for (sumber, mm) in [("BMKG", 35.0), ("OPEN_METEO", 50.0)] {
        let rows: Vec<_> = (0..3)
            .map(|n| pg_shared::CuacaHarianRow {
                kabupaten_kode: KAB.into(),
                tanggal: u.hari() - Duration::days(n),
                curah_hujan_mm: mm,
                suhu_c: 27.0,
                kelembapan: 90,
            })
            .collect();
        pg_shared::upsert_cuaca_harian(&u.pool, sumber, &rows).await.unwrap();
    }
    sqlx::query(
        "INSERT INTO gangguan_jalan (kode, judul, jenis, tingkat, kabupaten_kode, ruas_jalan, lat, lng, mulai)
         VALUES ('UJI-EWS-1', 'Longsor uji', 'LONGSOR', 'TUTUP_TOTAL', $1, 'Ruas Uji', 5.8, 95.3, $2)",
    )
    .bind(KAB)
    .bind(u.kini - Duration::hours(1))
    .execute(&u.pool)
    .await
    .unwrap();
    let model: i64 = sqlx::query_scalar(
        "INSERT INTO model_registry (versi, komoditas_kode, nama, mape, dilatih_pada)
         VALUES ('uji-ews-1', $1, 'Uji', 1, now()) RETURNING id",
    )
    .bind(&u.komoditas)
    .fetch_one(&u.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO prediksi_harga (komoditas_kode, kabupaten_kode, tanggal_target, horizon_hari, nilai, bawah, atas,
                                     model_versi, faktor, harga_dasar, sumber, model_id)
         VALUES ($1, $2, $3, 7, 10000, 9500, 10500, 'uji-ews-1', '[]', 10000, 'MODEL', $4)",
    )
    .bind(&u.komoditas)
    .bind(KAB)
    .bind(u.hari())
    .bind(model)
    .execute(&u.pool)
    .await
    .unwrap();

    let hasil = u.ops.evaluasi_ews(u.kini).await.unwrap();
    let cari = |jenis: &str| {
        let ketemu = hasil.peristiwa.iter().map(|p| &p["alert"]).find(|a| a["jenis"] == jenis && a["kabupaten_kode"] == KAB);
        ketemu.unwrap_or_else(|| panic!("no {jenis} alert in {:?}", hasil.peristiwa)).clone()
    };
    // Seeded weather rules of other commodities see the same rain, with thresholds of their own.
    let cuaca = hasil.peristiwa.iter().map(|p| &p["alert"]).find(|a| a["jenis"] == "ANOMALI_CUACA" && a["komoditas_kode"] == json!(u.komoditas));
    let cuaca = cuaca.expect("weather alert of the test commodity");
    assert_eq!((&cuaca["nilai"], &cuaca["severity"], &cuaca["sumber_data"]), (&json!(150), &json!("SIAGA"), &json!("OPEN_METEO")));
    let jalan = cari("GANGGUAN_LOGISTIK");
    assert_eq!((&jalan["nilai"], &jalan["severity"], &jalan["satuan_nilai"]), (&json!(2), &json!("SIAGA"), &json!("poin")));
    assert!(jalan["pesan"].as_str().unwrap().contains("Ruas Uji"));
    let prediksi = cari("DEVIASI_PREDIKSI");
    assert_eq!((&prediksi["nilai"], &prediksi["severity"], &prediksi["meta"]["proyeksi"]), (&json!(25), &json!("SIAGA"), &json!(10000)));

    // Without a production model the forecast of the published ML cycle is what users see, so it is compared as well.
    sqlx::query("DELETE FROM ews_alert WHERE kabupaten_kode = $1 AND jenis = 'DEVIASI_PREDIKSI'").bind(KAB).execute(&u.pool).await.unwrap();
    sqlx::query("DELETE FROM prediksi_harga WHERE model_id = $1").bind(model).execute(&u.pool).await.unwrap();
    for (origin, yhat) in [("live", 8000.0), ("shadow", 100.0)] {
        sqlx::query(
            "INSERT INTO ml_predictions (cycle_id, kode_bps, komoditas_kode, periode, horizon_hari, task_type, yhat,
                                         yhat_lower, yhat_upper, model_family, model_version, run_origin)
             VALUES ('UJI-EWS', $1, $2, $3, 7, 'FORECAST', $4, 7000, 9000, 'naive', '0', $5)",
        )
        .bind(KAB)
        .bind(&u.komoditas)
        .bind(u.hari())
        .bind(yhat)
        .bind(origin)
        .execute(&u.pool)
        .await
        .unwrap();
    }
    let hasil = u.ops.evaluasi_ews(u.kini).await.unwrap();
    sqlx::query("DELETE FROM ml_predictions WHERE cycle_id = 'UJI-EWS'").execute(&u.pool).await.unwrap();
    let siklus = hasil.peristiwa.iter().map(|p| &p["alert"]).find(|a| a["jenis"] == "DEVIASI_PREDIKSI").expect("cycle forecast");
    assert_eq!((&siklus["nilai"], &siklus["severity"], &siklus["meta"]["proyeksi"]), (&json!(56.25), &json!("KRITIS"), &json!(8000)));

    // The list filters on the server and puts open critical alerts first.
    let f = EwsFilter { kabupaten_kode: Some(KAB.into()), status: Some("BARU".into()), ..EwsFilter::default() };
    let (rows, total) = u.ops.list_ews(&f, 200, 0).await.unwrap();
    assert!(total >= 4 && rows.len() as i64 == total);
    assert_eq!(rows[0]["severity"], "KRITIS");
    assert!(rows.iter().all(|r| r["kabupaten_kode"] == KAB && r.get("urut").is_none()));
    let f = EwsFilter { jenis: Some("DEVIASI_PREDIKSI".into()), severity: Some("KRITIS".into()), ..f };
    assert_eq!(u.ops.list_ews(&f, 10, 0).await.unwrap().1, 1);
}

#[tokio::test]
async fn a_stale_rule_edit_does_not_overwrite_a_newer_one() {
    let Some(url) = InfraConfig::from_env().postgres_url else { return };
    let Ok(pool) = connect_pool(&PgConfig::new(url)).await else { return };
    let ops = PgOps0510::new(pool.clone());
    let aktor: Uuid =
        sqlx::query_scalar("SELECT id FROM pengguna WHERE peran = 'ADMIN_SISTEM' LIMIT 1").fetch_one(&pool).await.unwrap();
    let kode = format!("UJI-ATR-{}", &Uuid::new_v4().to_string()[..6]);
    sqlx::query(
        "INSERT INTO aturan_ews (kode, jenis, ambang_waspada, ambang_siaga, ambang_kritis, kabupaten_kode, aktif)
         VALUES ($1, 'KELANGKAAN_STOK', 97, 98, 99, '1171', false)",
    )
    .bind(&kode)
    .execute(&pool)
    .await
    .unwrap();
    let r = Rujukan::parse(&kode).unwrap();
    let ubah = AturanUpdate {
        versi: 1,
        ambang: Ambang { waspada: 5.0, siaga: 10.0, kritis: 20.0 },
        jendela_hari: 14,
        cooldown_jam: 6,
        kanal: vec!["DASHBOARD".into(), "EMAIL".into()],
        aktif: false,
        keterangan: "uji".into(),
    };
    let HasilAturan::Tersimpan(a) = ops.update_ews_aturan_tx(&r, &ubah, aktor, None).await.unwrap() else { panic!("not saved") };
    assert_eq!((&a["versi"], &a["jendela_hari"], &a["cooldown_jam"]), (&json!(2), &json!(14), &json!(6)));
    assert_eq!((&a["kanal"], &a["metrik"]), (&json!(["DASHBOARD", "EMAIL"]), &json!("KELANGKAAN_STOK")));
    assert_eq!(ops.update_ews_aturan_tx(&r, &ubah, aktor, None).await.unwrap(), HasilAturan::VersiUsang);
    let salah = AturanUpdate { versi: 2, ambang: Ambang { waspada: 5.0, siaga: 4.0, kritis: 20.0 }, ..ubah };
    assert!(ops.update_ews_aturan_tx(&r, &salah, aktor, None).await.is_err());
    sqlx::query("DELETE FROM aturan_ews WHERE kode = $1").bind(&kode).execute(&pool).await.unwrap();
}

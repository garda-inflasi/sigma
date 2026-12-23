//! `GET /v1/ml/freshness` against PostgreSQL: one row per crawled dataset, the newest run as a nested object, and a
//! data date that a newer duplicate, skipped or failed run never hides.
#![allow(deprecated)]

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use http::{Request, StatusCode};
use pg_shared::{CrawlDetails, CrawlRunUpsert, upsert_crawl_run};
use postgres_primary::{PgConfig, PgOps1116, connect_pool};
use serde_json::{Value, json};
use sqlx::PgPool;
use testkit::InfraConfig;
use tower::ServiceExt;

const SUMBER: &str = "UJI_SEGAR_PG";

struct Run<'a> {
    dataset: &'a str,
    mulai: DateTime<Utc>,
    status: &'a str,
    baru: i32,
    data: Option<NaiveDate>,
    pemicu: &'a str,
}

async fn simpan(pool: &PgPool, r: Run<'_>) {
    let run_id = format!("{}:{SUMBER}:{}:{}", r.mulai.format("%Y-%m-%dT%H%M%S"), r.dataset, r.pemicu);
    upsert_crawl_run(
        pool,
        &CrawlRunUpsert {
            s3_prefix: if r.baru > 0 { format!("s3://garda-dev/raw/{run_id}/") } else { String::new() },
            run_id,
            crawler: "uji".into(),
            source_code: SUMBER.into(),
            dataset_name: r.dataset.into(),
            crawl_date: r.mulai.date_naive(),
            started_at: r.mulai,
            finished_at: Some(r.mulai + Duration::seconds(20)),
            status: r.status.into(),
            new_count: r.baru,
            duplicate_count: 0,
            carried_forward_count: 0,
            last_available_date: r.data,
            schema_version: "v1".into(),
            payload_sha256: String::new(),
            source_sha256: String::new(),
            message: format!("uji {}", r.status),
            trigger: r.pemicu.into(),
            details: CrawlDetails::default(),
        },
    )
    .await
    .unwrap();
}

async fn bersihkan(pool: &PgPool) {
    sqlx::query("DELETE FROM crawl_runs WHERE sumber = $1").bind(SUMBER).execute(pool).await.unwrap();
}

#[tokio::test]
async fn freshness_lists_every_dataset_with_its_newest_run_and_last_stored_day() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    bersihkan(&pool).await;

    let jam = |h: i64| Utc::now() - Duration::hours(h);
    let hari = |h: i64| jam(h).date_naive();
    // Prices: new data three days ago, then an identical crawl, a skip and a failure; one old failed write
    // recorded a date whose data never reached storage.
    simpan(&pool, Run { dataset: "harga", mulai: jam(72), status: "FRESH", baru: 12, data: Some(hari(96)), pemicu: "JADWAL" }).await;
    simpan(&pool, Run { dataset: "harga", mulai: jam(48), status: "ERROR", baru: 0, data: Some(hari(48)), pemicu: "JADWAL" }).await;
    simpan(&pool, Run { dataset: "harga", mulai: jam(30), status: "SKIPPED_DUPLICATE", baru: 0, data: Some(hari(96)), pemicu: "JADWAL" }).await;
    simpan(&pool, Run { dataset: "harga", mulai: jam(2), status: "ERROR", baru: 0, data: None, pemicu: "MANUAL" }).await;
    // Weather of the same source: a forecast that reaches into tomorrow, and an older backfill.
    simpan(&pool, Run { dataset: "cuaca", mulai: jam(1), status: "FRESH", baru: 5, data: Some(hari(-24)), pemicu: "JADWAL" }).await;
    simpan(&pool, Run { dataset: "cuaca", mulai: jam(200), status: "FRESH", baru: 400, data: Some(hari(220)), pemicu: "BACKFILL" }).await;
    // Rainfall: every run so far was skipped, so there is no data day at all.
    simpan(&pool, Run { dataset: "hujan", mulai: jam(3), status: "SKIPPED", baru: 0, data: None, pemicu: "JADWAL" }).await;

    let live = http_api::G1LiveDeps {
        ops_11_16: Some(Arc::new(PgOps1116::new(pool.clone()))),
        ..http_api::G1LiveDeps::default()
    };
    let app = api::build_live_router(http_admin::AdminAccessConfig::default(), None, live, None, 100).unwrap();
    let mut req = Request::builder().uri("/v1/ml/freshness").body(Body::empty()).unwrap();
    req.extensions_mut().insert(kernel::Principal {
        user_id: uuid::Uuid::new_v4().to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: vec!["sumber.lihat".into()],
        session_id: Some("s-segar".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    });
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status();
    let body: Value = serde_json::from_slice(&to_bytes(resp.into_body(), 1 << 22).await.unwrap()).unwrap();
    bersihkan(&pool).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let baris: Vec<&Value> =
        body["data"]["sumber"].as_array().unwrap().iter().filter(|s| s["sumber"] == SUMBER).collect();
    let per = |ds: &str| *baris.iter().find(|s| s["dataset"] == ds).unwrap_or_else(|| panic!("{ds} hilang: {body}"));
    // One row per (sumber, dataset), never one per source.
    assert_eq!(baris.iter().map(|s| s["dataset"].as_str().unwrap()).collect::<Vec<_>>(), ["cuaca", "harga", "hujan"]);

    let harga = per("harga");
    let run = &harga["run_terakhir"];
    for f in ["run_id", "status", "mulai", "selesai", "jumlah_baru", "last_available_date", "pesan", "pemicu"] {
        assert!(run.get(f).is_some(), "run_terakhir.{f} hilang: {run}");
    }
    assert_eq!((&run["status"], &run["jumlah_baru"], &run["pemicu"]), (&json!("ERROR"), &json!(0), &json!("MANUAL")));
    assert!(run["selesai"].is_string());
    // The day stored three days ago stays: neither the failed runs nor the duplicate hide or overrule it.
    assert_eq!(harga["last_available_date"], json!(hari(96).to_string()));
    let hari_ini_wib = (Utc::now() + Duration::hours(7)).date_naive();
    assert_eq!(harga["umur_hari"], json!((hari_ini_wib - hari(96)).num_days()));
    assert_eq!(harga["kategori"], "GAGAL");
    let segar = &harga["run_segar_terakhir"];
    assert_eq!((&segar["status"], &segar["jumlah_baru"]), (&json!("FRESH"), &json!(12)));

    let cuaca = per("cuaca");
    assert_eq!((&cuaca["run_terakhir"]["jumlah_baru"], &cuaca["kategori"]), (&json!(5), &json!("SEGAR")));
    assert_eq!(cuaca["last_available_date"], json!(hari(-24).to_string()));
    assert_eq!(cuaca["umur_hari"], json!(0));
    assert_eq!(cuaca["backfill_terakhir"]["jumlah_baru"], json!(400));

    let hujan = per("hujan");
    assert_eq!((&hujan["last_available_date"], &hujan["umur_hari"]), (&Value::Null, &Value::Null));
    assert_eq!((&hujan["kategori"], &hujan["run_segar_terakhir"]), (&json!("DILEWATI"), &Value::Null));
}

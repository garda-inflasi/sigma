//! `/v1/crawler/datasets*` (superadmin dataset viewer) over HTTP: the permission gate, missing adapters, and the
//! refusals of a run whose archive cannot be read, none of which may name a bucket or an object key.
#![allow(deprecated)]

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use chrono::{Duration, Utc};
use http::{Request, StatusCode};
use http_api::G1LiveDeps;
use object_store_adapter::S3ArchiveReader;
use pg_shared::{CrawlDetails, CrawlRunUpsert, upsert_crawl_run};
use postgres_primary::{PgConfig, PgOps0510, connect_pool};
use serde_json::Value;
use sqlx::PgPool;
use testkit::InfraConfig;
use tower::ServiceExt;

const SUMBER: &str = "UJI_DATASET_VIEWER";
const BUCKET: &str = "garda-uji-viewer";

fn principal(perms: &[&str]) -> kernel::Principal {
    kernel::Principal {
        user_id: uuid::Uuid::new_v4().to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: perms.iter().map(|p| (*p).to_string()).collect(),
        session_id: Some("s-viewer".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    }
}

async fn kirim(app: &Router, uri: &str, perms: &[&str]) -> (StatusCode, Option<String>, Value) {
    let mut req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    req.extensions_mut().insert(principal(perms));
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let total = resp.headers().get("x-total-count").and_then(|v| v.to_str().ok()).map(str::to_string);
    let bytes = to_bytes(resp.into_body(), 1 << 22).await.unwrap();
    (status, total, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn router(live: G1LiveDeps) -> Router {
    api::build_live_router(http_admin::AdminAccessConfig::default(), None, live, None, 100).unwrap()
}

#[tokio::test]
async fn viewer_routes_need_sumber_lihat_and_report_missing_adapters() {
    let app = router(G1LiveDeps::default());
    let pratinjau = "/v1/crawler/datasets/2026-12-22T07:LAPANGAN:entri_harga:JADWAL/preview";
    for uri in ["/v1/crawler/datasets", pratinjau] {
        let (status, _, _) = kirim(&app, uri, &["harga.lihat", "dashboard.operasional"]).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        let (status, _, body) = kirim(&app, uri, &["sumber.lihat"]).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}: {body}");
    }
    // Invalid input is refused before any adapter is needed.
    for uri in [
        "/v1/crawler/datasets?limit=201",
        "/v1/crawler/datasets?sumber=..%2Fx",
        "/v1/crawler/datasets/a..b/preview",
        "/v1/crawler/datasets/a%2Fb/preview",
        "/v1/crawler/datasets/r1/preview?kabupaten=%3Cx%3E",
        "/v1/crawler/datasets/r1/preview?periode_dari=2026-12-02&periode_sampai=2026-12-01",
    ] {
        let (status, _, body) = kirim(&app, uri, &["sumber.lihat"]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}: {body}");
    }
}

async fn simpan(pool: &PgPool, dataset: &str, jam_lalu: i64, prefix: String, status: &str) -> String {
    let mulai = Utc::now() - Duration::hours(jam_lalu);
    let run_id = format!("{}:{SUMBER}:{dataset}:MANUAL", mulai.format("%Y-%m-%dT%H%M%S"));
    upsert_crawl_run(
        pool,
        &CrawlRunUpsert {
            run_id: run_id.clone(),
            crawler: "uji".into(),
            source_code: SUMBER.into(),
            dataset_name: dataset.into(),
            crawl_date: mulai.date_naive(),
            started_at: mulai,
            finished_at: Some(mulai + Duration::seconds(20)),
            status: status.into(),
            new_count: if prefix.is_empty() { 0 } else { 5 },
            duplicate_count: 0,
            carried_forward_count: 0,
            last_available_date: Some(mulai.date_naive()),
            s3_prefix: prefix,
            schema_version: "v1".into(),
            payload_sha256: String::new(),
            source_sha256: String::new(),
            details: CrawlDetails::default(),
            message: "uji".into(),
            trigger: "MANUAL".into(),
        },
    )
    .await
    .unwrap();
    run_id
}

async fn bersihkan(pool: &PgPool) {
    sqlx::query("DELETE FROM crawl_runs WHERE sumber = $1").bind(SUMBER).execute(pool).await.unwrap();
}

#[tokio::test]
async fn runs_without_a_readable_archive_are_refused_without_naming_it() {
    let Some(url) = InfraConfig::from_env().postgres_url else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let pool = connect_pool(&PgConfig::new(url)).await.unwrap();
    bersihkan(&pool).await;
    let folder = |ds: &str| format!("raw/sumber={SUMBER}/dataset={ds}/dt=2026-12-22/run_id=uji/");
    let hilang = simpan(&pool, "hilang", 3, format!("s3://{BUCKET}/{}", folder("hilang")), "FRESH").await;
    let asing = simpan(&pool, "asing", 2, format!("s3://bucket-orang-lain/{}", folder("asing")), "FRESH").await;
    let lokal = simpan(&pool, "lokal", 1, format!("/srv/data/{}", folder("lokal")), "STALE_CARRIED_FORWARD").await;
    let duplikat = simpan(&pool, "hilang", 0, String::new(), "SKIPPED_DUPLICATE").await;

    let ops = Arc::new(PgOps0510::new(pool.clone()));
    let app = router(G1LiveDeps {
        ops_05_10: Some(ops.clone()),
        s3: Some(Arc::new(S3ArchiveReader::in_memory(BUCKET))),
        ..G1LiveDeps::default()
    });
    let tanpa_s3 = router(G1LiveDeps { ops_05_10: Some(ops), ..G1LiveDeps::default() });
    let lihat = &["sumber.lihat"];
    let pratinjau = |id: &str| format!("/v1/crawler/datasets/{id}/preview?page=1&limit=50");

    let (daftar_status, total, daftar) = kirim(&app, &format!("/v1/crawler/datasets?sumber={SUMBER}"), lihat).await;
    let tidak_dikenal = kirim(&app, &pratinjau("2026-01-01T00:UJI:tidak_ada:MANUAL"), lihat).await;
    let r_duplikat = kirim(&app, &pratinjau(&duplikat), lihat).await;
    let r_asing = kirim(&app, &pratinjau(&asing), lihat).await;
    let r_lokal = kirim(&app, &pratinjau(&lokal.replace(':', "%3A")), lihat).await;
    let r_hilang = kirim(&app, &pratinjau(&hilang), lihat).await;
    let r_tanpa_s3 = kirim(&tanpa_s3, &pratinjau(&hilang), lihat).await;
    bersihkan(&pool).await;

    assert_eq!(daftar_status, StatusCode::OK, "{daftar}");
    assert_eq!(total.as_deref(), Some("3"), "the duplicate stored no file: {daftar}");
    let runs = daftar["data"]["runs"].as_array().unwrap();
    assert_eq!(runs[0]["run_id"], lokal.as_str(), "newest first");
    assert_eq!(runs[0]["status_label"], "BASI");
    let tersedia: Vec<(&str, bool)> =
        runs.iter().map(|r| (r["dataset"].as_str().unwrap(), r["arsip_tersedia"].as_bool().unwrap())).collect();
    assert_eq!(tersedia, [("lokal", false), ("asing", false), ("hilang", true)]);
    assert_eq!(runs[2]["lokasi_arsip"], folder("hilang").as_str());
    let grup = daftar["data"]["grup"].as_array().unwrap();
    assert_eq!(grup.len(), 3);
    assert!(!daftar.to_string().contains("s3://") && !daftar.to_string().contains("/srv/"), "{daftar}");

    assert_eq!(tidak_dikenal.0, StatusCode::NOT_FOUND, "{}", tidak_dikenal.2);
    assert_eq!(r_duplikat.0, StatusCode::CONFLICT, "{}", r_duplikat.2);
    for (nama, (status, _, body)) in [("asing", &r_asing), ("lokal", &r_lokal)] {
        assert_eq!(*status, StatusCode::CONFLICT, "{nama}: {body}");
        let teks = body.to_string();
        assert!(teks.contains("tidak tersedia di object storage"), "{teks}");
        assert!(!teks.contains("bucket-orang-lain") && !teks.contains("/srv/") && !teks.contains("raw/"), "{teks}");
    }
    assert_eq!(r_hilang.0, StatusCode::NOT_FOUND, "{}", r_hilang.2);
    assert!(!r_hilang.2.to_string().contains(BUCKET) && !r_hilang.2.to_string().contains("raw/"), "{}", r_hilang.2);
    assert_eq!(r_tanpa_s3.0, StatusCode::SERVICE_UNAVAILABLE, "{}", r_tanpa_s3.2);
}

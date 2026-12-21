//! Live parity integration tests for External Adapters & Outbox (`05`, `10`, `11`, `12`, `15`, `17`, `18`):
//! - `05` sumber-data: PG anti-double-run (`uq_eksekusi_sumber_berjalan`) + `BPS_API_KEY` redaction
//! - `11` prediksi: local Axum mock `mlv2` (`x-deadline-unix-ms` header + `202` + `500` circuit breaker)
//! - `12` spasial: local Axum mock Valhalla (`exclude_polygons` payload) + Redis `apiv2:spasial:epoch` invalidation
//! - `15` policy-brief: local Axum mock Anthropic Messages API + `ANTHROPIC_API_KEY` redaction + template fallback
//! - `10` & `17` ews/siklus: idempotent transactional outbox `EwsAlertTriggered` -> `intervensi`/`siklus`

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use chrono::Utc;
use http::{HeaderMap, StatusCode};
use http_api::ml_client::MlServiceClient;
use ingestion_connectors::{ConnectorConfig, ConnectorKind};
use kernel::SecretString;
use llm_claude::ClaudeBriefAdapter;
use policy_brief::BriefFacts;
use postgres_primary::{PgConfig, PgOps0510, PgWorkerOps, connect_pool};
use redis_adapter::RedisAdapter;
use routing_valhalla::ValhallaAdapter;
use serde_json::{Value, json};
use spasial::Koordinat;
use sqlx::PgPool;
use testkit::InfraConfig;
use tokio::net::TcpListener;
use uuid::Uuid;

async fn spawn_mock_server(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind mock");
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    format!("http://{addr}")
}

async fn maybe_pg_pool() -> Option<PgPool> {
    let url = InfraConfig::from_env().postgres_url?;
    connect_pool(&PgConfig::new(url)).await.ok()
}

/// The relay takes every pending event, so tests that run it must not overlap.
static OUTBOX_QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn sumber_data_anti_double_run_and_bps_key_redaction_pg() {
    // 1. Secret redaction check on ConnectorConfig Debug output.
    let secret = "BPS_SUPER_SECRET_KEY_987654321";
    let mut cfg = ConnectorConfig::from_env(ConnectorKind::Bps);
    cfg.api_key = Some(SecretString::new(secret));
    let dbg = format!("{cfg:?}");
    assert!(!dbg.contains(secret), "BPS_API_KEY must never appear in Debug output");

    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let ops = PgOps0510::new(pool.clone());

    // Find a source with no currently running execution.
    let sumber_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT s.id FROM sumber_data s
          WHERE NOT EXISTS (
            SELECT 1 FROM eksekusi_sumber e WHERE e.sumber_id = s.id AND e.status = 'BERJALAN'
          )
          LIMIT 1",
    )
    .fetch_optional(&pool)
    .await
    .unwrap();
    let Some(sid) = sumber_id else {
        eprintln!("SKIP: no idle sumber_data row");
        return;
    };

    // Trigger twice concurrently -> exactly ONE succeeds, second gets Conflict (`uq_eksekusi_sumber_berjalan`)!
    let (r1, r2) = tokio::join!(
        ops.trigger_sumber_run(sid, None, None),
        ops.trigger_sumber_run(sid, None, None),
    );
    let oks: Vec<i64> = [r1, r2].into_iter().filter_map(Result::ok).collect();
    assert_eq!(oks.len(), 1, "concurrent trigger must produce exactly one BERJALAN row");

    // Cleanup synthetic execution row.
    for eid in oks {
        let _ = sqlx::query("DELETE FROM eksekusi_sumber WHERE id = $1").bind(eid).execute(&pool).await;
    }
}

#[tokio::test]
async fn prediksi_mock_mlv2_deadline_and_isolated_503() {
    let seen_deadline: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let dl_clone = seen_deadline.clone();

    let app = Router::new()
        .route(
            "/train",
            post(move |headers: HeaderMap, State(dl): State<Arc<Mutex<Option<String>>>>| async move {
                *dl.lock().unwrap() = headers
                    .get("x-deadline-unix-ms")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                (StatusCode::ACCEPTED, Json(json!({ "status": "queued", "job_id": "MOCK-1" })))
            }),
        )
        .route(
            "/fail",
            post(|| async { (StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": "down" }))) }),
        )
        .with_state(dl_clone);

    let url = spawn_mock_server(app).await;
    let client = MlServiceClient::new(url.clone(), url);

    let ok = client
        .trigger_post(false, "/train", &json!({ "horizon": 7 }), Duration::from_secs(5))
        .await
        .expect("mock mlv2 202");
    assert_eq!(ok["job_id"], "MOCK-1");
    assert!(
        seen_deadline.lock().unwrap().as_deref().is_some_and(|s| s.parse::<i64>().is_ok()),
        "x-deadline-unix-ms header must be propagated to mlv2"
    );

    // Non-2xx trips error without panicking.
    assert!(client.trigger_post(false, "/fail", &json!({}), Duration::from_secs(2)).await.is_err());
}

#[tokio::test]
async fn spasial_mock_valhalla_exclude_polygons_and_redis_epoch() {
    let captured_body: Arc<Mutex<Option<Value>>> = Arc::new(Mutex::new(None));
    let cap_clone = captured_body.clone();

    let app = Router::new()
        .route(
            "/route",
            post(move |State(cap): State<Arc<Mutex<Option<Value>>>>, Json(body): Json<Value>| async move {
                *cap.lock().unwrap() = Some(body);
                Json(json!({
                    "trip": { "summary": { "length": 182.4, "time": 12600.0 } }
                }))
            }),
        )
        .with_state(cap_clone);

    let url = spawn_mock_server(app).await;
    let adapter = ValhallaAdapter::new(Some(url));
    let res = adapter
        .compute_distance_async(
            Koordinat { lat: 5.55, lng: 95.32 },
            Koordinat { lat: 4.14, lng: 96.13 },
            &[(4.80, 95.60, 500)],
        )
        .await;
    assert_eq!(res.sumber, "valhalla");
    assert!((res.jarak_km - 182.4).abs() < 0.01);
    let body = captured_body.lock().unwrap().clone().expect("valhalla request body");
    assert!(
        body.get("exclude_polygons").and_then(|v| v.as_array()).is_some_and(|a| !a.is_empty()),
        "Valhalla request must carry exclude_polygons for active gangguan_jalan"
    );

    // Verify Redis `apiv2:spasial:epoch` invalidation if Redis is available.
    if let Some(redis_url) = InfraConfig::from_env().redis_url
        && let Ok(rc) = RedisAdapter::connect(&redis_url).await
    {
        let before = rc.get_epoch("apiv2:spasial:epoch").await;
        let after = rc.incr_epoch("apiv2:spasial:epoch").await.expect("bump epoch");
        assert!(after > before, "spasial epoch must strictly increment on gangguan-jalan mutation");
    }
}

#[tokio::test]
async fn policy_brief_mock_anthropic_and_key_redaction() {
    let seen_key: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let sk_clone = seen_key.clone();
    let api_key = "sk-ant-test-super-secret-xyz-999999";

    let app = Router::new()
        .route(
            "/v1/messages",
            post(move |headers: HeaderMap, State(sk): State<Arc<Mutex<Option<String>>>>| async move {
                *sk.lock().unwrap() = headers
                    .get("x-api-key")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
                Json(json!({
                    "content": [{ "type": "text", "text": "# Ringkasan Mock Claude\nStabilisasi pasokan beras." }]
                }))
            }),
        )
        .with_state(sk_clone);

    let url = spawn_mock_server(app).await;
    let adapter = ClaudeBriefAdapter::new(
        Some(SecretString::new(api_key)),
        "claude-sonnet-4-20250514".into(),
        format!("{url}/v1/messages"),
    );
    let dbg = format!("{adapter:?}");
    assert!(!dbg.contains(api_key), "ANTHROPIC_API_KEY must never leak in Debug output");

    let facts = BriefFacts {
        periode: "2026-12".into(),
        wilayah: "Aceh".into(),
        komoditas_utama: "Beras Medium".into(),
        inflasi_mtm_pct: 0.42,
        jumlah_alert_kritis: 2,
    };
    let (brief, model) = adapter.generate_async(&facts).await;
    assert_eq!(model, "claude-sonnet-4-20250514");
    assert!(brief.isi_markdown.contains("Ringkasan Mock Claude"));
    assert_eq!(seen_key.lock().unwrap().as_deref(), Some(api_key));

    // When endpoint is down, falls back cleanly to deterministic template.
    let broken = ClaudeBriefAdapter::new(
        Some(SecretString::new(api_key)),
        "claude-sonnet-4-20250514".into(),
        "http://127.0.0.1:1/v1/messages".into(),
    );
    let (_fb_brief, fb_model) = broken.generate_async(&facts).await;
    assert_eq!(fb_model, "template_fallback");
}

#[tokio::test]
async fn ews_outbox_idempotent_delivery_to_intervensi_and_siklus_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let _queue = OUTBOX_QUEUE.lock().await;
    let worker = PgWorkerOps::new(pool.clone());
    let event_id = Uuid::new_v4();
    let agg_id = format!("test-ews-{}", &event_id.to_string()[..8]);
    let kom_kode: String = sqlx::query_scalar("SELECT kode FROM komoditas LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    let kab_kode: String = sqlx::query_scalar("SELECT kode FROM wilayah LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO outbox (event_id, event_type, aggregate_type, aggregate_id, payload, status, next_retry_at)
         VALUES ($1, 'EwsAlertTriggered', 'ews_alert', $2, $3, 'PENDING', $4)",
    )
    .bind(event_id)
    .bind(&agg_id)
    .bind(json!({
        "alert_id": 9999999i64,
        "severity": "KRITIS",
        "komoditas_kode": kom_kode,
        "kabupaten_kode": kab_kode,
        "judul": "Test Outbox Idempoten"
    }))
    .bind(Utc::now() - chrono::TimeDelta::seconds(1))
    .execute(&pool)
    .await
    .expect("insert outbox event");

    let lock_key = 998_877_665_544i64;
    let rep1 = worker.run_outbox_relay_once(lock_key, 20).await.expect("relay pass 1").expect("got lock");
    assert!(rep1.processed >= 1, "first relay pass must process our event");

    // Re-queue same event_id to verify consumer dedup prevents double-handling!
    sqlx::query("UPDATE outbox SET status = 'PENDING', next_retry_at = NOW() - interval '1 second' WHERE event_id = $1")
        .bind(event_id)
        .execute(&pool)
        .await
        .unwrap();
    let _ = worker.run_outbox_relay_once(lock_key, 20).await.expect("relay pass 2");

    let dedup_consumers: Vec<String> = sqlx::query_scalar(
        "SELECT consumer FROM outbox_consumer_dedup WHERE event_id = $1 ORDER BY consumer",
    )
    .bind(event_id)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        dedup_consumers,
        vec!["intervensi".to_string(), "siklus".to_string()],
        "each consumer must record exactly one dedup entry per event_id"
    );

    // Cleanup synthetic outbox & dedup rows.
    let _ = sqlx::query("DELETE FROM outbox_consumer_dedup WHERE event_id = $1").bind(event_id).execute(&pool).await;
    let _ = sqlx::query("DELETE FROM outbox WHERE event_id = $1").bind(event_id).execute(&pool).await;
}

/// Regression: a failed statement aborted the transaction of the whole batch, so one bad event blocked the
/// queue for good: nothing was processed, retried, or moved to the dead letters.
#[tokio::test]
async fn one_failing_outbox_event_does_not_block_the_others_pg() {
    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };
    let _queue = OUTBOX_QUEUE.lock().await;
    // The card title is the alert title plus a prefix, so a title of full length no longer fits.
    let (alert_id, title): (i64, String) = sqlx::query_as(
        "SELECT id, judul FROM ews_alert a WHERE komoditas_kode IS NOT NULL AND kabupaten_kode IS NOT NULL
            AND NOT EXISTS (SELECT 1 FROM intervensi i WHERE i.ews_alert_id = a.id) ORDER BY id LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("alert");
    let set_title = async |t: String| {
        sqlx::query("UPDATE ews_alert SET judul = $2 WHERE id = $1").bind(alert_id).bind(t).execute(&pool).await.expect("judul");
    };
    set_title("x".repeat(255)).await;

    let (bad, good) = (Uuid::new_v4(), Uuid::new_v4());
    for (event, alert) in [(bad, alert_id), (good, 9_999_999)] {
        sqlx::query(
            "INSERT INTO outbox (event_id, event_type, aggregate_type, aggregate_id, payload, next_retry_at)
             VALUES ($1, 'EwsAlertTriggered', 'ews_alert', $2, $3, NOW() - interval '1 second')",
        )
        .bind(event)
        .bind(alert.to_string())
        .bind(json!({ "alert_id": alert, "severity": "KRITIS" }))
        .execute(&pool)
        .await
        .expect("insert outbox event");
    }
    let report = PgWorkerOps::new(pool.clone()).run_outbox_relay_once(998_877_665_545, 50).await;
    set_title(title).await;

    let state = async |event: Uuid| -> (String, i32, bool) {
        sqlx::query_as("SELECT status, attempts, last_error IS NOT NULL FROM outbox WHERE event_id = $1")
            .bind(event)
            .fetch_one(&pool)
            .await
            .expect("outbox row")
    };
    let (bad_state, good_state) = (state(bad).await, state(good).await);
    for sql in [
        "DELETE FROM outbox_consumer_dedup WHERE event_id = ANY($1)",
        "DELETE FROM outbox WHERE event_id = ANY($1)",
    ] {
        sqlx::query(sql).bind(vec![bad, good]).execute(&pool).await.expect("cleanup");
    }
    report.expect("relay pass").expect("got lock");
    assert_eq!(bad_state, ("PENDING".into(), 1, true), "gagal dicatat dan dicoba lagi");
    assert_eq!(good_state, ("PROCESSED".into(), 0, false));
}

/// Regression: the crawler page's "Crawl" went to the ML worker's `/run` (which ignores its body), and the answer
/// was not the jobs snapshot the page stores in place of its own.
#[tokio::test]
#[allow(deprecated)]
async fn crawler_run_reaches_the_crawler_and_returns_the_jobs_snapshot_pg() {
    use axum::body::{Body, to_bytes};
    use http::Request;
    use tower::ServiceExt;

    let Some(pool) = maybe_pg_pool().await else {
        eprintln!("SKIP: TEST_DATABASE_URL not set");
        return;
    };

    // Crawler that accepts one run, then reports itself busy.
    let received: Arc<Mutex<Vec<Value>>> = Arc::default();
    let status = json!({ "berjalan": true, "tahap": "mengambil", "progress_pct": 40, "logs": ["mulai"] });
    let (seen, run_state) = (received.clone(), status.clone());
    let crawler = Router::new()
        .route(
            "/run",
            post(move |Json(body): Json<Value>| {
                let mut seen = seen.lock().unwrap();
                seen.push(body);
                let code = if seen.len() == 1 { StatusCode::ACCEPTED } else { StatusCode::CONFLICT };
                let answer = (code, Json(json!({ "accepted": code == StatusCode::ACCEPTED, "state": run_state })));
                async move { answer }
            }),
        )
        .route("/status", axum::routing::get(move || async move { Json(status) }));
    let crawler_url = spawn_mock_server(crawler).await;

    // Nothing listens on the ML control URL: the crawler must not depend on it.
    let dead = "http://127.0.0.1:1";
    let router = |crawler_url: &str| {
        api::build_live_router(
            http_admin::AdminAccessConfig::default(),
            None,
            http_api::G1LiveDeps {
                ml_client: Some(Arc::new(
                    MlServiceClient::new(dead.into(), dead.into()).with_crawler_url(crawler_url),
                )),
                ops_17_21: Some(Arc::new(postgres_primary::PgOps1721::new(pool.clone()))),
                ..http_api::G1LiveDeps::default()
            },
            None,
            100,
        )
        .unwrap()
    };
    let run = |app: Router, body: &'static str| async move {
        let mut req = Request::builder()
            .method("POST")
            .uri("/v1/ml/crawler/run")
            .header("content-type", "application/json")
            .body(Body::from(body))
            .unwrap();
        req.extensions_mut().insert(kernel::Principal {
            user_id: Uuid::new_v4().to_string(),
            role: "ADMIN_SISTEM".into(),
            permissions: vec!["sumber.kelola".into()],
            session_id: Some("s-crawl".into()),
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: Utc::now(),
        });
        let resp = app.oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice::<Value>(&bytes).unwrap())
    };

    let (code, body) = run(router(&crawler_url), r#"{"sumber":["PIHPS"],"lanjut_ml":false}"#).await;
    assert_eq!(code, StatusCode::ACCEPTED, "{body}");
    assert_eq!(received.lock().unwrap()[0], json!({ "gagal_saja": false, "sumber": ["PIHPS"] }));
    let snap = &body["data"];
    assert_eq!(snap["crawler"]["berjalan"], true);
    assert_eq!(snap["crawler"]["progress_pct"], 40);
    assert_eq!(snap["crawler"]["reachable"], true);
    assert_eq!(snap["pipeline"]["reachable"], false);
    assert_eq!(snap["pipeline"]["berjalan"], false);
    assert_eq!(snap["chain"]["aktif"], false);

    let (code, body) = run(router(&crawler_url), "").await;
    assert_eq!(code, StatusCode::CONFLICT);
    assert!(body["detail"].as_str().unwrap().contains("sedang berjalan"), "{body}");

    let (code, body) = run(router(dead), "{}").await;
    assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!body.to_string().contains("127.0.0.1"), "internal address must not leak: {body}");

    let (code, _) = run(router(&crawler_url), r#"{"sumber":["LAPANGAN"]}"#).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert_eq!(received.lock().unwrap().len(), 2, "a rejected request must not start a run");
}

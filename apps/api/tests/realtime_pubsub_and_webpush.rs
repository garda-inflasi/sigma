//! Integration & E2E tests for cross-instance Redis Pub/Sub SSE streaming:
//! - Multi-instance Redis Pub/Sub (`apiv2:ews:events` & `apiv2:ml:jobs`) -> SSE streams
//! - Optional full `POST /v1/ews/evaluasi` -> Redis Pub/Sub -> SSE `/v1/ews/stream` when `DATABASE_URL` is set
//! - Immediate cleanup on client disconnect (`receiver_count` drops to 0 well before 15s heartbeat)
//! - Graceful fallback to heartbeat & local broadcast when Redis is unreachable + clean `CancellationToken` stop
#![allow(deprecated)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use api::build_live_router;
use axum::body::{Body, HttpBody};
use chrono::Utc;
use http::{Request, StatusCode};
use http_admin::AdminAccessConfig;
use http_api::G1LiveDeps;
use kernel::Principal;
use redis_adapter::{EWS_REDIS_CHANNEL, ML_JOBS_REDIS_CHANNEL, RedisAdapter, spawn_pubsub_bridge};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use uuid::Uuid;

fn principal_with(perms: &[&str]) -> Principal {
    Principal {
        user_id: Uuid::new_v4().to_string(),
        role: "ADMIN_SISTEM".into(),
        permissions: perms.iter().map(|s| (*s).to_string()).collect(),
        session_id: Some("s-sse".into()),
        password_change_required: false,
        mfa_setup_required: false,
        impersonation: None,
        authenticated_at: Utc::now(),
    }
}

async fn read_next_chunk(body: &mut Body, timeout: Duration) -> String {
    tokio::time::timeout(timeout, async {
        loop {
            match std::future::poll_fn(|cx| std::pin::Pin::new(&mut *body).poll_frame(cx)).await {
                Some(Ok(frame)) => {
                    if let Ok(bytes) = frame.into_data() {
                        return String::from_utf8_lossy(&bytes).to_string();
                    }
                }
                Some(Err(e)) => panic!("SSE frame error: {e}"),
                None => panic!("SSE stream ended unexpectedly"),
            }
        }
    })
    .await
    .expect("timed out waiting for SSE frame")
}

#[tokio::test]
async fn sse_disconnect_cleans_up_task_and_receiver_immediately() {
    let (ews_tx, _) = broadcast::channel::<String>(16);
    let (ml_jobs_tx, _) = broadcast::channel::<String>(16);

    let app = build_live_router(
        AdminAccessConfig::default(),
        None,
        G1LiveDeps {
            ews_tx: Some(ews_tx.clone()),
            ml_jobs_tx: Some(ml_jobs_tx.clone()),
            ..G1LiveDeps::default()
        },
        None,
        100,
    )
    .unwrap();

    // Open EWS SSE stream
    let mut req_ews = Request::builder()
        .uri("/v1/ews/stream")
        .body(Body::empty())
        .unwrap();
    req_ews
        .extensions_mut()
        .insert(principal_with(&["ews.lihat"]));
    let resp_ews = app.clone().oneshot(req_ews).await.unwrap();
    assert_eq!(resp_ews.status(), StatusCode::OK);
    assert_eq!(
        resp_ews.headers().get("content-type").unwrap(),
        "text/event-stream"
    );
    assert_eq!(ews_tx.receiver_count(), 1);
    let mut body_ews = resp_ews.into_body();
    let first = read_next_chunk(&mut body_ews, Duration::from_secs(2)).await;
    assert!(first.contains("event: heartbeat"), "unexpected frame: {first}");

    // Drop EWS client body -> receiver & task must vanish immediately (no 15s wait)
    drop(body_ews);
    tokio::time::timeout(Duration::from_millis(500), async {
        while ews_tx.receiver_count() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("EWS SSE task leaked broadcast receiver after disconnect");

    // Open ML jobs SSE stream
    let mut req_ml = Request::builder()
        .uri("/v1/ml/jobs/stream")
        .body(Body::empty())
        .unwrap();
    req_ml
        .extensions_mut()
        .insert(principal_with(&["sumber.lihat"]));
    let resp_ml = app.oneshot(req_ml).await.unwrap();
    assert_eq!(resp_ml.status(), StatusCode::OK);
    assert_eq!(
        resp_ml.headers().get("content-type").unwrap(),
        "text/event-stream"
    );
    assert_eq!(ml_jobs_tx.receiver_count(), 1);
    let mut body_ml = resp_ml.into_body();
    let first_ml = read_next_chunk(&mut body_ml, Duration::from_secs(2)).await;
    assert!(first_ml.contains("event: heartbeat"), "unexpected frame: {first_ml}");

    drop(body_ml);
    tokio::time::timeout(Duration::from_millis(500), async {
        while ml_jobs_tx.receiver_count() > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("ML jobs SSE task leaked broadcast receiver after disconnect");
}

#[tokio::test]
async fn redis_down_falls_back_to_heartbeat_and_cancels_cleanly() {
    let cancel = CancellationToken::new();
    let connected = Arc::new(AtomicBool::new(false));
    let (ews_tx, _) = broadcast::channel::<String>(16);
    let (ml_jobs_tx, _) = broadcast::channel::<String>(16);

    let handle = spawn_pubsub_bridge(
        "redis://127.0.0.1:1".into(),
        vec![
            (EWS_REDIS_CHANNEL, ews_tx.clone()),
            (ML_JOBS_REDIS_CHANNEL, ml_jobs_tx.clone()),
        ],
        Arc::clone(&connected),
        cancel.clone(),
    );

    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!connected.load(Ordering::Relaxed));

    // Streams still work degraded with initial heartbeat and local broadcast fallback.
    let app = build_live_router(
        AdminAccessConfig::default(),
        None,
        G1LiveDeps {
            ews_tx: Some(ews_tx.clone()),
            ml_jobs_tx: Some(ml_jobs_tx.clone()),
            ..G1LiveDeps::default()
        },
        None,
        100,
    )
    .unwrap();

    let mut req = Request::builder()
        .uri("/v1/ews/stream")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut()
        .insert(principal_with(&["ews.lihat"]));
    let mut body = app.oneshot(req).await.unwrap().into_body();
    let hb = read_next_chunk(&mut body, Duration::from_secs(2)).await;
    assert!(hb.contains("event: heartbeat"));

    let _ = ews_tx.send(r#"{"tipe":"FALLBACK_LOCAL"}"#.into());
    let ev = read_next_chunk(&mut body, Duration::from_secs(2)).await;
    assert!(ev.contains("event: ews") && ev.contains("FALLBACK_LOCAL"));
    drop(body);

    // Cancelling token terminates reconnect loop promptly without hanging.
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(2), handle)
        .await
        .expect("Pub/Sub subscriber task did not exit on cancel")
        .expect("Pub/Sub subscriber task panicked");
    assert!(!connected.load(Ordering::Relaxed));
}

#[tokio::test]
async fn e2e_redis_pubsub_bridges_ews_and_ml_events_across_instances() {
    let redis_url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".into());
    let Ok(redis_a) = RedisAdapter::connect(&redis_url).await else {
        eprintln!("skipping live Redis Pub/Sub E2E (Redis unreachable at {redis_url})");
        return;
    };

    let cancel = CancellationToken::new();
    let (ews_tx_b, _) = broadcast::channel::<String>(32);
    let (ml_tx_b, _) = broadcast::channel::<String>(32);

    // Instance B subscriber bridge connected to Redis.
    let sub_flag_b = Arc::new(AtomicBool::new(false));
    let sub_handle = spawn_pubsub_bridge(
        redis_url.clone(),
        vec![
            (EWS_REDIS_CHANNEL, ews_tx_b.clone()),
            (ML_JOBS_REDIS_CHANNEL, ml_tx_b.clone()),
        ],
        Arc::clone(&sub_flag_b),
        cancel.clone(),
    );

    tokio::time::timeout(Duration::from_secs(5), async {
        while !sub_flag_b.load(Ordering::Relaxed) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("Instance B Pub/Sub bridge failed to subscribe");

    let app_b = build_live_router(
        AdminAccessConfig::default(),
        None,
        G1LiveDeps {
            ews_tx: Some(ews_tx_b.clone()),
            ml_jobs_tx: Some(ml_tx_b.clone()),
            ..G1LiveDeps::default()
        },
        None,
        100,
    )
    .unwrap();

    // Client connects to Instance B SSE `/v1/ews/stream`.
    let mut req_ews = Request::builder()
        .uri("/v1/ews/stream")
        .body(Body::empty())
        .unwrap();
    req_ews
        .extensions_mut()
        .insert(principal_with(&["ews.lihat"]));
    let mut body_ews = app_b.clone().oneshot(req_ews).await.unwrap().into_body();
    let _ = read_next_chunk(&mut body_ews, Duration::from_secs(2)).await;

    // Client connects to Instance B SSE `/v1/ml/jobs/stream`.
    let mut req_ml = Request::builder()
        .uri("/v1/ml/jobs/stream")
        .body(Body::empty())
        .unwrap();
    req_ml
        .extensions_mut()
        .insert(principal_with(&["sumber.lihat"]));
    let mut body_ml = app_b.oneshot(req_ml).await.unwrap().into_body();
    let _ = read_next_chunk(&mut body_ml, Duration::from_secs(2)).await;

    // Instance A publishes EWS & ML job events to Redis (independent connection).
    let marker = Uuid::new_v4().to_string();
    let ews_payload = format!(r#"{{"tipe":"EVALUASI_MANUAL","marker":"{marker}"}}"#);
    let ml_payload = format!(r#"{{"target":"pipeline","status":"QUEUED","marker":"{marker}"}}"#);
    redis_a
        .publish_event(EWS_REDIS_CHANNEL, &ews_payload)
        .await
        .unwrap();
    redis_a
        .publish_event(ML_JOBS_REDIS_CHANNEL, &ml_payload)
        .await
        .unwrap();

    let got_ews = read_next_chunk(&mut body_ews, Duration::from_secs(3)).await;
    assert!(
        got_ews.contains("event: ews") && got_ews.contains(&marker),
        "expected cross-instance EWS SSE frame, got: {got_ews}"
    );
    let got_ml = read_next_chunk(&mut body_ml, Duration::from_secs(3)).await;
    assert!(
        got_ml.contains("event: ml_job") && got_ml.contains(&marker),
        "expected cross-instance ML job SSE frame, got: {got_ml}"
    );

    // Optional full `POST /v1/ews/evaluasi` -> Redis Pub/Sub -> Instance B SSE when DATABASE_URL is present.
    if let Ok(db_url) = std::env::var("DATABASE_URL") {
        let pool = postgres_primary::connect_pool(&postgres_primary::PgConfig::new(&db_url))
            .await
            .unwrap();
        let sub_flag_a = redis_a.pubsub_flag();
        let sub_handle_a = spawn_pubsub_bridge(
            redis_url,
            vec![(EWS_REDIS_CHANNEL, broadcast::channel::<String>(8).0)],
            sub_flag_a,
            cancel.clone(),
        );
        tokio::time::timeout(Duration::from_secs(5), async {
            while !redis_a.is_pubsub_connected() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();

        let app_a = build_live_router(
            AdminAccessConfig::default(),
            None,
            G1LiveDeps {
                ops_05_10: Some(Arc::new(postgres_primary::PgOps0510::new(pool))),
                redis: Some(Arc::new(redis_a)),
                ews_tx: Some(broadcast::channel::<String>(8).0),
                ..G1LiveDeps::default()
            },
            None,
            100,
        )
        .unwrap();
        let mut req_eval = Request::builder()
            .method("POST")
            .uri("/v1/ews/evaluasi")
            .body(Body::empty())
            .unwrap();
        req_eval
            .extensions_mut()
            .insert(principal_with(&["ews.atur_ambang"]));
        let resp_eval = app_a.oneshot(req_eval).await.unwrap();
        assert_eq!(resp_eval.status(), StatusCode::OK);

        let got_eval = read_next_chunk(&mut body_ews, Duration::from_secs(3)).await;
        assert!(
            got_eval.contains("event: ews") && got_eval.contains("EVALUASI_MANUAL"),
            "expected POST /v1/ews/evaluasi event over Redis Pub/Sub on Instance B, got: {got_eval}"
        );
        cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(2), sub_handle_a).await;
    } else {
        cancel.cancel();
    }

    drop(body_ews);
    drop(body_ml);
    tokio::time::timeout(Duration::from_secs(2), sub_handle)
        .await
        .expect("Instance B subscriber did not shut down cleanly")
        .expect("Instance B subscriber panicked");
}

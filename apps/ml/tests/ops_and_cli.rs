use std::collections::HashMap;
use std::sync::atomic::Ordering;

use ml::config::MlConfig;
use ml::ops::{ReadinessState, run_healthcheck, serve_ops};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

#[test]
fn config_supports_r2_single_bucket_with_zone_prefixes_and_redacts_secrets() {
    let mut env = HashMap::new();
    env.insert("APP_ENV".into(), "production".into());
    env.insert("DATABASE_URL".into(), "postgresql://user:supersecret@db:5432/garda".into());
    env.insert("REDIS_URL".into(), "redis://:redispass@redis:6379".into());
    env.insert("S3_ENDPOINT".into(), "https://acct.r2.cloudflarestorage.com".into());
    env.insert("S3_REGION".into(), "auto".into());
    env.insert("S3_BUCKET".into(), "sp-bucket".into());
    env.insert("S3_ACCESS_KEY_ID".into(), "ak-very-secret".into());
    env.insert("S3_SECRET_ACCESS_KEY".into(), "sk-very-secret".into());

    let cfg = MlConfig::from_env_map(&env).expect("config valid");
    cfg.validate_production().expect("production config complete");

    assert!(cfg.s3.secure);
    assert_eq!(cfg.s3.region, "auto");
    assert_eq!(cfg.s3.bucket_raw, "sp-bucket");
    assert_eq!(cfg.s3.bucket_models, "sp-bucket");

    env.insert("S3_BUCKET_STAGING".into(), "garda-staging".into());
    env.insert("DEPLOY_ENV".into(), "staging".into());
    let staging = MlConfig::from_env_map(&env).expect("staging");
    assert_eq!((staging.s3.bucket_raw.as_str(), staging.s3.bucket_models.as_str()), ("garda-staging", "garda-staging"));
    env.insert("DEPLOY_ENV".into(), "prod".into());
    assert!(MlConfig::from_env_map(&env).is_err(), "prod tanpa S3_BUCKET_PROD tidak boleh memakai bucket lain");
    assert_eq!(cfg.s3.prefix_raw, "raw");
    assert_eq!(cfg.s3.prefix_models, "models");
    assert_eq!(cfg.s3.prefix_memory, "memory");

    // Verify secrets never appear in Debug or JSON representations.
    let debug_str = format!("{cfg:?}");
    let json_str = serde_json::to_string(&cfg).expect("serialize");
    for secret in ["supersecret", "redispass", "ak-very-secret", "sk-very-secret"] {
        assert!(!debug_str.contains(secret), "secret leaked in Debug: {secret}");
        assert!(!json_str.contains(secret), "secret leaked in JSON: {secret}");
    }
}

#[test]
fn production_validation_rejects_missing_s3_credentials() {
    let mut env = HashMap::new();
    env.insert("APP_ENV".into(), "production".into());
    env.insert("DATABASE_URL".into(), "postgresql://u:p@db:5432/garda".into());
    let cfg = MlConfig::from_env_map(&env).expect("parse ok");
    assert!(cfg.validate_production().is_err());
}

async fn http_get(addr: std::net::SocketAddr, path: &str) -> (String, String) {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head.lines().next().unwrap_or("").to_string();
    (status, body.to_string())
}

#[tokio::test]
async fn ops_server_reports_ok_degraded_and_not_ready_and_passes_healthcheck() {
    // Pick an ephemeral localhost port.
    let probe_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = probe_listener.local_addr().unwrap();
    drop(probe_listener);

    let readiness = ReadinessState::new("worker", true);
    let (tx, rx) = oneshot::channel::<()>();
    let task_readiness = readiness.clone();
    let handle = tokio::spawn(async move {
        serve_ops(addr, task_readiness, None, async move {
            let _ = rx.await;
        })
        .await
        .unwrap();
    });

    // Give bind a moment.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    // 1. All healthy -> 200 ok + healthcheck passes.
    run_healthcheck(addr).await.expect("healthcheck ok");
    let (status, body) = http_get(addr, "/healthz").await;
    assert!(status.contains("200"), "{status}");
    assert!(body.contains("\"status\":\"ok\""), "{body}");

    // 2. Redis down -> still 200 degraded (graceful degradation).
    readiness.redis_ok.store(false, Ordering::Release);
    run_healthcheck(addr).await.expect("healthcheck still passes when degraded");
    let (status, body) = http_get(addr, "/readyz").await;
    assert!(status.contains("200"), "{status}");
    assert!(body.contains("\"status\":\"degraded\""), "{body}");

    // 3. S3 or Postgres down -> 503 not_ready.
    readiness.s3_ok.store(false, Ordering::Release);
    assert!(run_healthcheck(addr).await.is_err());
    let (status, body) = http_get(addr, "/readyz").await;
    assert!(status.contains("503"), "{status}");
    assert!(body.contains("\"status\":\"not_ready\""), "{body}");

    let _ = tx.send(());
    handle.await.unwrap();
}

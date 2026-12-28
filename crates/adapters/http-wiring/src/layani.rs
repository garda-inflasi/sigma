//! Connect every adapter from the environment and run the public and the internal ops server.

use std::sync::Arc;

use axum::Router;
use http_api::G1LiveDeps;
use passkey_adapter::PasskeyAdapter;
use postgres_primary::sesi_ops::Klien;
use postgres_primary::{
    PgAdminMasterOps, PgAuthOps, PgConfig, PgDomainRepo, PgG1Repo, PgMedallionOps, PgOps0510, PgOps1116,
    PgOps1721, PgSecondaryOps, check_audit_log_privileges, verify_catalog_against_db,
};
use redis_adapter::{EWS_REDIS_CHANNEL, ML_JOBS_REDIS_CHANNEL, RedisAdapter, spawn_pubsub_bridge};
use runtime::AppConfig;
use security::jwt::{DEFAULT_API_AUDIENCE, JwtManager, MOBILE_API_AUDIENCE};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::ops::{OpsState, ops_router};
use crate::tumpukan::Opsi;

pub type Galat = Box<dyn std::error::Error>;

/// Access tokens name the API they are for, so the web and the mobile API refuse each other's.
pub fn audience(klien: Klien) -> &'static str {
    match klien {
        Klien::Web => DEFAULT_API_AUDIENCE,
        Klien::Mobile => MOBILE_API_AUDIENCE,
    }
}

/// Log where a panic happened, as one structured line inside the span of its request. The message is left out: it can
/// hold whatever the code was working on.
pub fn catat_panik() {
    std::panic::set_hook(Box::new(|info| {
        let lokasi = info.location().map(ToString::to_string).unwrap_or_default();
        tracing::error!(%lokasi, "panic");
    }));
}

/// Serve the routes that `susun` builds, until interrupted.
pub async fn layani(
    cfg: &AppConfig,
    klien: Klien,
    susun: impl FnOnce(G1LiveDeps, Opsi) -> Result<Router, String>,
) -> Result<(), Galat> {
    catat_panik();
    let (pg, domain, auth_ops, master_ops, ops_05_10, ops_11_16, ops_17_21, secondary, medallion) = match &cfg
        .database_url
    {
        Some(url) => {
            let pool = postgres_primary::connect_pool(&PgConfig::new(url.expose())).await?;
            let ver = postgres_primary::healthcheck(&pool).await?;
            tracing::info!(schema_version = ?ver, "connected to PostgreSQL primary");

            // Startup RBAC catalog verification (`permissions` DB vs Rust 36 codes).
            verify_catalog_against_db(&pool).await?;
            tracing::info!("RBAC permission catalog verified against PostgreSQL (36/36)");

            // Least-privilege check on `audit_log`.
            let (can_upd, can_del) = check_audit_log_privileges(&pool).await;
            if can_upd || can_del {
                tracing::warn!(
                    can_update = can_upd,
                    can_delete = can_del,
                    "DB role still has UPDATE/DELETE privilege on audit_log (recommend least-privilege DB_APP_USER in production)"
                );
                if cfg.is_production() && cfg.strict_prod_check {
                    return Err(
                        "STRICT_PROD_CHECK: DB role tidak boleh punya hak UPDATE/DELETE pada audit_log"
                            .into(),
                    );
                }
            }

            (
                Some(Arc::new(PgG1Repo::new(pool.clone()))),
                Some(Arc::new(PgDomainRepo::new(pool.clone()))),
                Some(Arc::new(PgAuthOps::new(pool.clone()))),
                Some(Arc::new(PgAdminMasterOps::new(pool.clone()))),
                Some(Arc::new(PgOps0510::new(pool.clone()))),
                Some(Arc::new(PgOps1116::new(pool.clone()))),
                Some(Arc::new(PgOps1721::new(pool.clone()))),
                Some(Arc::new(PgSecondaryOps::new(pool.clone()))),
                Some(Arc::new(PgMedallionOps::new(pool))),
            )
        }
        None => {
            tracing::warn!("DATABASE_URL not set; running without live PostgreSQL");
            (None, None, None, None, None, None, None, None, None)
        }
    };

    let redis = match &cfg.redis_url {
        Some(url) => match RedisAdapter::connect_atau_menunggu(url.expose()).await {
            Ok(r) => {
                tracing::info!(keadaan = ?r.keadaan(), "Redis adapter ready");
                Some(Arc::new(r))
            }
            Err(e) => {
                tracing::warn!(error = %e, "Redis unusable; starting degraded (DB/memory fallback)");
                None
            }
        },
        None => {
            tracing::warn!("REDIS_URL not set; running degraded without distributed cache");
            None
        }
    };

    let jwt_mgr = if !cfg.jwt_secret.is_empty() {
        Some(Arc::new(
            JwtManager::new(cfg.jwt_secret.expose()).with_audience(audience(klien)),
        ))
    } else {
        tracing::warn!("JWT_SECRET not set; protected endpoints will fail closed if verifier enabled");
        None
    };

    tracing::info!(
        app_addr = %cfg.app_addr,
        ops_addr = %cfg.ops_addr,
        env = %cfg.app_env,
        pg_connected = pg.is_some(),
        redis_connected = redis.is_some(),
        "starting garda-inflasi API"
    );

    let cancel = CancellationToken::new();
    let (ews_tx, _) = tokio::sync::broadcast::channel::<String>(256);
    let (ml_jobs_tx, _) = tokio::sync::broadcast::channel::<String>(256);
    let pubsub_handle = cfg.redis_url.as_ref().map(|url| {
        let flag = redis
            .as_ref()
            .map(|r| r.pubsub_flag())
            .unwrap_or_else(|| Arc::new(std::sync::atomic::AtomicBool::new(false)));
        spawn_pubsub_bridge(
            url.expose().to_string(),
            vec![
                (EWS_REDIS_CHANNEL, ews_tx.clone()),
                (ML_JOBS_REDIS_CHANNEL, ml_jobs_tx.clone()),
            ],
            flag,
            cancel.clone(),
        )
    });

    let upload_dir = std::path::PathBuf::from(
        std::env::var("LAPANGAN_UPLOAD_DIR").unwrap_or_else(|_| "./uploads/lapangan".into()),
    );

    let red_metrics = http_core::RedMetrics::new();
    let ops_state = OpsState {
        pg: pg.clone(),
        redis: redis.clone(),
        metrics: red_metrics.clone(),
    };
    let keyring = security::keyring::Keyring::from_env(
        &std::env::var("AES_KEY").unwrap_or_default(),
        cfg.is_production(),
    )
    .ok()
    .map(Arc::new);
    let email = Arc::new(email_adapter::EmailAdapter::from_env());
    let sso = Arc::new(sso_oidc::SsoOidcAdapter::from_env());
    let geoip = Arc::new(geoip::GeoIpAdapter::from_env());
    // A wrong bucket setting must stop the start; `None` would quietly save photos to local disk.
    let s3 = object_store_adapter::S3ArchiveReader::from_env()?.map(Arc::new);
    let ml_client = http_api::ml_client::MlServiceClient::from_env().map(Arc::new);
    let valhalla = Arc::new(routing_valhalla::ValhallaAdapter::from_env());
    let claude = Arc::new(llm_claude::ClaudeBriefAdapter::from_env());
    let webpush = Arc::new(webpush::WebPushAdapter::from_env());
    tracing::info!(
        smtp_enabled = email.is_smtp_enabled(),
        sso_enabled = sso.is_enabled(),
        geoip_loaded = geoip.is_loaded(),
        s3_bucket = s3.as_ref().map_or("-", |s| s.bucket()),
        folder_foto = s3.as_ref().map(|s| s.folder_foto().to_string()),
        ml_http_enabled = ml_client.is_some(),
        valhalla_enabled = valhalla.is_live_enabled(),
        claude_enabled = claude.is_live_enabled(),
        webpush_enabled = webpush.is_configured(),
        pubsub_bridge_started = pubsub_handle.is_some(),
        "initialized optional adapters (email/sso/geoip/s3/ml/valhalla/claude/webpush)"
    );

    let g1_deps = G1LiveDeps {
        harga: None,
        lapangan: None,
        identitas: None,
        notifikasi: None,
        klien,
        pg,
        domain,
        auth_ops,
        master_ops,
        ops_05_10,
        ops_11_16,
        ops_17_21,
        secondary,
        medallion,
        redis,
        jwt: jwt_mgr.clone(),
        keyring,
        email: Some(email),
        sso: Some(sso),
        passkey: PasskeyAdapter::from_env().map(Arc::new),
        geoip: Some(geoip),
        s3,
        ml_client,
        valhalla: Some(valhalla),
        claude: Some(claude),
        webpush: Some(webpush),
        upload_dir: Some(upload_dir),
        ews_tx: Some(ews_tx),
        ml_jobs_tx: Some(ml_jobs_tx),
    };

    let opsi = Opsi {
        jwt: jwt_mgr,
        auth_rate_limit_per_min: cfg.auth_rate_limit_per_min,
        probe: None,
        metrics: Some(red_metrics),
        ..Opsi::default()
    };
    let app_router = susun(g1_deps, opsi)?;
    let app_listener = TcpListener::bind(&cfg.app_addr).await?;
    let ops_listener = TcpListener::bind(&cfg.ops_addr).await?;

    tokio::select! {
        res = axum::serve(
            app_listener,
            app_router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        ) => { res?; }
        res = axum::serve(ops_listener, ops_router(ops_state)) => { res?; }
        _ = tokio::signal::ctrl_c() => {
            tracing::info!("received SIGINT, shutting down gracefully");
        }
    }
    cancel.cancel();
    if let Some(handle) = pubsub_handle {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), handle).await;
    }
    Ok(())
}

/// Probe the local ops server for the container healthcheck.
pub async fn healthcheck(url: &str) -> Result<(), Galat> {
    let addr = url
        .strip_prefix("http://")
        .and_then(|s| s.split('/').next())
        .unwrap_or("127.0.0.1:9090");
    tokio::net::TcpStream::connect(addr).await?;
    tracing::info!(addr = %addr, "healthcheck ok");
    Ok(())
}
